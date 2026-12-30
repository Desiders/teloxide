//! Split Telegram's flat Message into teloxide's envelope, service events
//! and ordinary messages with a media kind. Field order has no wire meaning.

use std::collections::BTreeMap;

use heck::{ToSnakeCase, ToUpperCamelCase};
use proc_macro2::Ident;

use crate::{compat, ident, parser::VariantKind, Field, NormalizedSchema, Object, TypeKind};

#[derive(Default)]
pub(crate) struct MessageParts<'a> {
    pub envelope: Vec<&'a Field>,
    pub common: Vec<&'a Field>,
    pub migration: Vec<&'a Field>,
    pub events: Vec<Content<'a>>,
    pub media: Vec<Content<'a>>,
}

pub(crate) struct Content<'a> {
    pub variant: Ident,
    pub field: &'a Field,
    pub extras: Vec<&'a Field>,
}

// A message and an external reply can both include the same legacy
// media keys. Telegram documents these pairs on Message.
pub(super) fn fallbacks(object: &Object) -> BTreeMap<String, String> {
    object
        .fields
        .iter()
        .filter_map(|field| {
            let other = if field.name == "rich_message" {
                // Rich messages also expose their plain text in teloxide.
                "text"
            } else {
                let (prefix, _) = field.description.split_once(" field will also be set")?;
                prefix.split_whitespace().next_back()?.trim_matches(['"', '“', '”', '`'])
            };
            Some((field.name.clone(), other.to_owned()))
        })
        .collect()
}

pub(crate) fn getter_name(key: &str) -> Result<Ident, String> {
    ident(match key {
        "chat_shared" => "shared_chat",
        "users_shared" => "shared_users",
        "gift" => "gift_info",
        "unique_gift" => "unique_gift_info",
        "supergroup_chat_created" => "super_group_chat_created",
        other => other,
    })
}

#[derive(Default)]
struct SendOptions {
    caption: bool,
    markup: bool,
}

// External replies identify media, even when there is no corresponding
// send method. The method controls which extras the message can carry.
fn media_kinds(schema: &NormalizedSchema) -> BTreeMap<String, SendOptions> {
    let mut media = BTreeMap::new();
    if let Some(reply) = schema.types.get("ExternalReplyInfoKind") {
        for variant in &reply.variants {
            if let VariantKind::Field(key) = &variant.discriminator {
                media.insert(key.clone(), SendOptions::default());
            }
        }
    }
    for method in &schema.methods {
        let Some(kind) = method.wire_name.strip_prefix("send") else { continue };
        if matches!(&method.output, TypeKind::Telegram(name) if name == "Message") {
            let options = media.entry(kind.to_snake_case()).or_default();
            options.caption |= method.fields.iter().any(|f| f.name == "caption");
            options.markup |= method.fields.iter().any(|f| f.name == "reply_markup");
        }
    }
    media
}

// Core names standalone variants after either their field (MessagePinned)
// or their payload (MessageGiftInfo). A payload may occur in multiple events.
fn legacy_event(field: &Field, name: &str) -> Result<Option<Ident>, String> {
    let variant = name.to_upper_camel_case();
    for suffix in std::iter::once(variant.as_str()).chain(field.kind.reference()) {
        if compat::record(&format!("Message{suffix}"))?.contains_key(name) {
            return ident(suffix).map(Some);
        }
    }
    Ok(None)
}

fn service_type(schema: &NormalizedSchema, field: &Field) -> bool {
    field
        .kind
        .reference()
        .and_then(|ty| schema.types.get(ty))
        .and_then(|object| object.description.first())
        .is_some_and(|doc| doc.contains("a service message"))
}

