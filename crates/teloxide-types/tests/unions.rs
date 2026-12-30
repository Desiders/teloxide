mod common;

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{from_value, json, to_value, Value};
use teloxide_types::{
    BotCommandScope, BotCommandScopeDefault, ChatMember, InlineQueryResult, InputMessageContent,
    InputRichMedia, MaybeInaccessibleMessage, PassportElementError, ReactionType, RichBlock,
    RichText,
};

fn round_trip<T: DeserializeOwned + Serialize>(json: Value) -> T {
    let decoded: T = from_value(json.clone()).unwrap();
    assert_eq!(to_value(&decoded).unwrap(), json);
    decoded
}

#[test]
fn concrete_and_wrapped_values_share_a_single_discriminator() {
    let scope = BotCommandScopeDefault {};
    let expected = r#"{"type":"default"}"#;
    assert_eq!(serde_json::to_string(&scope).unwrap(), expected);
    assert_eq!(serde_json::to_string(&BotCommandScope::from(scope)).unwrap(), expected);
    assert!(from_value::<ReactionType>(json!({"type": "future_reaction"})).is_err());
}

#[test]
fn telegram_tags_can_differ_from_rust_variant_names() {
    let member = round_trip::<ChatMember>(json!({
        "status": "creator", "is_anonymous": false,
        "user": {"id": 4, "is_bot": false, "first_name": "Ann"}
    }));
    assert!(member.is_owner());
    let error = round_trip::<PassportElementError>(json!({
        "source": "data", "type": "personal_details", "field_name": "first_name",
        "data_hash": "abc", "message": "invalid name"
    }));
    assert!(matches!(error.kind, teloxide_types::PassportElementErrorKind::DataField(_)));
}

#[test]
fn cached_and_remote_results_share_a_tag() {
    let cached = round_trip::<InlineQueryResult>(json!({
        "type": "photo", "id": "p", "photo_file_id": "cached"
    }));
    assert!(matches!(cached, InlineQueryResult::CachedPhoto(_)));
    let remote = round_trip::<InlineQueryResult>(json!({
        "type": "photo", "id": "p", "photo_url": "https://example.com/p.jpg",
        "thumbnail_url": "https://example.com/t.jpg"
    }));
    assert!(matches!(remote, InlineQueryResult::Photo(_)));
}

#[test]
fn venues_are_more_specific_than_locations() {
    let mut point = json!({"latitude": 51.5, "longitude": -0.1});
    assert!(matches!(
        round_trip::<InputMessageContent>(point.clone()),
        InputMessageContent::Location(_)
    ));
    point["title"] = json!("Tower");
    point["address"] = json!("London");
    assert!(matches!(round_trip::<InputMessageContent>(point), InputMessageContent::Venue(_)));
}

#[test]
fn zero_date_marks_an_inaccessible_message() {
    let mut message = json!({"chat": common::private_chat(2), "message_id": 7, "date": 0});
    assert!(matches!(
        round_trip::<MaybeInaccessibleMessage>(message.clone()),
        MaybeInaccessibleMessage::Inaccessible(_)
    ));
    message["date"] = json!(123);
    assert!(matches!(
        round_trip::<MaybeInaccessibleMessage>(message),
        MaybeInaccessibleMessage::Regular(_)
    ));
}

#[test]
fn rich_text_combines_strings_arrays_and_nested_objects() {
    let block = round_trip::<RichBlock>(json!({
        "type": "heading", "size": 2,
        "text": ["a", {"type": "bold", "text": {"type": "italic", "text": "b"}}]
    }));
    let RichBlock::SectionHeading(heading) = block else { panic!("expected heading") };
    let RichText::Array(parts) = heading.text else { panic!("expected rich text array") };
    assert!(matches!(parts.as_slice(), [RichText::String(_), RichText::Bold(_)]));
}

#[test]
fn rich_message_media_supports_voice_notes() {
    let media = round_trip::<InputRichMedia>(json!({"type": "voice_note", "media": "cached"}));
    assert!(matches!(media, InputRichMedia::VoiceNote(_)));
}

#[test]
fn concrete_media_validate_their_own_tag() {
    use teloxide_types::InputRichBlockPhoto;

    let mut data = json!({"type":"photo", "photo":{"type":"video", "media":"cached"}});
    assert!(from_value::<InputRichBlockPhoto>(data.clone()).is_err());
    data["photo"] = json!({"media":"cached"});
    assert!(from_value::<InputRichBlockPhoto>(data.clone()).is_err());
    data["photo"]["type"] = json!("photo");
    round_trip::<InputRichBlockPhoto>(data);
}

#[test]
fn an_inaccessible_message_always_carries_zero_date() {
    use teloxide_types::{InaccessibleMessage, MessageId};

    let chat = from_value(json!({"type":"private", "id":4})).unwrap();
    let mut data = to_value(InaccessibleMessage::new(chat, MessageId(3))).unwrap();
    assert_eq!(data["date"], 0);
    data["date"] = json!(123);
    assert!(from_value::<InaccessibleMessage>(data).is_err());
}

#[test]
fn rich_messages_and_poll_media_select_one_content_field() {
    use teloxide_types::{InputRichMessage, PollMedia};

    assert_eq!(to_value(InputRichMessage::markdown("hello")).unwrap(), json!({"markdown":"hello"}));
    round_trip::<InputRichMessage>(json!({"blocks":[{"type":"paragraph","text":"rich"}]}));
    assert!(from_value::<InputRichMessage>(json!({"html":"one","markdown":"two"})).is_err());
    assert!(from_value::<InputRichMessage>(json!({})).is_err());
    round_trip::<PollMedia>(json!({}));
    round_trip::<PollMedia>(json!({"photo":[]}));
    assert!(from_value::<PollMedia>(json!({"photo":[],"location":{"latitude":1,"longitude":2}}))
        .is_err());
}
