use serde_json::{from_value, json, to_value, Value};
use teloxide_types::{ExternalReplyInfo, ExternalReplyInfoKind, MessageId};

fn reply() -> Value {
    json!({
        "origin": {"type":"hidden_user", "sender_user_name":"Pat", "date":123},
        "message_id": 42
    })
}

#[test]
fn text_replies_keep_their_origin_without_a_media_key() {
    let data = reply();
    let info: ExternalReplyInfo = from_value(data.clone()).unwrap();
    assert_eq!(info.message_id, Some(MessageId(42)));
    assert!(matches!(info.kind, ExternalReplyInfoKind::Empty {}));
    assert_eq!(to_value(info).unwrap(), data);
}

#[test]
fn replies_keep_the_legacy_media_enum_and_new_variants() {
    let mut photo = reply();
    photo["photo"] = json!([{"file_id":"f", "file_unique_id":"u", "width":1, "height":2}]);
    photo["has_media_spoiler"] = json!(true);
    let info: ExternalReplyInfo = from_value(photo.clone()).unwrap();
    assert!(matches!(info.kind, ExternalReplyInfoKind::Photo(_)));
    assert!(info.has_media_spoiler);
    assert_eq!(to_value(info).unwrap(), photo);

    let mut widget = reply();
    widget["widget"] = json!({"html":"<p>New</p>"});
    let info: ExternalReplyInfo = from_value(widget.clone()).unwrap();
    assert!(matches!(info.kind, ExternalReplyInfoKind::Widget(_)));
    assert_eq!(to_value(info).unwrap(), widget);
}

#[test]
fn venue_has_priority_over_its_legacy_location() {
    let mut data = reply();
    let location = json!({"latitude":51.5,"longitude":-0.1});
    data["location"] = location.clone();
    data["venue"] = json!({"location":location,"title":"Tower","address":"London"});
    let info: ExternalReplyInfo = from_value(data.clone()).unwrap();
    assert!(matches!(info.kind, ExternalReplyInfoKind::Venue(_)));
    data["venue"] = json!({});
    assert!(from_value::<ExternalReplyInfo>(data).is_err());
}
