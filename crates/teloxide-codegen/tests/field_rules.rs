use serde_json::json;
use teloxide_codegen::{generate_methods, generate_types};

#[test]
fn new_records_and_methods_share_scalar_and_array_rules() {
    let fields = json!([
        {"name":"moderator_user_id","types":["Integer"],"required":true},
        {"name":"source_chat_id","types":["Integer"],"required":true},
        {"name":"target_chat_id","types":["String","Integer"],"required":true},
        {"name":"pinned_message_ids","types":["Array of Integer"],"required":true},
        {"name":"invited_user_ids","types":["Array of Array of Integer"],"required":true},
        {"name":"cover_file_ids","types":["Array of String"],"required":true},
        {"name":"original_owned_gift_id","types":["String"],"required":true},
        {"name":"profile_id","types":["String"],"required":true},
        {"name":"sample_url","types":["String"],"required":true},
        {"name":"mime_type","types":["String"],"required":true},
        {"name":"preview_width","types":["Integer"],"required":true},
        {"name":"preview_duration","types":["Integer"],"required":true},
        {"name":"replay_count","types":["Integer"],"required":true}
    ]);
    let schema = json!({
        "types":{"Clip":{"name":"Clip","fields":fields}},
        "methods":{"sendClip":{"name":"sendClip","fields":fields,"returns":["Clip"]}}
    })
    .to_string();

    for source in [generate_types(&schema).unwrap(), generate_methods(&schema).unwrap()] {
        for field in [
            "moderator_user_id: crate::types::UserId",
            "source_chat_id: crate::types::ChatId",
            "target_chat_id: crate::types::Recipient",
            "pinned_message_ids: Vec<crate::types::MessageId>",
            "invited_user_ids: Vec<Vec<crate::types::UserId>>",
            "cover_file_ids: Vec<crate::types::FileId>",
            "original_owned_gift_id: crate::types::OwnedGiftId",
            "profile_id: String",
            "sample_url: url::Url",
            "mime_type: mime::Mime",
            "preview_width: u32",
            "preview_duration: crate::types::Seconds",
            "replay_count: u32",
        ] {
            assert!(source.contains(&format!("pub {field},")), "{field}");
        }
    }
}

#[test]
fn descriptions_distinguish_units_and_bounds_on_elements_from_array_lengths() {
    let schema = json!({"types":{"Preview":{"name":"Preview","fields":[
        {"name":"palette","types":["Array of Integer"],"required":true,
         "description":"A list of 1-3 colors in RGB24 format"},
        {"name":"tint","types":["Integer"],"required":true,"description":"ARGB color"},
        {"name":"overlay","types":["Integer"],"required":true,"description":"RGBA color"},
        {"name":"expires","types":["Integer"],"required":true,"description":"Unix timestamp"},
        {"name":"delay","types":["Integer"],"required":true,"description":"Delay in seconds"},
        {"name":"level","types":["Integer"],"required":true,"description":"Must be between 1 and 255."},
        {"name":"delta","types":["Integer"],"required":true,"description":"From -300 to 12"},
        {"name":"samples","types":["Array of Integer"],"required":true,
         "description":"Array of values with length between 1 and 12"},
        {"name":"is_preview","types":["Boolean"],"required":true,"description":"Always True."},
        {"name":"force_reply","types":["Boolean"],"required":false},
        {"name":"editable","types":["Boolean"],"required":true,"description":"Always True, if active"}
    ]}}});
    let source = generate_types(&schema.to_string()).unwrap();
    for field in [
        "palette: Vec<crate::types::Rgb>",
        "tint: crate::types::Argb",
        "overlay: i64",
        "expires: chrono::DateTime<chrono::Utc>",
        "delay: crate::types::Seconds",
        "level: u8",
        "delta: i16",
        "samples: Vec<i64>",
        "is_preview: crate::types::True",
        "force_reply: Option<bool>",
        "editable: bool",
    ] {
        assert!(source.contains(&format!("pub {field},")), "{field}");
    }
}

