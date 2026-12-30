//! Split Telegram's flat Message into teloxide's envelope, service events
//! and ordinary messages with a media kind. Field order has no wire meaning.

use std::collections::BTreeMap;

use heck::ToSnakeCase;

use crate::{parser::VariantKind, Field, NormalizedSchema, Object, TypeKind};

#[derive(Default)]
pub(crate) struct MessageParts<'a> {
    pub envelope: Vec<&'a Field>,
    pub common: Vec<&'a Field>,
    pub migration: Vec<&'a Field>,
    pub events: Vec<&'a Field>,
    pub media: Vec<Media<'a>>,
}

pub(crate) struct Media<'a> {
    pub field: &'a Field,
    pub extras: Vec<&'a Field>,
}

// Telegram also sends these keys for older clients. Keep both values on
// the more specific variant and always dispatch it before its fallback.
pub(crate) fn fallback(key: &str) -> Option<&'static str> {
    match key {
        "animation" => Some("document"),
        "live_photo" => Some("photo"),
        "venue" => Some("location"),
        "rich_message" => Some("text"),
        _ => None,
    }
}

pub(crate) fn getter_name(key: &str) -> Result<proc_macro2::Ident, String> {
    crate::ident(match key {
        "chat_shared" => "shared_chat",
        "users_shared" => "shared_users",
        "gift" => "gift_info",
        "unique_gift" => "unique_gift_info",
        "supergroup_chat_created" => "super_group_chat_created",
        other => other,
    })
}

// A message can carry the same content as an external reply. The corresponding
// send method tells us whether Telegram accepts a caption for that content.
fn media_kinds(schema: &NormalizedSchema) -> BTreeMap<String, bool> {
    let mut media = BTreeMap::new();
    if let Some(reply) = schema.types.get("ExternalReplyInfoKind") {
        for variant in &reply.variants {
            if let VariantKind::Field(key) = &variant.discriminator {
                media.insert(key.clone(), false);
            }
        }
    }
    for method in &schema.methods {
        let Some(kind) = method.wire_name.strip_prefix("send") else { continue };
        if matches!(&method.output, TypeKind::Telegram(name) if name == "Message") {
            *media.entry(kind.to_snake_case()).or_default() |=
                method.fields.iter().any(|f| f.name == "caption");
        }
    }
    media
}

fn service_type(schema: &NormalizedSchema, name: &str) -> bool {
    let Some(doc) = schema.types.get(name).and_then(|ty| ty.description.first()) else {
        return false;
    };
    doc.starts_with("Describes a service message")
        || doc.starts_with("This object represents a service message")
        || doc.starts_with("This object represents the content of a service message")
}

fn common_metadata(field: &Field) -> bool {
    let key = &field.name;
    key.starts_with("reply_to_")
        || key.starts_with("forward_")
        || (field.kind == TypeKind::Boolean && (key.starts_with("is_") || key.starts_with("has_")))
}

pub(crate) fn split_message<'a>(
    object: &'a Object,
    schema: &NormalizedSchema,
) -> Result<MessageParts<'a>, String> {
    let media_kinds = media_kinds(schema);
    let mut parts = MessageParts::default();
    let mut captions = Vec::new();
    let mut text = Vec::new();
    for field in &object.fields {
        let key = field.name.as_str();
        match key {
            // Fields present on every message, including service events.
            _ if field.required => parts.envelope.push(field),
            "message_thread_id"
            | "direct_messages_topic"
            | "from"
            | "sender_chat"
            | "sender_business_bot"
            | "sender_tag"
            | "receiver_user"
            | "ephemeral_message_id"
            | "guest_query_id"
            | "is_topic_message"
            | "is_paid_post"
            | "suggested_post_info"
            | "via_bot"
            | "guest_bot_caller_user"
            | "guest_bot_caller_chat" => {
                parts.envelope.push(field);
            }

            "entities" | "link_preview_options" => text.push(field),
            "caption" | "show_caption_above_media" | "has_media_spoiler" | "media_group_id" => {
                captions.push(field);
            }
            "migrate_to_chat_id" | "migrate_from_chat_id" => parts.migration.push(field),

            "sender_boost_count"
            | "business_connection_id"
            | "external_reply"
            | "quote"
            | "edit_date"
            | "author_signature"
            | "paid_star_count"
            | "effect_id"
            | "reply_markup" => parts.common.push(field),

            // Teloxide exposes these as MessageKind even though they are also
            // sendable or can appear in an external reply.
            "dice" | "invoice" | "giveaway" | "giveaway_winners" => parts.events.push(field),
            // These events have scalar or shared payloads, or their object
            // documentation doesn't identify them as service messages.
            "new_chat_members"
            | "left_chat_member"
            | "new_chat_title"
            | "new_chat_photo"
            | "delete_chat_photo"
            | "group_chat_created"
            | "supergroup_chat_created"
            | "channel_chat_created"
            | "pinned_message"
            | "successful_payment"
            | "refunded_payment"
            | "users_shared"
            | "chat_shared"
            | "connected_website"
            | "passport_data"
            | "chat_background_set"
            | "managed_bot_created"
            | "web_app_data" => parts.events.push(field),

            "text" => parts.media.push(Media { field, extras: Vec::new() }),
            _ => {
                let description = field.description.trim_start_matches("Optional. ");
                let service = description.starts_with("Service message:")
                    || description.starts_with("Message is a service message");
                let ty = field.kind.reference();
                let event = service || ty.is_some_and(|ty| service_type(schema, ty));
                let content = media_kinds.contains_key(key)
                    || (!service
                        && (description.starts_with("Message is a ")
                            || description.starts_with("Message is an ")
                            || description.starts_with("Message contains ")));
                // Only infer a new variant for an object. A scalar might be
                // metadata even if the description mentions a service event.
                match (event, content) {
                    (true, false) if ty.is_some() => parts.events.push(field),
                    (false, true) if ty.is_some() => {
                        parts.media.push(Media { field, extras: Vec::new() })
                    }
                    (false, false) if key.starts_with("caption_") => captions.push(field),
                    (false, false) if common_metadata(field) => parts.common.push(field),
                    _ => return Err(format!("classify Message.{key} in split_message")),
                }
            }
        }
    }

    parts.media.sort_by_key(|media| fallback(&media.field.name).is_none());
    for media in &mut parts.media {
        let key = media.field.name.as_str();
        if let Some(other) = fallback(key) {
            let field = object
                .fields
                .iter()
                .find(|f| f.name == other)
                .ok_or_else(|| format!("missing Message.{other} fallback for Message.{key}"))?;
            media.extras.push(field);
        }
        if matches!(key, "text" | "rich_message") {
            media.extras.extend_from_slice(&text);
        }
        if media_kinds.get(key) == Some(&true) {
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
        assert_eq!(names(&parts.envelope), ["stamp"]);
        assert_eq!(names(&parts.events), ["badge_updated"]);
        assert_eq!(names(&parts.common), ["reply_to_badge_id", "is_private_copy"]);
        assert!(parts.media.iter().map(|m| m.field.name.as_str()).eq(["clip", "preview", "badge"]));
        assert_eq!(names(&parts.media[0].extras), ["caption", "caption_style"]);
        assert!(parts.media[1..].iter().all(|m| m.extras.is_empty()));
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
            assert!(parts.events.iter().any(|f| f.name == "successful_payment"));
            assert!(parts.events.iter().any(|f| f.name == "new_chat_title"));
            assert!(parts.events.iter().any(|f| f.name == "forum_topic_created"));
            assert!(parts.events.iter().any(|f| f.name == "dice"));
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
