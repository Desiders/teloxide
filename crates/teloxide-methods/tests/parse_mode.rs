use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use teloxide_methods::{
    adaptors::DefaultParseMode,
    prelude::*,
    requests::HasPayload,
    types::{
        InlineQueryId, InlineQueryResult, InlineQueryResultArticle, InputFile, InputMedia,
        InputMediaPhoto, InputMessageContent, InputMessageContentText, InputPollOption,
        MessageEntity, ParseMode,
    },
};
use tokio::{
    net::TcpListener,
    sync::mpsc::{self, UnboundedReceiver},
    task::JoinHandle,
};

async fn mock_bot(
    method: &str,
    result: Value,
) -> (DefaultParseMode<Bot>, UnboundedReceiver<String>, JoinHandle<()>) {
    let (tx, bodies) = mpsc::unbounded_channel();
    let api = Router::new().route(
        &format!("/bot/{method}"),
        post(move |body: String| async move {
            tx.send(body).unwrap();
            Json(json!({"ok": true, "result": result}))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let bot = Bot::new("").set_api_url(url.parse().unwrap()).parse_mode(ParseMode::Html);
    (bot, bodies, server)
}

fn message() -> Value {
    json!({"message_id": 7, "chat": {"type": "private", "id": 42}, "date": 123, "text": "OK"})
}

// These multipart fixtures use file IDs and single-line text fields only.
fn part<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let (_, data) = body.split_once(&format!("name=\"{name}\"\r\n\r\n"))?;
    data.split_once("\r\n").map(|(value, _)| value)
}

#[tokio::test]
async fn default_is_applied_at_send_time_without_changing_the_request() {
    let (bot, mut bodies, server) = mock_bot("sendMessage", message()).await;
    let mut next = || serde_json::from_str::<Value>(&bodies.try_recv().unwrap()).unwrap();

    let request = bot.send_message(ChatId(42), "Text");
    request.send_ref().await.unwrap();
    assert_eq!(next()["parse_mode"], "HTML");
    assert_eq!(request.payload_ref().parse_mode, None);

    request.parse_mode(ParseMode::MarkdownV2).send().await.unwrap();
    assert_eq!(next()["parse_mode"], "MarkdownV2");

    bot.send_message(ChatId(42), "Text").entities([MessageEntity::bold(0, 4)]).await.unwrap();
    let sent = next();
    assert!(sent.get("parse_mode").is_none());
    assert_eq!(sent["entities"], json!([{"type": "bold", "offset": 0, "length": 4}]));

    bot.send_message(ChatId(42), "Text").entities([]).await.unwrap();
    assert!(next().get("parse_mode").is_none());
    server.abort();
}

#[tokio::test]
async fn multipart_parse_mode_requires_a_nonempty_caption() {
    let (bot, mut bodies, server) = mock_bot("sendPhoto", message()).await;
    let photo = bot.send_photo(ChatId(42), InputFile::file_id("photo".into()));
    photo.send_ref().await.unwrap();
    assert_eq!(part(&bodies.try_recv().unwrap(), "parse_mode"), None);
    photo.clone().caption("").await.unwrap();
    assert_eq!(part(&bodies.try_recv().unwrap(), "parse_mode"), None);
    photo.caption("<b>Text</b>").await.unwrap();
    assert_eq!(part(&bodies.try_recv().unwrap(), "parse_mode"), Some("HTML"));
    server.abort();
}

#[tokio::test]
async fn album_captions_are_formatted_independently() {
    let (bot, mut bodies, server) = mock_bot("sendMediaGroup", json!([])).await;
    let photo = |id: &str| InputMediaPhoto::new(InputFile::file_id(id.into()));
    let media = [
        InputMedia::Photo(photo("a")),
        InputMedia::Photo(photo("b").caption("Default")),
        InputMedia::Photo(photo("c").caption("Explicit").parse_mode(ParseMode::MarkdownV2)),
        InputMedia::Photo(photo("d").caption("Bold").caption_entities([MessageEntity::bold(0, 4)])),
    ];
    bot.send_media_group(ChatId(42), media).await.unwrap();
    let body = bodies.try_recv().unwrap();
    let media: Value = serde_json::from_str(part(&body, "media").unwrap()).unwrap();
    assert!(media[0].get("parse_mode").is_none());
    assert_eq!(media[1]["parse_mode"], "HTML");
    assert_eq!(media[2]["parse_mode"], "MarkdownV2");
    assert!(media[3].get("parse_mode").is_none());
    assert_eq!(media[3]["caption_entities"][0]["type"], "bold");
    server.abort();
}

#[tokio::test]
async fn poll_text_fields_and_options_respect_their_own_formatting() {
    let (bot, mut bodies, server) = mock_bot("sendPoll", message()).await;
    let options = [
        InputPollOption::new("One"),
        InputPollOption::new("Two").text_entities(vec![MessageEntity::bold(0, 3)]),
        InputPollOption::new("Three").text_parse_mode(ParseMode::MarkdownV2),
    ];
    bot.send_poll(ChatId(42), "Pick", options)
        .question_entities([MessageEntity::bold(0, 4)])
        .explanation("Answer")
        .description("Description")
        .description_parse_mode(ParseMode::MarkdownV2)
        .await
        .unwrap();
    let body = bodies.try_recv().unwrap();
    assert_eq!(part(&body, "question_parse_mode"), None);
    assert_eq!(part(&body, "explanation_parse_mode"), Some("HTML"));
    assert_eq!(part(&body, "description_parse_mode"), Some("MarkdownV2"));
    let options: Value = serde_json::from_str(part(&body, "options").unwrap()).unwrap();
    assert_eq!(options[0]["text_parse_mode"], "HTML");
    assert!(options[1].get("text_parse_mode").is_none());
    assert_eq!(options[1]["text_entities"][0]["type"], "bold");
    assert_eq!(options[2]["text_parse_mode"], "MarkdownV2");
    server.abort();
}

#[tokio::test]
async fn inline_articles_apply_the_default_to_nested_message_text() {
    let (bot, mut bodies, server) = mock_bot("answerInlineQuery", json!(true)).await;
    let content = InputMessageContent::Text(InputMessageContentText::new("Text"));
    let article = InlineQueryResult::Article(InlineQueryResultArticle::new("id", "Title", content));
    bot.answer_inline_query(InlineQueryId("query".into()), [article]).await.unwrap();
    let body = bodies.try_recv().unwrap();
    let results: Value = serde_json::from_str(part(&body, "results").unwrap()).unwrap();
    assert_eq!(results[0]["input_message_content"]["parse_mode"], "HTML");
    server.abort();
}

#[test]
fn borrowed_and_shared_requesters_keep_the_generated_payloads() {
    fn check(requester: impl Requester) {
        let request = requester.send_message(ChatId(42), "Message").disable_notification(true);
        assert_eq!(request.payload_ref().disable_notification, Some(true));
    }

    let mut bot = DefaultParseMode::new(Bot::new("token"), ParseMode::Html);
    assert_eq!(DefaultParseMode::parse_mode(&bot), ParseMode::Html);
    check(&bot);
    check(&mut bot);
    check(std::rc::Rc::new(bot.clone()));
    check(std::sync::Arc::new(bot.clone()));
    check(Box::new(bot));
}

#[cfg(all(feature = "trace_adaptor", feature = "erased"))]
#[tokio::test]
async fn traced_and_erased_requests_keep_setters_and_default_formatting() {
    use teloxide_methods::adaptors::trace::Settings;

    let (bot, mut bodies, server) = mock_bot("sendMessage", message()).await;
    let erased = bot.trace(Settings::TRACE_EVERYTHING_VERBOSE).erase();
    let request = erased.clone().send_message(ChatId(42), "Text").disable_notification(true);
    request.send_ref().await.unwrap();
    let body: Value = serde_json::from_str(&bodies.try_recv().unwrap()).unwrap();
    assert_eq!(body["parse_mode"], "HTML");
    assert_eq!(body["disable_notification"], true);
    server.abort();
}
