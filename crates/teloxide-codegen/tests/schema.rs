use serde_json::{json, Value};
use teloxide_codegen::{generate_methods, generate_types};

fn record(kind: &str) -> Value {
    json!({
        "name":"Record", "href":"https://core.telegram.org/bots/api", "description":[],
        "fields":[{"name":"type", "types":[kind], "required":false, "description":""}]
    })
}

#[test]
fn arrays_of_unknown_objects_fail_during_generation() {
    let schema = json!({"methods":{}, "types":{"Record":record("Array of Array of Missing")}});
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("Record") && err.contains("Missing"));
}

#[test]
fn escaped_keywords_keep_the_wire_name_and_cannot_collide() {
    let mut schema = json!({"methods":{}, "types":{"Record":record("String")}});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains(r#"#[serde(rename = "type")]"#));
    assert!(source.contains("pub type_: Option<String>"));
    let fields = schema["types"]["Record"]["fields"].as_array_mut().unwrap();
    let mut collision = fields[0].clone();
    collision["name"] = json!("type_");
    fields.push(collision);
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("duplicate field Record.type_"));
}

#[test]
fn unions_require_a_discriminator_rule() {
    let schema = json!({
        "methods":{},
        "types":{
            "Record": record("String"),
            "Group": {"name":"Group", "description":[], "href":"", "subtypes":["Record"]}
        }
    });
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("Group: missing discriminator for Record"));
}

#[test]
fn upload_discovery_handles_cycles_and_multiple_array_levels() {
    let mut item = record("Array of Record");
    item["fields"].as_array_mut().unwrap().push(json!({
        "name":"file", "types":["String"], "required":true, "description":"Pass attach://file."
    }));
    let schema = json!({
        "methods":{"sendExample": {
            "name":"sendExample", "description":[], "href":"", "returns":["Boolean"],
            "fields":[{"name":"items", "types":["Array of Array of Record"], "required":true, "description":""}]
        }},
        "types":{"Record":item}
    });
    let src = generate_methods(&schema.to_string()).unwrap();
    assert!(src.contains("impl MultipartPayload for SendExample"));
    let mut without_files = schema;
    without_files["types"]["Record"]["fields"].as_array_mut().unwrap().pop();
    let src = generate_methods(&without_files.to_string()).unwrap();
    assert!(src.contains("JsonRequest<SendExample>"));
}

#[test]
fn new_tagged_media_and_method_require_no_manual_upload_list() {
    let candidate = json!({
        "types": {
            "Clip": {"name": "Clip", "subtypes":["ClipMovie"]},
            "ClipMovie": {"name": "ClipMovie", "fields":[
                {"name":"video","types":["String"], "required":true, "description":"Pass attach://file."},
                {"name":"type","types":["String"], "required":true, "description":"Media type, always \"movie\"."}
            ]}
        },
        "methods":{"sendClips":{
            "name":"sendClips","returns":["Boolean"],
            "fields":[{"name":"clips","types":["Array of Clip"],"required":true}]
        }}
    });
    let types = generate_types(&candidate.to_string()).unwrap();
    assert!(types.contains("pub video: crate::types::InputFile"));
    assert!(types.contains("Movie(crate::types::ClipMovie)"));
    assert!(!types.contains("VisitFiles"));
    let methods = generate_methods(&candidate.to_string()).unwrap();
    assert!(methods.contains("impl MultipartPayload for SendClips"));
    assert!(methods.contains("fn take_files_from_clip_movie("));
    assert!(methods.contains("fn copy_files_from_clip_movie("));
}

#[test]
fn ambiguous_new_tags_report_the_union_and_subtype() {
    let mut schema = json!({"types":{"Clip":{"name":"Clip","subtypes":["ClipOne","ClipTwo"]}}});
    for name in ["ClipOne", "ClipTwo"] {
        schema["types"][name] = json!({"name":name,"fields":[
            {"name":"type","types":["String"], "required":true, "description":"Type, always \"clip\"."}
        ]});
    }
    let error = generate_types(&schema.to_string()).unwrap_err();
    assert!(error.contains("Clip: duplicate discriminator type=clip for ClipTwo"));
}

#[test]
fn the_checked_in_bindings_match_the_snapshot() {
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_teloxide-codegen"))
        .env("RUSTUP_TOOLCHAIN", "stable")
        .arg("--check")
        .status()
        .unwrap();
    assert!(status.success(), "run cargo run -p teloxide-codegen");
}

#[test]
fn changes_to_familiar_types_and_requests_reach_the_public_api() {
    let extra = json!({"name":"probe_field","types":["String"],"required":false});
    let schema = json!({
        "types": {
            "BotName":{"name":"BotName","fields":[
                {"name":"name","required":true,"types":["String"]},extra
            ]}
        },
        "methods":{
            "deleteMessage":{"name":"deleteMessage","returns":["Boolean"],"fields":[
                {"name":"chat_id","types":["Integer","String"],"required":true},
                {"name":"message_id","types":["Integer"],"required":true},extra
            ]}
        }
    })
    .to_string();
    let types = generate_types(&schema).unwrap();
    let requests = generate_methods(&schema).unwrap();
    assert!(types.contains("pub struct BotName"));
    assert!(requests.contains("pub struct DeleteMessage"));
    for src in [types, requests] {
        assert!(src.contains("pub probe_field: Option<String>"));
        assert!(src.contains("fn probe_field"));
    }
}

