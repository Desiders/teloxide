use std::mem::discriminant;

use serde_json::{from_value, json, to_value};
use teloxide_core::types as core;
use teloxide_types::*;
use url::Url;

#[test]
fn inline_results_keep_core_constructors_and_wire_format() {
    let url = || Url::parse("https://example.org/file").unwrap();
    let file = || FileId("cached".into());
    let seconds = Seconds::from_seconds(60);
    let text = InputMessageContent::Text(
        InputMessageContentText::new("Hello").entities([MessageEntity::bold(0, 5)]),
    );
    let results: [InlineQueryResult; 20] = [
        InlineQueryResultArticle::new("1", "Article", text).url(url()).into(),
        InlineQueryResultAudio::new("2", url(), "Audio").audio_duration(seconds).into(),
        InlineQueryResultContact::new("3", "123", "Ann").thumbnail_width(100_u32).into(),
        InlineQueryResultDocument::new("4", "Document", url(), "application/pdf".parse().unwrap())
            .into(),
        InlineQueryResultGame::new("5", "game").game_short_name("next").into(),
        InlineQueryResultGif::new("6", url(), url()).gif_duration(seconds).into(),
        InlineQueryResultLocation::new("7", "Location", 10.0, 20.0)
            .live_period(LivePeriod::Timeframe(seconds))
            .heading(120_u16)
            .proximity_alert_radius(50_u32)
            .into(),
        InlineQueryResultMpeg4Gif::new("8", url(), url()).mpeg4_duration(seconds).into(),
        InlineQueryResultPhoto::new("9", url(), url()).photo_width(100_u32).into(),
        InlineQueryResultVenue::new("10", 10.0, 20.0, "Venue", "Address").into(),
        InlineQueryResultVideo::new("11", url(), "video/mp4".parse().unwrap(), url(), "Video")
            .video_duration(seconds)
            .video_height(1080_u32)
            .into(),
        InlineQueryResultVoice::new("12", url(), "Voice").voice_duration(seconds).into(),
        InlineQueryResultCachedAudio::new("13", file()).into(),
        InlineQueryResultCachedDocument::new("14", "Document", file()).into(),
        InlineQueryResultCachedGif::new("15", file()).into(),
        InlineQueryResultCachedMpeg4Gif::new("16", file()).into(),
        InlineQueryResultCachedPhoto::new("17", file()).show_caption_above_media(false).into(),
        InlineQueryResultCachedSticker::new("18", file()).into(),
        InlineQueryResultCachedVideo::new("19", file(), "Video").into(),
        InlineQueryResultCachedVoice::new("20", file(), "Voice").into(),
    ];

    for result in results {
        let value = to_value(&result).unwrap();
        let original: core::InlineQueryResult = from_value(value.clone()).unwrap();
        assert_eq!(to_value(original).unwrap(), value);
        let decoded: InlineQueryResult = from_value(value.clone()).unwrap();
        assert_eq!(discriminant(&decoded), discriminant(&result));
        assert_eq!(to_value(decoded).unwrap(), value);
    }
}

#[test]
fn inline_message_content_keeps_teloxide_names_and_builders() {
    let location = InputMessageContentLocation::new(1.0, 2.0).live_period(LivePeriod::Indefinite);
    assert_eq!(to_value(&location).unwrap()["live_period"], 0x7fff_ffff);
    let contents = [
        InputMessageContent::Location(location),
        InputMessageContent::Venue(
            InputMessageContentVenue::new(1.0, 2.0, "Cafe", "Address").foursquare_id("1"),
        ),
        InputMessageContent::Contact(InputMessageContentContact::new("123", "Ann").last_name("B")),
        InputMessageContent::Invoice(
            InputMessageContentInvoice::new(
                "Coffee",
                "Details",
                "order",
                "USD",
                [LabeledPrice::new("Coffee", 100_u32)],
            )
            .photo_width(800_u32)
            .photo_height(600_u32)
            .max_tip_amount(20_u32)
            .suggested_tip_amounts([10_u32, 20]),
        ),
    ];
    for content in contents {
        let value = to_value(&content).unwrap();
        let decoded: InputMessageContent = from_value(value.clone()).unwrap();
        assert_eq!(discriminant(&decoded), discriminant(&content));
        assert_eq!(to_value(decoded).unwrap(), value);
    }
}

#[test]
fn media_conversion_returns_the_primary_file() {
    let file = |id: &'static str| InputFile::file_id(id.into());
    let paid = InputPaidMedia::Video(Box::new(
        InputPaidMediaVideo::new(file("video"))
            .thumbnail(file("thumb"))
            .cover(file("cover"))
            .width(1920_u16)
            .duration(Seconds::from_seconds(7000))
            .supports_streaming(true),
    ));
    assert_eq!(to_value(InputFile::from(paid)).unwrap(), "video");
    let live = InputMedia::LivePhoto(InputMediaLivePhoto::new(file("clip"), file("photo")));
    assert_eq!(to_value(InputFile::from(live)).unwrap(), "clip");
}

#[test]
fn callback_includes_users_only_from_accessible_messages() {
    let mut callback: CallbackQuery = from_value(json!({
        "id":"query", "chat_instance":"chat",
        "from":{"id":1, "first_name":"Ann", "is_bot":false},
        "message":{
            "message_id":5, "date":10, "chat":{"id":1, "type":"private"},
            "from":{"id":2, "first_name":"Bot", "is_bot":true}, "text":"Hello"
        }
    }))
    .unwrap();
    assert_eq!(callback.regular_message().unwrap().text(), Some("Hello"));
    assert!(callback.mentioned_users().map(|u| u.id).eq([UserId(1), UserId(2)]));
    callback.message = Some(
        from_value(json!({
            "message_id":5, "date":0, "chat":{"id":1, "type":"private"}
        }))
        .unwrap(),
    );
    assert!(callback.regular_message().is_none());
    assert!(callback.mentioned_users().map(|u| u.id).eq([UserId(1)]));
}
