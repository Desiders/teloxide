use heck::ToUpperCamelCase;
use serde_json::{json, Value};
use teloxide_codegen::{generate_dispatcher, generate_types, SCHEMA};

#[test]
fn future_events_reach_the_type_filters_and_listener_hints() {
    let mut schema: Value = serde_json::from_str(SCHEMA).unwrap();
    schema["types"]["ExampleEvent"] = json!({
        "name": "ExampleEvent", "fields": [
            {"name": "id", "types": ["String"], "required": true}
        ]
    });
    for (owner, key, description) in [
        ("Update", "example_update", "Optional. A new event"),
        ("Message", "example_event", "Optional. Service message: something changed"),
        ("Message", "payment_event", "Optional. Message is a service message about a payment"),
    ] {
        schema["types"][owner]["fields"].as_array_mut().unwrap().push(json!({
            "name": key, "required": false, "types": ["ExampleEvent"], "description": description
        }));
    }
    let source = schema.to_string();
    let types = generate_types(&source).unwrap();
    assert!(types.contains("ExampleUpdate(types::ExampleEvent)"));
    assert!(types.contains("pub fn example_event(&self) -> Option<&types::ExampleEvent>"));

    let dispatcher = generate_dispatcher(&source).unwrap();
    let compact = dispatcher.split_whitespace().collect::<String>();
    assert!(compact.contains("(filter_example_event,Message::example_event)"));
    assert!(compact.contains("(filter_payment_event,Message::payment_event)"));
    assert!(compact.contains("(filter_example_update,UpdateKind::ExampleUpdate,ExampleUpdate)"));
    for field in schema["types"]["Update"]["fields"].as_array().unwrap() {
        let wire = field["name"].as_str().unwrap();
        if wire == "update_id" {
            continue;
        }
        let variant = wire.to_upper_camel_case();
        for projection in
            [format!("UpdateKind::{variant},{variant})"), format!("Kind(AllowedUpdate::{variant})")]
        {
            assert_eq!(compact.matches(&projection).count(), 1, "{projection}");
        }
    }
    assert!(!compact.contains("filter_update_id"));
    assert!(!compact.contains("AllowedUpdate::Error"));
}
