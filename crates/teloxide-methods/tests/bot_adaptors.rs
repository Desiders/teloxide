#![cfg(any(feature = "cache_me", feature = "throttle"))]

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use axum::{routing::post, Json, Router};
use serde_json::json;
use teloxide_methods::prelude::*;
use tokio::{net::TcpListener, task::JoinHandle};

async fn mock_bot(api: Router) -> (Bot, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    (Bot::new("").set_api_url(url.parse().unwrap()), server)
}

#[cfg(feature = "cache_me")]
#[tokio::test]
async fn cache_shares_successful_profiles_until_a_clone_is_cleared() {
    use teloxide_methods::{adaptors::CacheMe, types::BotFullInfo, RequestError};

    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let api = Router::new().route(
        "/bot/getMe",
        post(move || {
            let call = count.fetch_add(1, Ordering::Relaxed);
            async move {
                if call == 0 {
                    return Json(json!({"ok": false, "description": "Unauthorized"}));
                }
                Json(json!({"ok": true, "result": {
                    "id": 42, "is_bot": true, "first_name": "Test",
                    "active_usernames": [format!("TestBot{call}")],
                    "supports_guest_queries": true
                }}))
            }
        }),
    );
    let (bot, server) = mock_bot(api).await;
    let mut cached: CacheMe<Bot> = bot.cache_me();
    let other = cached.clone();
    assert!(matches!(cached.get_me().await, Err(RequestError::Api(_))));
    let profile: BotFullInfo = cached.get_me().send_ref().await.unwrap();
    assert!(profile.supports_guest_queries);
    assert_eq!(profile.username(), "TestBot1");
    assert_eq!(other.get_me().send_ref().await.unwrap(), profile);
    assert_eq!(calls.load(Ordering::Relaxed), 2);

    assert_eq!(cached.clear(), Some(profile.clone()));
    assert_eq!(cached.clear(), None);
    assert_eq!(cached.get_me().await.unwrap().username(), "TestBot2");
    assert_eq!(other.get_me().await.unwrap(), profile);
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    server.abort();
}

#[cfg(feature = "throttle")]
mod throttle {
    use std::time::Duration;

    use teloxide_methods::{
        adaptors::throttle::{Limits, Settings, Throttle, ThrottlingRequest},
        types::{InputRichMessage, MessageId},
    };
    use tokio::time::timeout;

    use super::*;

    fn message(id: i32) -> Json<serde_json::Value> {
        Json(json!({"ok": true, "result": {
            "message_id": id, "date": 123, "chat": {"id": 42, "type": "private"}, "text": "OK"
        }}))
    }

    #[tokio::test]
    async fn rich_and_plain_messages_share_the_queue_for_the_final_chat() {
        let api = Router::new()
            .route("/bot/sendRichMessage", post(|| async { message(1) }))
            .route("/bot/sendMessage", post(|| async { message(2) }));
        let (bot, server) = mock_bot(api).await;
        let limits = Limits { messages_per_min_chat: 1, ..Limits::default() };
        let (bot, worker) =
            Throttle::with_settings(bot, Settings::default().limits(limits).no_retry());
        let rich: ThrottlingRequest<_> = bot
            .send_rich_message(ChatId(7), InputRichMessage::html("<b>First</b>"))
            .chat_id(ChatId(42));
        let plain: ThrottlingRequest<_> = bot.send_message(ChatId(42), "Second");

        // Poll both send futures before starting the worker. The second request
        // must stay in the queue until the first raises the per-chat limit.
        let delivery = async {
            let first = async {
                assert_eq!(rich.send_ref().await.unwrap().id, MessageId(1));
                assert_eq!(bot.limits().await, limits);
            };
            let mut second = std::pin::pin!(plain.send());
            tokio::select! {
                biased;
                () = first => {}
                _ = &mut second => panic!("second message bypassed the per-chat limit"),
            }
            bot.set_limits(Limits { messages_per_sec_chat: 2, ..Limits::default() }).await;
            assert_eq!(second.await.unwrap().id, MessageId(2));
        };
        tokio::select! {
            biased;
            () = delivery => {}
            () = worker => panic!("worker stopped before both deliveries"),
            () = tokio::time::sleep(Duration::from_secs(10)) => panic!("queue stalled"),
        }
        server.abort();
    }

    #[tokio::test]
    async fn spawned_worker_retries_a_rate_limited_send() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let count = attempts.clone();
        let api = Router::new().route(
            "/bot/sendMessage",
            post(move || {
                let attempt = count.fetch_add(1, Ordering::Relaxed);
                async move {
                    if attempt == 0 {
                        Json(json!({"ok": false, "description": "Too Many Requests",
                            "parameters": {"retry_after": 0}}))
                    } else {
                        message(7)
                    }
                }
            }),
        );
        let (bot, server) = mock_bot(api).await;
        let bot = bot.throttle(Limits { messages_per_sec_chat: 2, ..Limits::default() });
        let send = bot.send_message(ChatId(42), "Text").send();
        let result = timeout(Duration::from_secs(10), send).await.unwrap().unwrap();
        assert_eq!(result.id, MessageId(7));
        assert_eq!(attempts.load(Ordering::Relaxed), 2);
        server.abort();
    }

    #[cfg(feature = "cache_me")]
    #[tokio::test]
    async fn composed_adaptors_forward_downloads_and_generated_requests() {
        use axum::routing::get;
        use teloxide_methods::net::Download;

        let api = Router::new()
            .route("/file/bot/data", get(|| async { "content" }))
            .route("/bot/sendRichMessage", post(|| async { message(3) }));
        let (bot, server) = mock_bot(api).await;
        let bot = bot.throttle(Limits::default()).cache_me();
        let mut bytes = Vec::new();
        bot.clone()
            .parse_mode(teloxide_methods::types::ParseMode::Html)
            .download_file("data", &mut bytes)
            .await
            .unwrap();
        assert_eq!(bytes, b"content");
        let request: ThrottlingRequest<_> = bot
            .send_rich_message(ChatId(42), InputRichMessage::html("Text"))
            .disable_notification(true);
        assert_eq!(request.await.unwrap().id, MessageId(3));
        server.abort();
    }
}
