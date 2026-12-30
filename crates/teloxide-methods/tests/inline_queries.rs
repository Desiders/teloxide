//! Inline results can use rich messages with previously uploaded media.
use axum::{
    routing::{post, MethodRouter},
    Json, Router,
};
use serde_json::{json, Value};
use teloxide_methods::{
    payloads::{AnswerGuestQuery, AnswerInlineQuery, AnswerWebAppQuery, SavePreparedInlineMessage},
    prelude::*,
    requests::JsonRequest,
    types::{
        InlineQueryId, InlineQueryResult, InlineQueryResultArticle, InlineQueryResultsButton,
        InputFile, InputMediaPhoto, InputMessageContent, InputRichMedia, InputRichMessage,
        InputRichMessageContent, InputRichMessageMedia,
    },
};
use tokio::{net::TcpListener, task::JoinHandle};

fn expect_json(expected: Value, result: Value) -> MethodRouter {
    post(move |Json(body): Json<Value>| async move {
        assert_eq!(body, expected);
        Json(json!({"ok": true, "result": result}))
    })
}

async fn mock_bot(api: Router) -> (Bot, JoinHandle<()>) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, api).await.unwrap() });
    let bot = Bot::new("").set_api_url(url.parse().unwrap());
    (bot, server)
}

#[tokio::test]
async fn empty_inline_results_keep_the_button_as_a_json_object() {
    let api = Router::new().route(
        "/bot/answerInlineQuery",
        expect_json(
            json!({
                "inline_query_id": "query", "results": [],
                "button": {"text": "Go", "start_parameter": "open"}
            }),
            json!(true),
        ),
    );
    let (bot, server) = mock_bot(api).await;
    bot.answer_inline_query(InlineQueryId("query".into()), [])
        .button(InlineQueryResultsButton::start_parameter("Go", "open"))
        .await
        .unwrap();
    server.abort();
}

#[tokio::test]
async fn rich_inline_results_use_json_and_keep_file_ids() {
    const HTML: &str = r#"<img src="tg://photo?id=sky">"#;
    let expected = json!({
        "type": "article", "id": "article", "title": "Clouds",
        "input_message_content": {"rich_message": {
            "html": HTML,
            "media": [{"id": "sky", "media": {"type": "photo", "media": "existing"}}]
        }}
    });
    let api = Router::new()
        .route(
            "/bot/answerInlineQuery",
            expect_json(json!({"inline_query_id": "query", "results": [expected]}), json!(true)),
        )
        .route(
            "/bot/answerGuestQuery",
            expect_json(
                json!({"guest_query_id": "guest", "result": expected}),
                json!({"inline_message_id": "guest-id"}),
            ),
        )
        .route(
            "/bot/answerWebAppQuery",
            expect_json(
                json!({"web_app_query_id": "app", "result": expected}),
                json!({"inline_message_id": "app-id"}),
            ),
        )
        .route(
            "/bot/savePreparedInlineMessage",
            expect_json(
                json!({"user_id": 42, "result": expected, "allow_user_chats": true}),
                json!({"id": "prepared", "expiration_date": 2_000_000_000}),
            ),
        );
    let (bot, server) = mock_bot(api).await;

    let photo = InputMediaPhoto::new(InputFile::file_id("existing".into()));
    let rich = InputRichMessage::html(HTML)
        .media([InputRichMessageMedia::new("sky", InputRichMedia::Photo(photo))]);
    let content = InputMessageContent::Rich(InputRichMessageContent::new(rich));
    let article =
        InlineQueryResult::Article(InlineQueryResultArticle::new("article", "Clouds", content));

    let inline: JsonRequest<AnswerInlineQuery> =
        bot.answer_inline_query(InlineQueryId("query".into()), [article.clone()]);
    inline.send_ref().await.unwrap();

    let guest: JsonRequest<AnswerGuestQuery> = bot.answer_guest_query("guest", article.clone());
    assert_eq!(guest.await.unwrap().inline_message_id, "guest-id");
    let app: JsonRequest<AnswerWebAppQuery> = bot.answer_web_app_query("app", article.clone());
    assert_eq!(app.await.unwrap().inline_message_id.as_deref(), Some("app-id"));
    let prepared: JsonRequest<SavePreparedInlineMessage> =
        bot.save_prepared_inline_message(UserId(42), article).allow_user_chats(true);
    assert_eq!(prepared.await.unwrap().id, "prepared");
    server.abort();
}
