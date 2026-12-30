mod common;

use serde_json::{from_value, json, to_value, Value};
use teloxide_types::{
    BusinessMessagesDeleted, ChatId, MediaKind, Message, MessageEntity, MessageId, MessageKind,
    ReplyParameters, ThreadId, Update, UpdateKind, UserId,
};

fn round_trip(fields: Value) -> Message {
    let mut json = json!({
        "message_id": 917,
        "message_thread_id": 21,
        "from": {"id": 2, "first_name": "Ann", "is_bot": false},
        "date": 1_722_222_222,
        "chat": common::private_chat(42)
    });
    json.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    let update: Update = from_value(json!({"update_id": 1, "message": json})).unwrap();
    let UpdateKind::Message(message) = update.kind else { panic!("{:?}", update.kind) };
    assert_eq!(message.id, MessageId(917));
    assert_eq!(message.thread_id, Some(ThreadId(MessageId(21))));
    assert_eq!(message.from.as_ref().unwrap().id, UserId(2));
    assert_eq!(message.chat.id, ChatId(42));
    assert_eq!(message.date.timestamp(), 1_722_222_222);
    assert_eq!(to_value(&message).unwrap(), json);
    message
}

#[test]
fn nested_text_and_entities() {
    let message = round_trip(json!({
        "text": "Hi",
        "entities": [{"type":"bold", "offset":0, "length":2}],
        "reply_to_message": {
            "message_id": 6, "chat": common::private_chat(42),
            "date": 1_700_000_000, "text": "Hello"
        }
    }));
    assert_eq!(message.text(), Some("Hi"));
    assert_eq!(message.entities().unwrap(), [MessageEntity::bold(0, 2)]);
    assert_eq!(message.reply_to_message().unwrap().text(), Some("Hello"));
    assert!(!message.has_media_spoiler());
    assert_eq!(message.caption_entities(), None);
    let MessageKind::Common(common) = message.kind else { panic!() };
    assert_eq!(common.reply_to_message.unwrap().text(), Some("Hello"));
    let MediaKind::Text(text) = common.media_kind else { panic!() };
    assert_eq!(text.entities.len(), 1);
}

#[test]
fn video_files_keep_large_sizes_and_qualities() {
    let message = round_trip(json!({
        "video": {
            "file_id":"main", "file_unique_id":"unique", "width":3840, "height":2160,
            "duration":5000, "file_size":6_000_000_000_u64,
            "qualities":[{"file_id":"small","file_unique_id":"small-1","width":320,"height":180,"codec":"h264"}]
        },
        "caption":"Movie",
        "caption_entities":[{"offset":0, "length":5, "type":"italic"}],
        "has_media_spoiler":true
    }));
    assert_eq!(message.caption(), Some("Movie"));
    assert_eq!(message.caption_entities().unwrap(), [MessageEntity::italic(0, 5)]);
    assert!(message.has_media_spoiler());
    assert_eq!(message.video().unwrap().file.size, Some(6_000_000_000));
    let Some(MediaKind::Video(video)) = message.media_kind() else { panic!() };
    assert_eq!(video.video.file.size, Some(6_000_000_000));
}

#[test]
fn live_photo_is_more_specific_than_its_photo_fallback() {
    let message = round_trip(json!({
        "photo": [{"file_id":"image", "file_unique_id":"image-id", "width":300,"height":400}],
        "live_photo": {
            "file_id":"clip","file_unique_id":"video-id","width":300,"height":400,"duration":2
        }
    }));
    assert!(matches!(message.media_kind(), Some(MediaKind::LivePhoto(_))));
}

#[test]
fn widget_and_service_messages_use_distinct_kinds() {
    let widget = round_trip(json!({"widget":{"html":"<p>New</p>"}, "caption":"News"}));
    assert!(matches!(widget.media_kind(), Some(MediaKind::Widget(_))));
    assert_eq!(widget.caption(), Some("News"));
    let service = round_trip(json!({"new_chat_title":"A new name"}));
    assert!(matches!(service.kind, MessageKind::NewChatTitle(_)));
    assert_eq!(service.new_chat_title(), Some("A new name"));
    assert_eq!(service.text(), None);
    assert_eq!(service.caption(), None);
}

#[test]
fn malformed_media_cannot_be_deserialized_as_an_empty_message() {
    let malformed = json!({
        "chat": {"id":1, "type":"private"}, "message_id": 2, "date": 3, "video": {}
    });
    assert!(from_value::<Message>(malformed).is_err());
}

#[test]
fn message_id_has_a_scalar_wire_format_in_records() {
    let reply = ReplyParameters::new(MessageId(1));
    assert_eq!(to_value(reply).unwrap(), json!({"message_id":1}));
    let data = json!({
        "chat": common::private_chat(1),
        "business_connection_id":"abc",
        "message_ids":[3,4]
    });
    let deleted: BusinessMessagesDeleted = from_value(data.clone()).unwrap();
    assert_eq!(deleted.message_ids, [MessageId(3), MessageId(4)]);
    assert_eq!(to_value(deleted).unwrap(), data);
}

#[test]
fn rich_messages_keep_their_plain_text_fallback() {
    let message = round_trip(json!({
        "text": "Hi",
        "rich_message": {"blocks": []},
        "entities": [{"type":"bold", "offset":0, "length":2}]
    }));
    assert!(message.rich_message().is_some());
    assert_eq!(message.text(), Some("Hi"));
    assert_eq!(message.entities().unwrap(), [MessageEntity::bold(0, 2)]);
}

