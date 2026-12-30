use serde_json::{json, Value};
use teloxide_codegen::{generate_dispatcher, generate_types, SCHEMA};

fn entity_schema() -> Value {
    let source: Value = serde_json::from_str(SCHEMA).unwrap();
    json!({"types": {
        "MessageEntity": source["types"]["MessageEntity"],
        "User": source["types"]["User"]
    }})
}

#[test]
fn entity_tags_and_constructor_arguments_survive_documentation_edits() {
    let mut schema = entity_schema();
    let expected = generate_types(&schema.to_string()).unwrap();
    assert!(expected.contains("pub const fn bold("));
    assert!(expected.contains("language: Option<String>"));
    assert!(expected.contains("date_time_format: Option<String>"));
    let fields = schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap();
    let kind = fields.iter_mut().find(|f| f["name"] == "type").unwrap();
    kind["description"] =
        json!(kind["description"].as_str().unwrap().replace("\"bold\"", "“bold”"));
    let url = fields.iter_mut().find(|f| f["name"] == "url").unwrap();
    url["description"] = json!("Optional. For `text_link` only, opens a \"url\".");
    fields.reverse();
    assert_eq!(generate_types(&schema.to_string()).unwrap(), expected);
}

#[test]
fn new_entity_tags_and_payloads_generate_variants_and_constructors() {
    let mut schema = entity_schema();
    let fields = schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap();
    let kind = fields.iter_mut().find(|f| f["name"] == "type").unwrap();
    kind["description"] = json!(kind["description"]
        .as_str()
        .unwrap()
        .replace("\"bold\"", "“highlight”, “new_kind”, \"bold\""));
    fields.push(json!({
        "name": "new_payload", "types": ["String"], "required": false,
        "description": "Optional. For “new_kind” only, a new value"
    }));
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains("pub const fn highlight(offset: usize, length: usize)"));
    assert!(source.contains(r#"rename = "new_kind""#));
    assert!(source.contains("NewKind { new_payload: String }"));
    let compact = source.split_whitespace().collect::<String>();
    assert!(compact.contains("fnnew_kind(new_payload:String,offset:usize,length:usize"));
}

#[test]
fn malformed_entity_tags_and_undocumented_fields_identify_the_source() {
    let base = entity_schema();
    for (name, description) in [
        ("type", "See the documentation."),
        ("type", "“bold” or “bold”"),
        ("type", "“bold” or “unclosed"),
        ("language", "Optional. Language of the block."),
        ("language", "Optional. For “unknown” only, language of the block."),
        ("language", "Optional. For “pre” only, a language. For “bold” only, a label."),
    ] {
        let mut schema = base.clone();
        let fields = schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap();
        let field = fields.iter_mut().find(|f| f["name"] == name).unwrap();
        field["description"] = json!(description);
        let err = generate_types(&schema.to_string()).unwrap_err();
        assert!(err.contains(&format!("MessageEntity.{name}")), "{err}");
    }
}

#[test]
fn passport_variants_share_required_fields_and_keep_requested_fields_optional() {
    let mut schema = json!({"types": {"EncryptedPassportElement": {
        "name": "EncryptedPassportElement",
        "fields": [
            {"name": "type", "types": ["String"], "required": true,
             "description": "One of “temporary_registration”, “new_document”."},
            {"name": "hash", "types": ["String"], "required": true},
            {"name": "data", "types": ["String"], "required": false,
             "description": "Optional. Data; available only for “temporary_registration” and “new_document” types."},
            {"name": "extra", "types": ["String"], "required": false,
             "description": "Optional. Extra; available if requested for “new_document”. See “data”."}
        ]
    }}});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(
        source.contains("EncryptedPassportElement(EncryptedPassportElementTemporaryRegistration)")
    );
    assert!(source.contains("NewDocument(EncryptedPassportElementNewDocument)"));
    assert_eq!(source.matches("pub data: String").count(), 2);
    assert_eq!(source.matches("pub extra: Option<String>").count(), 1);
    schema["types"]["EncryptedPassportElement"]["fields"][0]["description"] =
        json!("One of “temporary_registration”, “new_document”, “missing_document”.");
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(
        err.contains("EncryptedPassportElement.type") && err.contains("missing_document"),
        "{err}"
    );
}

#[test]
fn scalar_service_messages_generate_variants_getters_and_filters() {
    let schema = json!({"types":{
        "Update":{"name":"Update"},
        "Message":{"name":"Message","fields":[
            {"name":"alias_changed","types":["String"],"required":false,
             "description":"Optional. Service message: the alias changed."},
            {"name":"caption_removed","types":["Boolean"],"required":false,
             "description":"Optional. Service message: the caption was removed."},
            {"name":"rank_awarded","types":["Integer"],"required":false,
             "description":"Optional. Message is a service message about a new rank."}
        ]}
    }})
    .to_string();
    let types = generate_types(&schema).unwrap();
    assert!(types.contains("pub fn alias_changed(&self) -> Option<&str>"));
    assert!(types.contains("pub fn caption_removed(&self) -> Option<&MessageCaptionRemoved>"));
    assert!(types.contains("pub fn is_caption_removed(&self) -> bool"));
    assert!(types.contains("pub fn rank_awarded(&self) -> Option<i64>"));
    let filters = generate_dispatcher(&schema).unwrap();
    assert!(filters.contains("message.alias_changed().map(ToOwned::to_owned)"));
    assert!(filters.contains("message.caption_removed().map(ToOwned::to_owned)"));
    assert!(filters.contains("message.rank_awarded()"));
    assert!(!filters.contains("message.rank_awarded().map("));
}

#[test]
fn typographic_quotes_keep_tagged_union_discriminators() {
    let schema = json!({"types": {
        "Clip": {"name": "Clip", "subtypes": ["ClipMovie"]},
        "ClipMovie": {"name": "ClipMovie", "fields": [{
            "name": "type", "types": ["String"], "required": true,
            "description": "Media type, always “movie”."
        }]}
    }});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains(r#"rename = "movie""#));
}