#[test]
fn nested_fields_determine_payload_comparisons() {
    let candidate = |kind| {
        json!({
            "types": {"Record": record(kind), "InputFile": {"name": "InputFile"}},
            "methods": {"sendRecords": {
                "name": "sendRecords", "returns": ["Boolean"],
                "fields": [{"name": "records", "types": ["Array of Record"], "required": true}]
            }}
        })
        .to_string()
    };
    let derives = |kind| {
        let generated = generate_methods(&candidate(kind)).unwrap();
        let file = syn::parse_file(&generated).unwrap();
        let mut traits = std::collections::BTreeSet::new();
        for item in file.items {
            let syn::Item::Struct(record) = item else { continue };
            if record.ident == "SendRecords" {
                for attr in record.attrs.iter().filter(|a| a.path().is_ident("derive")) {
                    attr.parse_nested_meta(|meta| {
                        traits.insert(meta.path.segments.last().unwrap().ident.to_string());
                        Ok(())
                    })
                    .unwrap();
                }
            }
        }
        assert!(traits.contains("Clone"));
        traits
    };
    let integer = derives("Array of Integer");
    assert!(integer.contains("Eq") && integer.contains("Hash"));
    let float = derives("Array of Float");
    assert!(float.contains("PartialEq") && !float.contains("Eq") && !float.contains("Hash"));
    assert!(!derives("InputFile").contains("PartialEq"));
}

#[test]
fn response_fields_follow_teloxide_names_while_request_setters_use_wire_names() {
    let fields = json!([
        {"name":"message_thread_id", "types":["Integer"], "required":false},
        {"name":"icon_color", "types":["Integer"], "required":false}
    ]);
    let schema = json!({
        "types": {"NewTopic": {"name": "NewTopic", "fields": fields}},
        "methods": {"setNewTopic": {
            "name": "setNewTopic", "returns": ["NewTopic"], "fields": fields
        }}
    })
    .to_string();
    let types = generate_types(&schema).unwrap();
    let methods = generate_methods(&schema).unwrap();
    assert!(types.contains(r#"#[serde(rename = "message_thread_id")]"#));
    assert!(types.contains("pub thread_id: Option<crate::types::ThreadId>"));
    assert!(methods.contains("fn message_thread_id("));
    for src in [types, methods] {
        assert!(src.contains("pub icon_color: Option<crate::types::Rgb>"));
    }
}

#[test]
fn new_requests_inherit_formatting_through_nested_records() {
    let schema = json!({
        "types": {
            "Draft": {"name": "Draft", "fields": [
                {"name": "body", "types": ["String"], "required": true},
                {"name": "body_parse_mode", "types": ["String"], "required": false},
                {"name": "body_entities", "types": ["Array of String"], "required": false},
                {"name": "replies", "types": ["Array of Draft"], "required": false}
            ]}
        },
        "methods": {
            "submitDrafts": {"name": "submitDrafts", "returns": ["Boolean"], "fields": [
                {"name": "drafts", "types": ["Array of Draft"], "required": true}
            ]},
            "deleteDrafts": {"name": "deleteDrafts", "returns": ["Boolean"]}
        }
    });
    let methods = generate_methods(&schema.to_string()).unwrap();
    assert!(methods.contains("self.body_entities.is_none()"));
    assert!(methods.contains("self.body_parse_mode.get_or_insert(mode)"));
    assert!(methods.contains("self.replies.apply_parse_mode(mode)"));
    assert!(methods.contains("self.drafts.apply_parse_mode(mode)"));
    assert!(methods.contains("DefaultParseModeRequest<B::SubmitDrafts>"));
    assert!(!methods.contains("DefaultParseModeRequest<B::DeleteDrafts>"));
}

#[test]
fn generated_modules_contain_direct_rust_implementations() {
    let files = teloxide_codegen::read_bindings().unwrap();
    for (path, code) in &files {
        for name in [
            "macro_rules!",
            "requester_forward!",
            "download_forward!",
            "define_update_ext!",
            "define_message_ext!",
            "impl_payload!",
        ] {
            assert!(!code.contains(name), "{} contains {name}", path.display());
        }
    }
    let methods = std::path::Path::new("teloxide-methods/src");
    for name in ["cache_me", "throttle", "requester_arc", "default_parse_mode", "erased", "trace"] {
        let group = if name.starts_with("requester_") { "requests" } else { "adaptors" };
        let path = methods.join(group).join(format!("{name}.rs"));
        let source = &files[&path];
        assert!(source.contains("fn send_message<"), "{}", path.display());
    }
}

#[test]
fn shared_inline_alternatives_follow_the_schema_across_records_and_methods() {
    let schema = json!({
        "types": {
            "CardVideo": {"name": "CardVideo", "fields": [
                {"name":"type","types":["String"],"required":true,"description":"Type, always \"video\"."},
                {"name":"media","types":["String"],"required":true,"description":"Use attach://video."}
            ]},
            "CardText": {"name": "CardText","fields":[
                {"name":"type","types":["String"],"required":true,"description":"Type, always \"text\"."}
            ]},
            "Preview": {"name":"Preview", "fields":[
                {"name":"card","types":["CardVideo","CardText"],"required":true}
            ]}
        },
        "methods": {"sendCards": {"name":"sendCards", "returns":["Boolean"],"fields":[
            {"name":"card","types":["Array of Array of CardText","Array of Array of CardVideo"],"required":true}
        ]}}
    }).to_string();

    let types = generate_types(&schema).unwrap();
    assert_eq!(types.matches("pub enum Card {").count(), 1);
    assert!(types.contains("pub card: crate::types::Card,"));
    let methods = generate_methods(&schema).unwrap();
    assert!(methods.contains("pub card: Vec<Vec<crate::types::Card>>"));
    assert!(methods.contains("impl MultipartPayload for SendCards"));
}