pub(crate) fn split_message<'a>(
    object: &'a Object,
    schema: &NormalizedSchema,
) -> Result<MessageParts<'a>, String> {
    let media_kinds = media_kinds(schema);
    let envelope = compat::record("Message")?;
    let common = compat::record("MessageCommon")?;
    let markup = object.fields.iter().find(|f| f.name == "reply_markup");
    let mut parts = MessageParts::default();
    let mut captions = Vec::new();
    let mut text = Vec::new();
    for field in &object.fields {
        let key = field.name.as_str();
        let name = field.rust_name("Message")?.to_string();
        let event = legacy_event(field, &name)?;
        let description = field.description.trim_start_matches("Optional. ").to_ascii_lowercase();
        let description = description.trim_start_matches("the ");
        let service = description.starts_with("service message")
            || description.starts_with("message is a service message")
            || service_type(schema, field);
        let media = media_kinds.contains_key(key)
            || (!service
                && (description.starts_with("message is a ")
                    || description.starts_with("message is an ")
                    || description.starts_with("message contains ")));
        match key {
            _ if field.required || envelope.contains_key(&name) => parts.envelope.push(field),
            "migrate_to_chat_id" | "migrate_from_chat_id" => parts.migration.push(field),
            _ if media && (service || field.kind == TypeKind::Boolean) => {
                return Err(format!(
                    "classify Message.{key} in split_message: ambiguous media field"
                ));
            }
            _ if service || event.is_some() => {
                let variant = match event {
                    Some(variant) => variant,
                    None => ident(&key.to_upper_camel_case())?,
                };
                let mut extras = Vec::new();
                if media_kinds.get(key).is_some_and(|options| options.markup) {
                    extras.extend(markup);
                }
                parts.events.push(Content { variant, field, extras });
            }
            _ if media || key == "text" => parts.media.push(Content {
                variant: ident(&key.to_upper_camel_case())?,
                field,
                extras: Vec::new(),
            }),
            "entities" | "link_preview_options" => text.push(field),
            "media_group_id" | "has_media_spoiler" => captions.push(field),
            _ if key.split('_').any(|part| part == "caption") => captions.push(field),
            _ if common.contains_key(&name)
                || key.starts_with("reply_")
                || key.starts_with("forward_")
                || (field.kind == TypeKind::Boolean
                    && (key.starts_with("is_") || key.starts_with("has_"))) =>
            {
                parts.common.push(field)
            }
            // Additional metadata can also accompany service messages.
            _ => parts.envelope.push(field),
        }
    }

    parts.media.sort_by_key(|media| !schema.media_fallbacks.contains_key(&media.field.name));
    for media in &mut parts.media {
        let key = media.field.name.as_str();
        if let Some(other) = schema.media_fallbacks.get(key) {
            let field = object
                .fields
                .iter()
                .find(|f| &f.name == other)
                .ok_or_else(|| format!("missing Message.{other} fallback for Message.{key}"))?;
            media.extras.push(field);
        }
        if key == "text" || schema.media_fallbacks.get(key).is_some_and(|k| k == "text") {
            media.extras.extend_from_slice(&text);
        }
        if media_kinds.get(key).is_some_and(|options| options.caption) {
            media.extras.extend_from_slice(&captions);
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Schema, SCHEMA};

    #[test]
    fn new_media_and_events_follow_the_schema() {
        let schema = Schema::parse(r#"{
            "types": {
                "Message": {"name":"Message","fields":[
                    {"name":"stamp","required":true,"types":["Integer"]},
                    {"name":"routing_hint","required":false,"types":["String"]},
                    {"name":"clip","required":false,"types":["Clip"]},
                    {"name":"preview","required":false,"types":["Preview"]},
                    {"name":"badge","required":false,"types":["Badge"],"description":"Optional. Message is a badge"},
                    {"name":"badge_updated","required":false,"types":["BadgeUpdated"]},
                    {"name":"reply_to_badge_id","required":false,"types":["String"]},
                    {"name":"is_private_copy","required":false,"types":["Boolean"]},
                    {"name":"caption","required":false,"types":["String"]},
                    {"name":"caption_style","required":false,"types":["String"]}
                ]},
                "ExternalReplyInfo": {"name":"ExternalReplyInfo","fields":[
                    {"name":"preview","required":false,"types":["Preview"]}
                ]},
                "Clip": {"name":"Clip"},
                "Preview": {"name":"Preview"},
                "Badge": {"name":"Badge"},
                "BadgeUpdated": {"name":"BadgeUpdated","description":["Describes a service message about a badge."]}
            },
            "methods": {
                "sendClip": {"name":"sendClip","returns":["Message"],"fields":[
                    {"name":"caption","required":false,"types":["String"]}
                ]}
            }
        }"#).unwrap().normalize().unwrap();
        let parts = split_message(&schema.types["Message"], &schema).unwrap();
        let names = |fields: &[&Field]| fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&parts.envelope), ["stamp", "routing_hint"]);
        assert!(parts.events.iter().map(|e| e.field.name.as_str()).eq(["badge_updated"]));
        assert_eq!(names(&parts.common), ["reply_to_badge_id", "is_private_copy"]);
        assert!(parts.media.iter().map(|m| m.field.name.as_str()).eq(["clip", "preview", "badge"]));
        assert_eq!(names(&parts.media[0].extras), ["caption", "caption_style"]);
        assert!(parts.media[1..].iter().all(|m| m.extras.is_empty()));
    }

    #[test]
    fn new_media_precede_their_documented_fallback_in_messages_and_replies() {
        let schema = Schema::parse(r#"{
            "types": {
                "Message": {"name":"Message","fields":[
                    {"name":"preview","required":false,"types":["Preview"]},
                    {"name":"clip","required":false,"types":["Clip"],
                     "description":"Optional. Message is a clip. For backward compatibility, when this field is set, the preview field will also be set."}
                ]},
                "ExternalReplyInfo": {"name":"ExternalReplyInfo","fields":[
                    {"name":"preview","required":false,"types":["Preview"]},
                    {"name":"clip","required":false,"types":["Clip"]}
                ]},
                "Clip": {"name":"Clip"},
                "Preview": {"name":"Preview"}
            }
        }"#).unwrap().normalize().unwrap();
        let parts = split_message(&schema.types["Message"], &schema).unwrap();
        assert_eq!(parts.media[0].field.name, "clip");
        assert_eq!(parts.media[0].extras[0].name, "preview");
        let choices = &schema.types["ExternalReplyInfoKind"].variants;
        assert_eq!(choices[0].name, "Clip");
        assert_eq!(choices[1].name, "Preview");
    }

    #[test]
    fn standalone_variants_follow_send_method_options() {
        let mut schema = Schema::parse(SCHEMA).unwrap().normalize().unwrap();
        let markup = |schema: &NormalizedSchema, key: &str| {
            let parts = split_message(&schema.types["Message"], schema).unwrap();
            let event = parts.events.iter().find(|e| e.field.name == key).unwrap();
            event.extras.iter().any(|f| f.name == "reply_markup")
        };
        assert!(markup(&schema, "dice"));
        for method in &mut schema.methods {
            if method.wire_name == "sendDice" {
                method.fields.retain(|f| f.name != "reply_markup");
            }
        }
        assert!(!markup(&schema, "dice"));
        assert!(markup(&schema, "invoice"));
    }

    #[test]
    fn ambiguous_variants_require_a_decision() {
        let mut schema = Schema::parse(SCHEMA).unwrap().normalize().unwrap();
        let mut message = schema.types.remove("Message").unwrap();
        let video = message.fields.iter_mut().find(|f| f.name == "video").unwrap();
        video.description = "Optional. Service message: something changed".into();
        let error = split_message(&message, &schema).err().unwrap();
        assert!(error.contains("Message.video") && error.contains("split_message"), "{error}");
    }

    #[test]
    fn message_classification_is_independent_of_wording_and_order() {
        let mut schema = Schema::parse(SCHEMA).unwrap().normalize().unwrap();
        let mut message = schema.types.remove("Message").unwrap();
        for field in &mut message.fields {
            field.description.clear();
        }
        for _ in 0..2 {
            let parts = split_message(&message, &schema).unwrap();
            assert!(parts.events.iter().any(|e| e.field.name == "successful_payment"));
            assert!(parts.events.iter().any(|e| e.field.name == "new_chat_title"));
            assert!(parts.events.iter().any(|e| e.field.name == "forum_topic_created"));
            assert!(parts.events.iter().any(|e| e.field.name == "dice"));
            assert!(parts.common.iter().any(|f| f.name == "reply_markup"));
            let position = |name| parts.media.iter().position(|m| m.field.name == name).unwrap();
            for name in ["video", "widget", "paid_media"] {
                assert!(parts.media[position(name)].extras.iter().any(|f| f.name == "caption"));
            }
            assert!(parts.media[position("sticker")].extras.is_empty());
            assert!(position("animation") < position("document"));
            assert!(position("venue") < position("location"));
            assert!(position("rich_message") < position("text"));
            assert!(position("live_photo") < position("photo"));
            message.fields.reverse();
        }
    }
}
