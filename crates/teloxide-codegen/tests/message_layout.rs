use serde_json::{json, Value};
use teloxide_codegen::{generate_types, SCHEMA};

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
    let kind = schema["types"]["MessageEntity"]["fields"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["name"] == "type")
        .unwrap();
    kind["description"] =
        json!(kind["description"].as_str().unwrap().replace("\"bold\"", "“bold”"));
    assert_eq!(generate_types(&schema.to_string()).unwrap(), expected);

    let fields = schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap();
    fields.reverse();
    for field in fields {
        field["description"] = json!("See the documentation.");
    }
    assert_eq!(generate_types(&schema.to_string()).unwrap(), expected);
}

#[test]
fn new_entity_tags_and_payloads_require_an_explicit_mapping() {
    let mut schema = entity_schema();
    let fields = schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap();
    let kind = fields.iter_mut().find(|f| f["name"] == "type").unwrap();
    kind["description"] = json!("“bold” or “new_kind”");
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("MessageEntity.type") && err.contains("new_kind"), "{err}");

    let mut schema = entity_schema();
    schema["types"]["MessageEntity"]["fields"].as_array_mut().unwrap().push(json!({
        "name": "new_payload", "types": ["String"], "required": false
    }));
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("MessageEntity.new_payload"), "{err}");
}

#[test]
fn new_scalar_message_fields_require_a_layout_even_if_the_description_suggests_one() {
    let schema = json!({"types":{"Message":{"name":"Message","fields":[{
        "name":"new_field","types":["String"],"required":false,
        "description":"Optional. Service message: new field."
    }]}}});
    let err = generate_types(&schema.to_string()).unwrap_err();
    assert!(err.contains("Message.new_field") && err.contains("split_message"), "{err}");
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