#[test]
fn service_flags_must_be_true() {
    let message = round_trip(json!({"supergroup_chat_created":true}));
    assert!(message.is_super_group_chat_created());
    assert!(message.super_group_chat_created().is_some());
    assert!(!message.is_delete_chat_photo());
    let invalid = json!({
        "chat": {"id": 1, "type":"private"}, "message_id": 2, "date": 3,
        "supergroup_chat_created": false
    });
    assert!(from_value::<Message>(invalid).is_err());
}

#[test]
fn unsupported_message_payload_preserves_the_update() {
    let data = json!({
        "update_id": 42,
        "message": {
            "chat": {"id":1, "type":"private"}, "message_id": 2, "date": 3,
            "a_future_service": {"value":"new"}
        }
    });
    let update: Update = from_value(data.clone()).unwrap();
    assert!(matches!(update.kind, UpdateKind::Error(_)));
    assert_eq!(to_value(update).unwrap(), data);
}

#[test]
fn utf16_entities_keep_original_order_and_select_utf8_slices() {
    let message = round_trip(json!({
        "text": "Я🦀!",
        "entities": [
            {"type": "italic", "offset": 1, "length": 2},
            {"type": "bold", "offset": 0, "length": 4},
            {"type": "code", "offset": 3, "length": 1}
        ]
    }));
    let entities = message.parse_entities().unwrap();
    assert_eq!(entities[0].range(), 2..6);
    assert_eq!(entities[0].text(), "🦀");
    assert_eq!(entities[1].text(), entities[0].message_text());
    assert_eq!(entities[2].text(), "!");
    assert!(message.parse_caption_entities().is_none());

    let core: teloxide_core::types::Message = from_value(to_value(&message).unwrap()).unwrap();
    let expected = core.parse_entities().unwrap();
    for (entity, original) in entities.iter().zip(expected) {
        assert_eq!(entity.range(), original.range());
        assert_eq!(entity.text(), original.text());
    }
}

#[test]
fn migration_matches_teloxide_media_and_accessors() {
    let message = round_trip(json!({"migrate_to_chat_id": -1001555296434_i64}));
    assert!(matches!(message.media_kind(), Some(MediaKind::Migration(_))));
    assert_eq!(message.migrate_to_chat_id(), Some(&ChatId(-1001555296434)));
    assert_eq!(message.migrate_from_chat_id(), None);
    let core: teloxide_core::types::Message = from_value(to_value(&message).unwrap()).unwrap();
    assert_eq!(
        to_value(message.chat_migration()).unwrap(),
        to_value(core.chat_migration()).unwrap()
    );
}

#[test]
fn forwarding_and_link_helpers_match_core() {
    let message = round_trip(json!({
        "text": "Forward",
        "forward_origin": {
            "type": "channel",
            "chat": {"id": -1001160242915_i64, "type":"channel", "title":"News"},
            "date": 1_722_222_200,
            "message_id": 88,
            "author_signature": "Editor"
        }
    }));
    let core: teloxide_core::types::Message = from_value(to_value(&message).unwrap()).unwrap();
    assert_eq!(message.forward_date(), core.forward_date());
    assert_eq!(
        message.forward_from_message_id().map(|id| id.0),
        core.forward_from_message_id().map(|id| id.0)
    );
    assert_eq!(message.forward_author_signature(), core.forward_author_signature());
    assert_eq!(message.url(), core.url());
    assert_eq!(MessageId::from(&message).0, core.id.0);
    assert_eq!(MessageId::from(message).0, core.id.0);
}

#[test]
fn links_use_bare_channel_ids_and_keep_thread_and_comment_targets() {
    use teloxide_core::types as core;

    for (id, name) in [
        (-1_001_160_242_915, Some("news")),
        (-1_001_160_242_915, None),
        (-42, None),
        (42, Some("alice")),
    ] {
        let chat = ChatId(id);
        let old = core::ChatId(id);
        assert_eq!(
            Message::url_of(chat, name, MessageId(5)),
            core::Message::url_of(old, name, core::MessageId(5))
        );
        assert_eq!(
            Message::comment_url_of(chat, name, MessageId(5), MessageId(8)),
            core::Message::comment_url_of(old, name, core::MessageId(5), core::MessageId(8))
        );
        assert_eq!(
            Message::url_in_thread_of(chat, name, MessageId(5), MessageId(8)),
            core::Message::url_in_thread_of(old, name, core::MessageId(5), core::MessageId(8))
        );
    }
}

#[test]
fn dice_preserves_the_attached_keyboard() {
    let msg = round_trip(json!({
        "dice": {"emoji":"🎲","value":2},
        "reply_markup":{"inline_keyboard":[[{"text":"Again","callback_data":"again"}]]}
    }));
    assert_eq!(msg.dice().unwrap().value, 2_u8);
    assert_eq!(msg.reply_markup().unwrap().inline_keyboard[0][0].text, "Again");
}

#[test]
fn new_events_use_the_same_thread_name_as_messages_and_topics() {
    let json = json!({"chat": common::private_chat(42), "message_thread_id": 7, "draft_id": 3});
    let event: teloxide_types::MessageGenerationStopped = from_value(json.clone()).unwrap();
    assert_eq!(event.thread_id, Some(ThreadId(MessageId(7))));
    assert_eq!(to_value(&event).unwrap(), json);
    assert_eq!(to_value(event.thread_id(ThreadId(MessageId(9)))).unwrap()["message_thread_id"], 9);
}
