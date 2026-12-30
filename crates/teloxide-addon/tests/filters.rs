//! Exercise the same filters and dependency injection used by a bot.
use std::ops::ControlFlow;

use serde_json::{from_value, json};
use teloxide_addon::{
    dispatching::UpdateHandler,
    prelude::*,
    types::{
        BotSubscriptionUpdated, LivePhoto, ManagedBotUpdated, MessageGenerationStopped,
        MessageReactionCountUpdated, MessageReactionUpdated, PollOptionAdded, SharedWidgetQuery,
        UpdateKind, WidgetQuery,
    },
    RequestError,
};

fn handlers() -> UpdateHandler<RequestError> {
    dptree::entry()
        .branch(Update::filter_guest_message().endpoint(|msg: Message| async move {
            assert_eq!(msg.guest_query_id.as_deref(), Some("guest"));
            respond(())
        }))
        .branch(Update::filter_widget_query().endpoint(|query: WidgetQuery| async move {
            assert_eq!(query.chat_instance, "instance");
            respond(())
        }))
        .branch(Update::filter_shared_widget_query().endpoint(
            |query: SharedWidgetQuery| async move {
                assert_eq!(query.widget_id, "shared");
                respond(())
            },
        ))
        .branch(Update::filter_managed_bot().endpoint(|event: ManagedBotUpdated| async move {
            assert!(event.bot.is_bot);
            respond(())
        }))
        .branch(Update::filter_subscription().endpoint(
            |event: BotSubscriptionUpdated| async move {
                assert_eq!(event.invoice_payload, "invoice");
                respond(())
            },
        ))
        .branch(Update::filter_stopped_message_generation().endpoint(
            |event: MessageGenerationStopped| async move {
                assert_eq!(event.draft_id, 17);
                respond(())
            },
        ))
}

#[tokio::test]
async fn new_updates_inject_their_payloads_and_pass_unrecognized_events_on() {
    let chat = json!({"type": "private", "id": 42});
    let user = json!({"id": 42, "first_name": "Ann", "is_bot": false});
    let query = json!({"id": "q", "from": user, "type": {"type": "data"}, "data": "test"});
    let mut widget = query.clone();
    widget["chat_instance"] = json!("instance");
    let mut shared_widget = query;
    shared_widget["widget_id"] = json!("shared");

    let handler = handlers();
    for (name, data) in [
        (
            "guest_message",
            json!({
                "message_id": 1, "date": 123, "chat": chat, "text": "Hi", "guest_query_id": "guest"
            }),
        ),
        ("widget_query", widget),
        ("shared_widget_query", shared_widget),
        (
            "managed_bot",
            json!({
                "user": user, "bot": {"id": 1, "first_name": "Bot", "is_bot": true}
            }),
        ),
        ("subscription", json!({"user": user, "invoice_payload": "invoice", "state": "active"})),
        ("stopped_message_generation", json!({"chat": chat, "draft_id": 17})),
    ] {
        let update: Update = from_value(json!({"update_id": 1, (name): data})).unwrap();
        let result = handler.dispatch(dptree::deps![update]).await;
        assert!(matches!(result, ControlFlow::Break(Ok(()))), "{name}");
    }

    let data = json!({"future_event": {"key": 123}});
    let unknown =
        from_value::<Update>(json!({"update_id": 1, "future_event": {"key": 123}})).unwrap();
    let ControlFlow::Continue(deps) = handler.dispatch(dptree::deps![unknown]).await else {
        panic!("unknown update matched a known filter");
    };
    assert_eq!(deps.get::<Update>().kind, UpdateKind::Error(data));
}