#[test]
fn nested_wire_values_keep_their_scalar_format() {
    let fields = json!([
        {"name":"forwarded_message_ids","types":["Array of Array of Integer"],"required":false},
        {"name":"release_dates","types":["Array of Integer"],"required":true},
        {"name":"is_muted","types":["Boolean"],"required":false,"description":"Optional. True, if muted"},
        {"name":"is_visible","types":["Boolean"],"required":false,"description":"Optional. Pass True or False"}
    ]);
    let schema = json!({
        "types":{"Summary":{"name":"Summary","fields":fields}},
        "methods":{"setSummary":{"name":"setSummary","fields":fields,"returns":["Boolean"]}}
    })
    .to_string();

    let types = generate_types(&schema).unwrap();
    let methods = generate_methods(&schema).unwrap();
    for source in [&types, &methods] {
        assert!(source.contains("As::<Option<Vec<Vec<crate::types::MessageId>>>>"));
        assert!(source.contains("As::<Vec<serde_with::TimestampSeconds>>"));
        assert!(source.contains("pub is_visible: Option<bool>"));
    }
    assert!(types.contains("pub is_muted: bool"));
    assert!(methods.contains("pub is_muted: Option<bool>"));
}

#[test]
fn integer_constraints_follow_the_description_in_records_and_requests() {
    let field = |name, description| json!({"name": name, "types": ["Integer"], "required": true, "description": description});
    let fields = json!([
        field("limit", "Optional. Values between 1-1000 are accepted. Defaults to 10."),
        field("width", "1-12 for still frames, 1-65536 for animations"),
        field("value", "1-6 for dice, 1-5 for darts, 1-64 for slots"),
        field("shift", "From -129 to 4 for one mode and -2 to 25 for another"),
        field("tick", "Sequence number in a week; 0 - 7 * 24 * 60"),
        field("total", "5-100000 for Stars or between 10000000 and 10000000000000 for nanograms"),
        field("phase", "0–359 degrees"),
        field("unbounded", "A numeric value"),
        {"name": "samples", "types":["Array of Integer"], "required":true,
         "description":"A list of 1-1000 elements, each between -10 and 10"},
        {"name": "values", "types":["Array of Integer"], "required":true,
         "description":"A list of 1-100 elements"},
    ]);
    let json = json!({
        "types": {"Frame": {"name": "Frame", "fields": fields}},
        "methods": {"encodeFrame": {"name":"encodeFrame","fields": fields,"returns":["Frame"]}}
    })
    .to_string();

    for source in [generate_types(&json).unwrap(), generate_methods(&json).unwrap()] {
        for field in [
            "limit: u16",
            "width: u32",
            "value: u8",
            "shift: i16",
            "tick: i64",
            "total: u64",
            "phase: u16",
            "unbounded: i64",
            "samples: Vec<i8>",
            "values: Vec<i64>",
        ] {
            assert!(source.contains(&format!("pub {field},")), "{field}");
        }
    }
}

#[test]
fn legacy_widths_are_kept_only_while_they_cover_the_schema() {
    let schema = json!({
        "types": {"InputMediaVideo": {"name": "InputMediaVideo", "fields": [
            {"name":"width","types":["Integer"],"required":false,"description":"1-100"},
            {"name":"height","types":["Integer"],"required":false,"description":"1-100000"},
            {"name":"duration","types":["Integer"],"required":false,"description":"Duration in seconds"}
        ]}},
        "methods": {"getUpdates": {"name":"getUpdates","returns":["Boolean"],"fields":[
            {"name":"offset","types":["Integer"],"required":false},
            {"name":"limit","types":["Integer"],"required":false,"description":"1-1000"},
            {"name":"timeout","types":["Integer"],"required":false,"description":"Timeout in seconds"}
        ]}}
    }).to_string();
    let types = generate_types(&schema).unwrap();
    assert!(types.contains("pub width: Option<u16>"));
    assert!(types.contains("pub height: Option<u32>"));
    assert!(types.contains("pub duration: Option<u16>"));
    let methods = generate_methods(&schema).unwrap();
    assert!(methods.contains("pub offset: Option<i32>"));
    assert!(methods.contains("pub limit: Option<u16>"));
    assert!(methods.contains("pub timeout: Option<u32>"));
}
