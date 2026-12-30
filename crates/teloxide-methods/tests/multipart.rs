use std::{collections::HashMap, future::poll_fn, pin::Pin, sync::Arc, time::Duration};

use axum::{
    body::{Body, HttpBody},
    http::HeaderMap,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use teloxide_core::{requests::Request, Bot};
use teloxide_methods::{setters::*, BotMethods};
use teloxide_types::{
    ChatId, InlineKeyboardButton, InlineKeyboardMarkup, InputFile, InputMedia, InputMediaPhoto,
    InputMediaVideo, InputPollOption, InputPollOptionMedia, InputRichMedia, InputRichMessage,
    InputRichMessageMedia, MediaKind, Message, MessageId, ReplyParameters, SuggestedPostParameters,
};
use tokio::{
    io::{duplex, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
    task::JoinHandle,
    time::timeout,
};

#[test]
fn converting_an_upload_preserves_its_attachment_id() {
    let original = teloxide_core::types::InputFile::memory("content");
    let reference = serde_json::to_value(&original).unwrap();
    assert!(reference.as_str().unwrap().starts_with("attach://"));
    let wrapped = InputFile::from(original);
    assert_eq!(serde_json::to_value(&wrapped).unwrap(), reference);
    let recovered: teloxide_core::types::InputFile = wrapped.into();
    assert_eq!(serde_json::to_value(recovered).unwrap(), reference);
}

#[tokio::test]
async fn direct_upload_survives_sending_by_reference() {
    let api = Router::new().route(
        "/bot/setChatPhoto",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            assert_eq!(parts.len(), 3);
            assert_eq!(parts["chat_id"], ("-42", None));
            assert_upload(&parts, parts["photo"].0, "chat.jpg", "chat photo");
            Json(json!({"ok": true, "result": true}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let photo = InputFile::read(&b"chat photo"[..]).file_name("chat.jpg");
    let request = bot.set_chat_photo(ChatId(-42), photo);
    request.send_ref().await.unwrap();
    request.send().await.unwrap();
    server.abort();
}

#[tokio::test]
async fn empty_and_populated_objects_are_json_parts() {
    let api = Router::new().route(
        "/bot/sendVideo",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            assert_eq!(parts["suggested_post_parameters"], ("{}", None));
            let reply: Value = serde_json::from_str(parts["reply_parameters"].0).unwrap();
            assert_eq!(reply, json!({"message_id": 7, "quote": "Example"}));
            assert_eq!(parts["video"], ("existing", None));
            assert!(!parts.contains_key("ephemeral_message_parameters"));
            Json(json!({"ok": true, "result": {
                "message_id": 8, "chat": {"id": 42,"type":"private"}, "date": 123,
                "text": "OK"
            }}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let request = bot
        .send_video(ChatId(42), InputFile::file_id("existing".into()))
        .suggested_post_parameters(SuggestedPostParameters::default())
        .reply_parameters(ReplyParameters::new(MessageId(7)).quote("Example".into()));
    request.send_ref().await.unwrap();
    request.send().await.unwrap();
    server.abort();
}

#[tokio::test]
async fn owned_media_group_streams_video_before_the_reader_reaches_eof() {
    check_video_stream(false, std::convert::identity).await;
}

#[tokio::test]
async fn borrowed_video_can_be_replayed() {
    check_video_stream(true, std::convert::identity).await;
}

#[cfg(feature = "throttle")]
fn without_retries(bot: Bot) -> teloxide_methods::adaptors::Throttle<Bot> {
    use teloxide_methods::adaptors::throttle::{Settings, Throttle};

    Throttle::spawn_with_settings(bot, Settings::default().no_retry())
}

#[cfg(feature = "throttle")]
#[tokio::test]
async fn throttle_without_retries_streams_before_eof() {
    check_video_stream(false, without_retries).await;
}

async fn check_video_stream<R: BotMethods>(replay: bool, adapt: impl FnOnce(Bot) -> R) {
    // A single-owner upload must reach the server before EOF. For send_ref
    // core controls how much data it caches before starting the first send.
    const CHUNK: usize = 64 * 1024;
    const CHUNKS: usize = 40;
    let received = Arc::new(Notify::new());
    let gate = received.clone();
    let api = Router::new().route(
        "/bot/sendMediaGroup",
        post(move |mut body: Body| async move {
            let mut video_bytes = 0;
            while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
                if let Ok(bytes) = frame.unwrap().into_data() {
                    // The headers and remaining form fields are ASCII.
                    let n = bytes.iter().filter(|&&b| b == 0xff).count();
                    if video_bytes == 0 && n > 0 {
                        gate.notify_one();
                    }
                    video_bytes += n;
                }
            }
            assert_eq!(video_bytes, CHUNK * CHUNKS);
            Json(json!({"ok": true, "result": []}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let bot = adapt(bot);
    let (mut producer, reader) = duplex(CHUNK);
    let file = InputFile::read(reader).file_name("video.mp4");
    let media = [
        InputMedia::Photo(InputMediaPhoto::new(InputFile::file_id("existing".into()))),
        InputMedia::Video(InputMediaVideo::new(file)),
    ];
    let write = async move {
        let chunk = vec![0xff; CHUNK];
        producer.write_all(&chunk).await.unwrap();
        if !replay {
            received.notified().await;
        }
        for _ in 1..CHUNKS {
            producer.write_all(&chunk).await.unwrap();
        }
        producer.shutdown().await.unwrap();
    };
    let send = async {
        let request = bot.send_media_group(ChatId(-42), media);
        if replay {
            request.send_ref().await.unwrap();
        }
        request.send().await.unwrap();
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(send, write);
    })
    .await
    .expect("no video bytes reached the server before EOF");
    server.abort();
}

#[tokio::test]
async fn media_group_uploads_nested_files_and_leaves_file_ids_alone() {
    let api = Router::new().route(
        "/bot/sendMediaGroup",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            assert_eq!(parts.len(), 6);
            assert_eq!(parts["chat_id"], ("-42", None));
            assert_eq!(parts["disable_notification"], ("true", None));
            let media: Vec<Value> = serde_json::from_str(parts["media"].0).unwrap();
            assert_eq!(media.len(), 3);
            assert_eq!(media[0]["type"], "photo");
            assert_upload(&parts, media[0]["media"].as_str().unwrap(), "photo.jpg", "photo");
            assert_eq!(media[1]["type"], "video");
            assert_upload(&parts, media[1]["media"].as_str().unwrap(), "film.mp4", "video");
            assert_upload(&parts, media[1]["thumbnail"].as_str().unwrap(), "thumb.jpg", "thumb");
            assert_eq!(media[2], json!({"type": "photo", "media": "existing"}));
            Json(json!({"ok": true, "result": []}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let mut video = InputMediaVideo::new(InputFile::memory("video").file_name("film.mp4"));
    video.thumbnail = Some(InputFile::memory("thumb").file_name("thumb.jpg"));
    let media = [
        InputMedia::Photo(InputMediaPhoto::new(InputFile::memory("photo").file_name("photo.jpg"))),
        InputMedia::Video(video),
        InputMedia::Photo(InputMediaPhoto::new(InputFile::file_id("existing".into()))),
    ];
    let request = bot.send_media_group(ChatId(-42), media).disable_notification(true);
    assert!(request.send_ref().await.unwrap().is_empty());
    assert!(request.send().await.unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn rich_message_uploads_embedded_media_and_serializes_the_keyboard() {
    const HTML: &str = r#"<p>Clouds</p><img src="tg://photo?id=sky">"#;
    let api = Router::new().route(
        "/bot/sendRichMessage",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            assert_eq!(parts.len(), 4);
            assert_eq!(parts["chat_id"], ("42", None));
            let rich: Value = serde_json::from_str(parts["rich_message"].0).unwrap();
            let upload = rich["media"][0]["media"]["media"].as_str().unwrap();
            assert_upload(&parts, upload, "sky.jpg", "clouds");
            assert_eq!(rich, json!({
                "html": HTML,
                "media": [{"id": "sky", "media": {"type": "photo", "media": upload}}]
            }));
            let keyboard: Value = serde_json::from_str(parts["reply_markup"].0).unwrap();
            assert_eq!(keyboard, json!({
                "inline_keyboard": [[{"text": "Next", "callback_data": "next"}]]
            }));
            Json(json!({"ok": true, "result": {
                "message_id": 21, "date": 123, "chat": {"id": 42, "type": "private"},
                "text": "Clouds", "rich_message": {"blocks": [{"type": "paragraph", "text": "Clouds"}]}
            }}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let photo = InputMediaPhoto::new(InputFile::memory("clouds").file_name("sky.jpg"));
    let rich = InputRichMessage::html(HTML)
        .media(vec![InputRichMessageMedia::new("sky", InputRichMedia::Photo(photo))]);
    let keyboard =
        InlineKeyboardMarkup::new(vec![vec![InlineKeyboardButton::callback("Next", "next")]]);
    let message: Message = teloxide_methods::addon(&bot)
        .send_rich_message(ChatId(42), rich)
        .reply_markup(keyboard)
        .await
        .unwrap();
    server.abort();
    assert_eq!(message.id, MessageId(21));
    assert_eq!(message.text(), Some("Clouds"));
    assert!(matches!(message.media_kind(), Some(MediaKind::RichMessage(_))));
}

#[tokio::test]
async fn inline_query_button_is_one_json_part() {
    use teloxide_types::{InlineQueryId, InlineQueryResultsButton};

    let api = Router::new().route(
        "/bot/answerInlineQuery",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            let button: Value = serde_json::from_str(parts["button"].0).unwrap();
            assert_eq!(button, json!({"text": "Go", "start_parameter": "open"}));
            assert_eq!(parts["results"].0, "[]");
            Json(json!({"ok": true, "result": true}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    teloxide_methods::addon(&bot)
        .answer_inline_query(InlineQueryId("query".into()), [])
        .button(InlineQueryResultsButton::start_parameter("Go", "open"))
        .await
        .unwrap();
    server.abort();
}

#[tokio::test]
async fn poll_options_upload_video_thumbnail_and_cover_but_preserve_a_remote_url() {
    const URL: &str = "https://example.com/sky.jpg";
    let api = Router::new().route(
        "/bot/sendPoll",
        post(|headers: HeaderMap, body: String| async move {
            let parts = parse_parts(&headers, &body);
            assert_eq!(parts.len(), 6);
            assert_eq!(parts["chat_id"], ("42", None));
            assert_eq!(parts["question"], ("Which view?", None));
            let options: Value = serde_json::from_str(parts["options"].0).unwrap();
            let video = &options[0]["media"];
            assert_upload(&parts, video["media"].as_str().unwrap(), "sea.mp4", "waves");
            assert_upload(&parts, video["thumbnail"].as_str().unwrap(), "thumb.jpg", "thumb");
            assert_upload(&parts, video["cover"].as_str().unwrap(), "cover.jpg", "cover");
            assert_eq!(video["type"], "video");
            assert_eq!(
                options,
                json!([
                    {"text": "Sea", "media": video},
                    {"text": "Sky", "media": {"type": "photo", "media": URL}}
                ])
            );
            Json(json!({"ok": true, "result": {
                "message_id": 22, "date": 124, "chat": {"id": 42, "type": "private"},
                "poll": {
                    "id": "poll", "question": "Which view?", "options": [
                        {"persistent_id": "sea", "text": "Sea", "voter_count": 0},
                        {"persistent_id": "sky", "text": "Sky", "voter_count": 0}
                    ],
                    "total_voter_count": 0, "is_closed": false, "is_anonymous": true,
                    "type": "regular", "allows_multiple_answers": false,
                    "allows_revoting": true, "members_only": false
                }
            }}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let video = InputMediaVideo::new(InputFile::memory("waves").file_name("sea.mp4"))
        .thumbnail(InputFile::memory("thumb").file_name("thumb.jpg"))
        .cover(InputFile::memory("cover").file_name("cover.jpg"));
    let photo = InputMediaPhoto::new(InputFile::url(URL.parse().unwrap()));
    let options = [
        InputPollOption::new("Sea").media(InputPollOptionMedia::Video(video)),
        InputPollOption::new("Sky").media(InputPollOptionMedia::Photo(photo)),
    ];
    let request = bot.send_poll(ChatId(42), "Which view?", options);
    request.send_ref().await.unwrap();
    let message: Message = request.send().await.unwrap();
    server.abort();
    let Some(MediaKind::Poll(media)) = message.media_kind() else { panic!("expected poll") };
    assert_eq!(media.poll.options[1].text, "Sky");
}

async fn mock_bot(api: Router) -> (Bot, JoinHandle<()>) {
    serve(api, Bot::new("")).await
}

async fn serve(api: Router, bot: Bot) -> (Bot, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    (bot.set_api_url(url.parse().unwrap()), server)
}

// The fixtures only use UTF-8 data and simple filenames.
type Parts<'a> = HashMap<&'a str, (&'a str, Option<&'a str>)>;

fn parse_parts<'a>(headers: &HeaderMap, body: &'a str) -> Parts<'a> {
    let boundary = headers["content-type"]
        .to_str()
        .unwrap()
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let body = body.strip_suffix(&format!("--{boundary}--\r\n")).unwrap();
    let mut parts = HashMap::new();
    for part in body.split(&format!("--{boundary}\r\n")).skip(1) {
        let (header, data) = part.split_once("\r\n\r\n").unwrap();
        let disposition = header
            .strip_prefix("Content-Disposition: form-data; name=\"")
            .unwrap()
            .strip_suffix('"')
            .unwrap();
        let (name, filename) = match disposition.split_once("\"; filename=\"") {
            Some((name, filename)) => (name, Some(filename)),
            None => (disposition, None),
        };
        let data = data.strip_suffix("\r\n").unwrap();
        assert!(parts.insert(name, (data, filename)).is_none());
    }
    parts
}

fn assert_upload(parts: &Parts<'_>, reference: &str, filename: &str, data: &str) {
    let name = reference.strip_prefix("attach://").unwrap();
    assert!(!name.is_empty());
    assert_eq!(parts[name], (data, Some(filename)));
}

#[tokio::test]
async fn large_video_upload_needs_no_in_memory_video_buffer() {
    stream_video::<{ 64 * 1024 * 1024 }>(Bot::new("")).await;
}

#[tokio::test]
#[ignore = "manual 2 GiB loopback transfer to check peak memory"]
async fn stream_two_gibibytes() {
    // The 17-second client default includes the time spent reading the
    // stream. Allow a full transfer on a busy machine in debug mode.
    let client = teloxide_core::net::default_reqwest_settings()
        .timeout(Duration::from_secs(120))
        .build()
        .unwrap();
    stream_video::<{ 2 * 1024 * 1024 * 1024 }>(Bot::with_client("", client)).await;
}

async fn stream_video<const SIZE: u64>(bot: Bot) {
    use tokio::io::AsyncReadExt;

    let api = Router::new().route(
        "/bot/sendVideo",
        post(|mut body: Body| async move {
            let mut size = 0;
            while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
                if let Ok(bytes) = frame.unwrap().into_data() {
                    size += bytes.len() as u64;
                }
            }
            // The only bytes beyond the synthetic video are the form fields
            // and boundaries. The receiver never buffers the whole body.
            assert!((SIZE..SIZE + 4096).contains(&size));
            Json(json!({"ok": true, "result": {
                "message_id": 8, "chat": {"id": 42,"type":"private"}, "date": 123,
                "video": {"width": 1280, "height": 720, "duration": 30, "file_size": SIZE,
                    "file_id":"remote", "file_unique_id":"unique"}
            }}))
        }),
    );
    let (bot, server) = serve(api, bot).await;
    #[cfg(feature = "throttle")]
    let bot = without_retries(bot);
    let video = InputFile::read(tokio::io::repeat(0x55).take(SIZE)).file_name("movie.mp4");
    let message = bot.send_video(ChatId(42), video).await.unwrap();
    let Some(MediaKind::Video(media)) = message.media_kind() else { panic!("expected video") };
    assert_eq!(media.video.file.size, Some(SIZE));
    server.abort();
}

#[tokio::test]
async fn disk_uploads_are_reopened_for_each_request() {
    const LOGO: &[u8] = include_bytes!("../../../media/teloxide-core-logo.png");
    let api = Router::new().route(
        "/bot/setChatPhoto",
        post(|headers: HeaderMap, body: axum::body::Bytes| async move {
            if let Some(length) = headers.get("content-length") {
                assert_eq!(length.to_str().unwrap().parse::<usize>().unwrap(), body.len());
            }
            assert!(body.windows(LOGO.len()).any(|bytes| bytes == LOGO));
            Json(json!({"ok":true,"result":true}))
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let photo = InputFile::file("../../media/teloxide-core-logo.png");
    let request = bot.set_chat_photo(ChatId(-42), photo);
    request.send_ref().await.unwrap();
    request.send().await.unwrap();
    server.abort();
}
