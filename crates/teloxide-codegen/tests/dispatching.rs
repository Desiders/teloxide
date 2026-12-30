use std::collections::{BTreeMap, BTreeSet};

use heck::ToUpperCamelCase;
use quote::ToTokens;
use serde_json::{json, Value};
use syn::{Expr, File, ImplItem, Item};
use teloxide_codegen::{generate_dispatcher, generate_types, SCHEMA};

// Inspect implementations rather than matching trait signatures or doc links.
// Message and Update both have a filter_poll, with different projections.
fn filters(file: &File, extension: &str) -> BTreeMap<String, String> {
    let mut bodies = BTreeMap::new();
    for item in &file.items {
        let Item::Impl(implementation) = item else { continue };
        let Some((_, path, _)) = &implementation.trait_ else { continue };
        if path.segments.last().unwrap().ident != extension {
            continue;
        }
        for item in &implementation.items {
            let ImplItem::Fn(method) = item else { continue };
            let name = method.sig.ident.to_string();
            let body = method.block.to_token_stream().to_string().replace(' ', "");
            assert!(bodies.insert(name.clone(), body).is_none(), "duplicate {extension}::{name}");
        }
    }
    assert!(!bodies.is_empty(), "missing {extension} implementation");
    bodies
}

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
    assert!(types.contains("ExampleUpdate(crate::types::ExampleEvent)"));
    assert!(types.contains("pub fn example_event(&self) -> Option<&crate::types::ExampleEvent>"));

    let dispatcher = generate_dispatcher(&source).unwrap();
    assert!(!dispatcher.contains("macro_rules!"));
    let file = syn::parse_file(&dispatcher).unwrap();
    let messages = filters(&file, "MessageFilterExt");
    for getter in ["example_event", "payment_event", "live_photo", "shared_users", "shared_chat"] {
        let body = &messages[&format!("filter_{getter}")];
        assert!(body.contains("dptree::filter_map("), "{getter}");
        assert!(body.contains(&format!("message.{getter}().map(ToOwned::to_owned)")), "{getter}");
    }

    let updates = filters(&file, "UpdateFilterExt");
    let mut expected = BTreeSet::new();
    for field in schema["types"]["Update"]["fields"].as_array().unwrap() {
        let wire = field["name"].as_str().unwrap();
        if wire == "update_id" {
            continue;
        }
        let variant = wire.to_upper_camel_case();
        let name = match wire {
            "message_reaction" | "message_reaction_count" => format!("filter_{wire}_updated"),
            _ => format!("filter_{wire}"),
        };
        let body = &updates[&name];
        assert!(body.contains("dptree::filter_map_with_description("), "{name}");
        assert!(
            body.contains(&format!("DpHandlerDescription::of(AllowedUpdate::{variant})")),
            "{name}"
        );
        assert!(body.contains(&format!("UpdateKind::{variant}(value)=>Some(value)")), "{name}");
        assert!(body.contains("_=>None"), "{name}");
        expected.insert(format!("AllowedUpdate::{variant}"));
    }
    assert_eq!(updates.len(), expected.len());
    let hints = file.items.iter().find_map(|item| match item {
        Item::Const(c) if c.ident == "ALLOWED_UPDATES" => Some(c.expr.as_ref()),
        _ => None,
    });
    let Some(Expr::Reference(slice)) = hints else { panic!("missing ALLOWED_UPDATES") };
    let Expr::Array(kinds) = &*slice.expr else { panic!("expected an array of allowed updates") };
    let actual = kinds.elems.iter().map(|kind| kind.to_token_stream().to_string().replace(' ', ""));
    assert_eq!(kinds.elems.len(), expected.len());
    assert_eq!(actual.collect::<BTreeSet<_>>(), expected);
}

#[test]
fn original_filter_names_keep_their_projections() {
    let generated = syn::parse_file(&generate_dispatcher(SCHEMA).unwrap()).unwrap();
    let messages = filters(&generated, "MessageFilterExt");
    let updates = filters(&generated, "UpdateFilterExt");
    for (name, projection) in [
        ("filter_pinned", "pinned_message"),
        ("filter_migration", "chat_migration"),
        ("filter_migration_from", "migrate_from_chat_id"),
        ("filter_migration_to", "migrate_to_chat_id"),
        ("filter_supergroup_chat_created", "super_group_chat_created"),
        ("filter_shared_chat", "shared_chat"),
        ("filter_shared_users", "shared_users"),
    ] {
        assert!(messages[name].contains(&format!("message.{projection}()")), "{name}");
    }
    assert!(updates["filter_message_reaction_updated"].contains("UpdateKind::MessageReaction("));
    assert!(updates["filter_message_reaction_count_updated"]
        .contains("UpdateKind::MessageReactionCount("));
}
