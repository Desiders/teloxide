mod common;

use serde_json::{from_value, json, to_value};
use teloxide_core::types as core;
use teloxide_types::{
    AllowedUpdate, ButtonRequest, ChatAction, ChatId, CustomEmojiId, InlineKeyboardButton,
    InlineKeyboardButtonKind, InlineQueryResultsButton, KeyboardButton, MessageEntity,
    MessageEntityKind, RichMessageButton, RichText, Update, UpdateId, UpdateKind, UserId,
};

#[test]
fn update_variants_and_filters_share_the_same_wire_names() {
    let data = json!({
        "update_id": 25,
        "stopped_message_generation": {
            "chat": common::private_chat(100),
            "draft_id": 7
        }
    });
    let update: Update = from_value(data.clone()).unwrap();
    assert_eq!(update.id, UpdateId(25));
    assert!(matches!(update.kind, UpdateKind::StoppedMessageGeneration(_)));
    assert_eq!(to_value(update).unwrap(), data);
    assert_eq!(
        to_value(AllowedUpdate::StoppedMessageGeneration).unwrap(),
        "stopped_message_generation"
    );
    assert_eq!(
        to_value(AllowedUpdate::EditedMessage).unwrap(),
        to_value(core::AllowedUpdate::EditedMessage).unwrap()
    );
    assert_eq!(
        to_value(ChatAction::UploadVoice).unwrap(),
        to_value(core::ChatAction::UploadVoice).unwrap()
    );
    assert_eq!(to_value(ChatAction::ChooseSticker).unwrap(), "choose_sticker");
}

#[test]
fn unknown_updates_do_not_discard_the_batch() {
    let batch = json!([
        {"update_id": 1, "future_event": {"key": "value"}},
        {"update_id": 2, "message": {"chat": common::private_chat(42), "message_id": 3, "date": 123}}
    ]);
    let updates: Vec<Update> = from_value(batch.clone()).unwrap();
    assert!(matches!(updates[0].kind, UpdateKind::Error(_)));
    assert!(matches!(updates[1].kind, UpdateKind::Message(_)));
    assert_eq!(to_value(updates).unwrap(), batch);
}

#[test]
fn entity_payloads_are_flattened_and_keep_utf16_offsets() {
    let pre = MessageEntity::pre(None, 2, 3);
    assert_eq!(
        MessageEntity::bold(0, 1)
            .kind(MessageEntityKind::Pre { language: None })
            .offset(2)
            .length(3),
        pre
    );
    let link = MessageEntity::text_mention_id(UserId(42), 0, 2);
    assert_eq!(link, MessageEntity::text_link(UserId(42).url(), 0, 2));
    assert_eq!(to_value(pre).unwrap(), json!({"type": "pre", "offset": 2, "length": 3}));
    let data = json!({"type":"date_time", "offset":2, "length":4, "unix_time":123});
    let entity: MessageEntity = from_value(data.clone()).unwrap();
    assert!(
        matches!(entity.kind, MessageEntityKind::DateTime { unix_time, date_time_format: None } if unix_time.timestamp() == 123)
    );
    assert_eq!(to_value(entity).unwrap(), data);
    assert_eq!(
        to_value(MessageEntity::bank_card_number(0, 4)).unwrap()["type"],
        "bank_card_number"
    );
}

#[test]
fn button_metadata_is_independent_of_its_action() {
    let button = InlineKeyboardButton::callback("Show", "show")
        .style("primary")
        .icon_custom_emoji_id(CustomEmojiId("77".into()));
    let data =
        json!({"text":"Show","style":"primary","icon_custom_emoji_id":"77","callback_data":"show"});
    assert_eq!(to_value(&button).unwrap(), data);
    assert_eq!(from_value::<InlineKeyboardButton>(data).unwrap(), button);
    let disabled: InlineKeyboardButton = from_value(json!({"text":"Wait","disabled":{}})).unwrap();
    assert!(matches!(disabled.kind, InlineKeyboardButtonKind::Disabled(_)));
    assert!(from_value::<InlineKeyboardButton>(json!({"text":"Pay","pay":false})).is_err());
}