#[tokio::test]
async fn message_filters_extract_media_and_service_events() {
    let handler = Update::filter_message()
        .branch(Message::filter_live_photo().endpoint(|photo: LivePhoto| async move {
            assert_eq!(photo.duration, 2);
            "live_photo"
        }))
        .branch(Message::filter_poll_option_added().endpoint(
            |option: PollOptionAdded| async move {
                assert_eq!(option.option_text, "Yes");
                "poll_option_added"
            },
        ));
    for (name, payload) in [
        (
            "live_photo",
            json!({
                "file_id": "clip", "file_unique_id": "id", "width": 3, "height": 4, "duration": 2
            }),
        ),
        ("poll_option_added", json!({"option_persistent_id": "id", "option_text": "Yes"})),
    ] {
        let update: Update = from_value(json!({"update_id": 1, "message": {
            "message_id": 7, "date": 123, "chat": {"id": 42, "type": "private"}, (name): payload
        }}))
        .unwrap();
        let result = handler.dispatch(dptree::deps![update]).await;
        assert!(matches!(result, ControlFlow::Break(matched) if matched == name));
    }
}

#[tokio::test]
async fn legacy_reaction_filter_names_still_match() {
    let handler = dptree::entry()
        .branch(
            Update::filter_message_reaction_updated()
                .endpoint(|_: MessageReactionUpdated| async { "message_reaction" }),
        )
        .branch(
            Update::filter_message_reaction_count_updated()
                .endpoint(|_: MessageReactionCountUpdated| async { "message_reaction_count" }),
        );
    for (name, mut data) in [
        (
            "message_reaction",
            json!({
                "user": {"id": 2, "first_name": "Ann", "is_bot": false},
                "old_reaction": [], "new_reaction": []
            }),
        ),
        ("message_reaction_count", json!({"reactions": []})),
    ] {
        data["chat"] = json!({"id": 42, "type": "private"});
        data["message_id"] = json!(7);
        data["date"] = json!(123);
        let update: Update = from_value(json!({"update_id": 1, (name): data})).unwrap();
        let result = handler.dispatch(dptree::deps![update]).await;
        assert!(matches!(result, ControlFlow::Break(matched) if matched == name));
    }
}

#[cfg(feature = "webhooks-axum")]
#[tokio::test]
async fn dispatcher_requests_only_the_selected_update_kinds() {
    use std::{
        collections::HashSet,
        convert::Infallible,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
    };

    use axum::{routing::post, Json, Router};
    use teloxide_addon::{
        error_handlers::IgnoringErrorHandler, stop::mk_stop_token, types::AllowedUpdate,
        update_listeners::StatefulListener,
    };

    // Dispatch starts with getMe even for a custom listener.
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let api = Router::new().route(
        "/bot/getMe",
        post(move || {
            count.fetch_add(1, Ordering::Relaxed);
            async {
                Json(json!({"ok": true, "result": {
                    "id": 1, "is_bot": true, "first_name": "Test", "username": "TestBot"
                }}))
            }
        }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, api).await.unwrap() });
    let bot = Bot::new("").set_api_url(url.parse().unwrap());

    #[cfg(feature = "throttle")]
    let bot = bot.throttle(teloxide_addon::adaptors::throttle::Limits::default());
    #[cfg(feature = "cache-me")]
    let bot = {
        let cached = bot.cache_me();
        cached.get_me().await.unwrap();
        cached
    };

    type Hints = HashSet<AllowedUpdate>;
    let mut hints = Hints::new();
    let listener = StatefulListener::new_with_hints(
        (),
        |_: &mut ()| futures::stream::empty::<Result<Update, Infallible>>(),
        |_: &mut ()| mk_stop_token().0,
        Some(|_: &mut (), hint: &mut dyn Iterator<Item = AllowedUpdate>| hints.extend(hint)),
    );
    let mut dispatcher = Dispatcher::builder(bot, handlers()).build();
    dispatcher.try_dispatch_with_listener(listener, IgnoringErrorHandler::new()).await.unwrap();
    server.abort();
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    assert_eq!(
        hints,
        Hints::from([
            AllowedUpdate::GuestMessage,
            AllowedUpdate::WidgetQuery,
            AllowedUpdate::SharedWidgetQuery,
            AllowedUpdate::ManagedBot,
            AllowedUpdate::Subscription,
            AllowedUpdate::StoppedMessageGeneration,
        ])
    );
}
