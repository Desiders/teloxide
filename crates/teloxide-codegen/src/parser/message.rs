//! Split Telegram's flat Message into teloxide's envelope, service events
//! and ordinary messages with a media kind. Field order has no wire meaning.

use crate::{Field, Object, TypeKind};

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

fn captioned(key: &str) -> bool {
    matches!(
        key,
        "animation"
            | "audio"
            | "document"
            | "live_photo"
            | "paid_media"
            | "photo"
            | "video"
            | "voice"
            | "widget"
    )
}

// Only infer a new service event for optional objects that Telegram
// explicitly identifies as such. Known keys keep their layout if the
// wording changes, and ambiguous fields still require a decision.
fn service_event(field: &Field) -> bool {
    let description = field.description.trim_start_matches("Optional. ");
    !field.required
        && matches!(field.kind, TypeKind::Telegram(_))
        && (description.starts_with("Service message:")
            || description.starts_with("Message is a service message "))
}

pub(crate) fn split_message(object: &Object) -> Result<MessageParts<'_>, String> {
    let mut parts = MessageParts::default();
    let mut captions = Vec::new();
    let mut text = Vec::new();
    for field in &object.fields {
        match field.name.as_str() {
            "message_id"
            | "message_thread_id"
            | "direct_messages_topic"
            | "from"
            | "sender_chat"
            | "sender_business_bot"
            | "sender_tag"
            | "receiver_user"
            | "ephemeral_message_id"
            | "date"
            | "guest_query_id"
            | "chat"
            | "is_topic_message"
            | "is_paid_post"
            | "suggested_post_info"
            | "via_bot"
            | "guest_bot_caller_user"
            | "guest_bot_caller_chat" => parts.envelope.push(field),

            "sender_boost_count"
            | "business_connection_id"
            | "forward_origin"
            | "is_automatic_forward"
            | "reply_to_message"
            | "external_reply"
            | "quote"
            | "reply_to_story"
            | "reply_to_checklist_task_id"
            | "reply_to_poll_option_id"
            | "edit_date"
            | "has_protected_content"
            | "is_from_offline"
            | "author_signature"
            | "paid_star_count"
            | "effect_id"
            | "reply_markup" => parts.common.push(field),

            "entities" | "link_preview_options" => text.push(field),
            "caption"
            | "caption_entities"
            | "show_caption_above_media"
            | "has_media_spoiler"
            | "media_group_id" => captions.push(field),

            "migrate_to_chat_id" | "migrate_from_chat_id" => parts.migration.push(field),

            // The schema puts ordinary media and service events in the same
            // flat list. Group them by wire key to keep the Rust API stable
            // across documentation changes. Core also exposes dice and
            // invoice directly on MessageKind.
            "dice"
            | "new_chat_members"
            | "left_chat_member"
            | "chat_owner_left"
            | "chat_owner_changed"
            | "new_chat_title"
            | "new_chat_photo"
            | "delete_chat_photo"
            | "group_chat_created"
            | "supergroup_chat_created"
            | "channel_chat_created"
            | "message_auto_delete_timer_changed"
            | "pinned_message"
            | "invoice"
            | "successful_payment"
            | "refunded_payment"
            | "users_shared"
            | "chat_shared"
            | "gift"
            | "unique_gift"
            | "gift_upgrade_sent"
            | "connected_website"
            | "write_access_allowed"
            | "passport_data"
            | "proximity_alert_triggered"
            | "boost_added"
            | "chat_background_set"
            | "checklist_tasks_done"
            | "checklist_tasks_added"
            | "community_chat_added"
            | "community_chat_joined"
            | "community_chat_removed"
            | "direct_message_price_changed"
            | "forum_topic_created"
            | "forum_topic_edited"
            | "forum_topic_closed"
            | "forum_topic_reopened"
            | "general_forum_topic_hidden"
            | "general_forum_topic_unhidden"
            | "giveaway_created"
            | "giveaway"
            | "giveaway_winners"
            | "giveaway_completed"
            | "managed_bot_created"
            | "paid_message_price_changed"
            | "paid_messages_waived"
            | "poll_option_added"
            | "poll_option_deleted"
            | "suggested_post_approved"
            | "suggested_post_approval_failed"
            | "suggested_post_declined"
            | "suggested_post_paid"
            | "suggested_post_refunded"
            | "ton_wallet_transfer"
            | "video_chat_scheduled"
            | "video_chat_started"
            | "video_chat_ended"
            | "video_chat_participants_invited"
            | "web_app_data" => parts.events.push(field),
            "text" | "rich_message" | "animation" | "audio" | "document" | "live_photo"
            | "paid_media" | "photo" | "sticker" | "story" | "video" | "video_note" | "voice"
            | "widget" | "checklist" | "contact" | "game" | "poll" | "venue" | "location" => {
                parts.media.push(Media { field, extras: Vec::new() });
            }
            _ if service_event(field) => parts.events.push(field),
            key => return Err(format!("classify Message.{key} in split_message")),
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
        if captioned(key) {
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
    fn message_classification_is_independent_of_wording_and_order() {
        let mut schema = Schema::parse(SCHEMA).unwrap().normalize().unwrap();
        let message = schema.types.get_mut("Message").unwrap();
        for field in &mut message.fields {
            field.description.clear();
        }
        for _ in 0..2 {
            let parts = split_message(message).unwrap();
            assert!(parts.events.iter().any(|f| f.name == "successful_payment"));
            assert!(parts.events.iter().any(|f| f.name == "new_chat_title"));
            assert!(parts.media.iter().any(|m| m.field.name == "video"));
            assert!(parts.common.iter().any(|f| f.name == "reply_markup"));
            let position = |name| parts.media.iter().position(|m| m.field.name == name).unwrap();
            assert!(position("animation") < position("document"));
            assert!(position("venue") < position("location"));
            assert!(position("rich_message") < position("text"));
            assert!(position("live_photo") < position("photo"));
            message.fields.reverse();
        }
    }
}