#[test]
fn keyboard_buttons_allow_zero_or_one_request() {
    let plain = KeyboardButton::new("Plain");
    let data = json!({"text":"Plain"});
    assert_eq!(to_value(&plain).unwrap(), data);
    assert_eq!(from_value::<KeyboardButton>(data).unwrap(), plain);

    let contact = KeyboardButton::new("Share").request(ButtonRequest::Contact).style("success");
    let data = json!({"text":"Share","request_contact":true,"style":"success"});
    assert_eq!(to_value(&contact).unwrap(), data);
    assert_eq!(from_value::<KeyboardButton>(data).unwrap(), contact);
    assert!(from_value::<KeyboardButton>(json!({"text":"Share","request_location":false})).is_err());
    assert!(from_value::<KeyboardButton>(json!({
        "text": "Share", "request_contact": true, "request_location": true
    }))
    .is_err());
}

#[test]
fn inline_results_and_rich_buttons_require_one_action() {
    let start = InlineQueryResultsButton::start_parameter("Go", "start");
    let data = json!({"text":"Go","start_parameter":"start"});
    assert_eq!(to_value(&start).unwrap(), data);
    assert_eq!(from_value::<InlineQueryResultsButton>(data).unwrap(), start);
    assert!(from_value::<InlineQueryResultsButton>(json!({"text":"Go"})).is_err());

    let rich = RichMessageButton::callback(RichText::String("Go".into()), "go").style("primary");
    let data = json!({"text":"Go","callback_data":"go","style":"primary"});
    assert_eq!(to_value(&rich).unwrap(), data);
    assert_eq!(from_value::<RichMessageButton>(data).unwrap(), rich);
    assert!(from_value::<RichMessageButton>(json!({
        "text": "Go", "callback_data": "go", "disabled": {}
    }))
    .is_err());
}

#[test]
fn update_accessors_follow_message_payloads_and_nested_mentions() {
    let data = json!({
        "update_id": 1, "message": {
            "message_id": 4, "date": 1234, "chat":{"id":12,"type":"private"},
            "from": {"id": 5, "first_name":"Ann", "is_bot":false},
            "text":"Bob",
            "entities":[{"type":"text_mention", "offset":0,"length":3,
                "user":{"id":6, "first_name":"Bob", "is_bot":false}}],
            "reply_to_message":{
                "message_id": 2, "date": 1220, "chat":{"id":12,"type":"private"},
                "from":{"id":7, "first_name":"Carol", "is_bot":false}, "text":"Hi"
            }
        }
    });
    let update: Update = from_value(data.clone()).unwrap();
    let reference: core::Update = serde_json::from_str(&data.to_string()).unwrap();
    assert_eq!(update.from().unwrap().id.0, reference.from().unwrap().id.0);
    assert_eq!(update.chat().unwrap().id.0, reference.chat().unwrap().id.0);
    assert_eq!(update.chat().unwrap().is_private(), reference.chat().unwrap().is_private());
    assert_eq!(
        update.mentioned_users().map(|u| u.id.0).collect::<Vec<_>>(),
        reference.mentioned_users().map(|u| u.id.0).collect::<Vec<_>>()
    );
}

#[test]
fn update_accessors_follow_boost_and_callback_payloads() {
    let boost: Update = from_value(json!({
        "update_id": 5, "chat_boost": {
            "chat": {"id":9, "type":"private"},
            "boost":{"boost_id":"a", "add_date":126, "expiration_date":234,
                "source":{"source":"premium", "user":{"id":3,"first_name":"Ann","is_bot":false}}}
        }
    }))
    .unwrap();
    assert_eq!(boost.chat().unwrap().id, ChatId(9));
    assert_eq!(boost.from().unwrap().id, UserId(3));

    let callback: Update = from_value(json!({
        "update_id": 6, "callback_query": {
            "id": "request", "chat_instance":"test",
            "from":{"id": 3, "first_name":"Ann", "is_bot":false},
            "message":{"message_id": 8, "chat":{"id": 9, "type":"private"}, "date":0},
            "data":"button"
        }
    }))
    .unwrap();
    assert_eq!(callback.chat().unwrap().id, ChatId(9));
    assert_eq!(callback.from().unwrap().id, UserId(3));
}
