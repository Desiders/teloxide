use std::time::Duration;

use serde_json::{from_value, json, to_value};
use teloxide_methods::{
    payloads::{DeleteMessage, DeleteMessages, GetUpdates, SendMessage},
    prelude::*,
    requests::{HasPayload, Payload},
    types::{self, AllowedUpdate, BotName, GiftId, Message, MessageId, ParseMode, ThreadId},
};

#[test]
fn the_client_and_its_payloads_are_independent_of_core() {
    use std::any::TypeId;

    assert_ne!(TypeId::of::<Bot>(), TypeId::of::<teloxide_core::Bot>());
    assert_ne!(TypeId::of::<SendMessage>(), TypeId::of::<teloxide_core::payloads::SendMessage>());
    assert_ne!(TypeId::of::<types::InputFile>(), TypeId::of::<teloxide_core::types::InputFile>());
    assert_ne!(TypeId::of::<Message>(), TypeId::of::<teloxide_core::types::Message>());
}

#[test]
fn send_message_preserves_the_wire_format() {
    let message = SendMessage::new(ChatId(-42), "hello")
        .parse_mode(ParseMode::Html)
        .message_thread_id(ThreadId(MessageId(17)))
        .link_preview_options(types::LinkPreviewOptions::new().is_disabled(true))
        .disable_notification(false);

    assert_eq!(SendMessage::NAME, "sendMessage");
    assert_eq!(message.payload_ref().disable_notification, Some(false));
    assert_eq!(
        to_value(message).unwrap(),
        json!({
            "chat_id": -42,
            "text": "hello",
            "parse_mode": "HTML",
            "message_thread_id": 17,
            "link_preview_options": {"is_disabled": true},
            "disable_notification": false
        })
    );
}

#[test]
fn json_requests_keep_empty_objects() {
    let payload = SendMessage::new(ChatId(42), "hello")
        .suggested_post_parameters(types::SuggestedPostParameters::default());
    assert_eq!(to_value(payload).unwrap()["suggested_post_parameters"], json!({}));
}

#[test]
fn message_ids_are_numbers_in_single_and_batch_requests() {
    use teloxide_methods::payloads::UnpinChatMessage;

    let chat = ChatId(42);
    let single = DeleteMessage::new(chat, MessageId(3));
    let batch = DeleteMessages::new(chat, [MessageId(3), MessageId(5)]);
    assert_eq!(to_value(single).unwrap(), json!({"chat_id": 42, "message_id": 3}));
    assert_eq!(to_value(batch).unwrap(), json!({"chat_id": 42, "message_ids": [3, 5]}));
    let optional = UnpinChatMessage::new(chat).message_id(MessageId(5));
    assert_eq!(to_value(optional).unwrap(), json!({"chat_id": 42, "message_id": 5}));
}

#[test]
fn live_locations_and_polls_preserve_the_full_range_of_seconds() {
    use teloxide_methods::payloads::{SendLocation, SendPoll};

    let location = SendLocation::new(ChatId(42), 60.0, 30.0);
    let indefinite = location.clone().live_period(types::LivePeriod::Indefinite);
    assert_eq!(to_value(indefinite).unwrap()["live_period"], i32::MAX);
    let timed = location.live_period(types::LivePeriod::from_u32(3600));
    assert_eq!(to_value(timed).unwrap()["live_period"], 3600);

    let poll = SendPoll::new(ChatId(42), "Lunch?", []);
    assert_eq!(to_value(poll.clone().open_period(45_u16)).unwrap()["open_period"], 45);
    assert_eq!(to_value(poll.clone().open_period(60)).unwrap()["open_period"], 60);
    assert_eq!(to_value(poll.open_period(2_628_000_u32)).unwrap()["open_period"], 2_628_000);
}

#[test]
#[should_panic(expected = "open_period must fit in u32")]
fn poll_period_cannot_wrap_to_a_shorter_duration() {
    let _poll = teloxide_methods::payloads::SendPoll::new(ChatId(42), "Lunch?", [])
        .open_period(u64::from(u32::MAX) + 1);
}

#[test]
fn inline_keyboards_can_be_passed_wrapped_in_reply_markup() {
    let keyboard = types::InlineKeyboardMarkup::default();
    let wrapped = types::ReplyMarkup::InlineKeyboard(keyboard.clone());
    let game = teloxide_methods::payloads::SendGame::new(ChatId(42), "game");
    let direct = game.clone().reply_markup(keyboard);
    let legacy = game.reply_markup(wrapped);
    assert_eq!(to_value(direct).unwrap(), to_value(legacy).unwrap());
}

#[test]
fn inline_edits_keep_the_same_method_but_return_true() {
    use teloxide_methods::payloads::{EditMessageText, EditMessageTextInline};

    let chat = EditMessageText::new(ChatId(-42), MessageId(3), "edit");
    let inline = EditMessageTextInline::new("inline-id", "edit");
    assert_eq!(EditMessageText::NAME, "editMessageText");
    assert_eq!(EditMessageTextInline::NAME, EditMessageText::NAME);
    assert_eq!(to_value(chat).unwrap(), json!({"chat_id": -42, "message_id": 3, "text": "edit"}));
    assert_eq!(
        to_value(inline).unwrap(),
        json!({"inline_message_id": "inline-id", "text": "edit"})
    );

    fn check_output<P: Payload<Output = T>, T>() {}
    check_output::<EditMessageText, Message>();
    check_output::<EditMessageTextInline, types::True>();
}

#[test]
fn gifts_have_exactly_one_target() {
    use teloxide_methods::payloads::{SendGift, SendGiftChat};

    let user = SendGift::new(UserId(7), GiftId("g".into()));
    let chat = SendGiftChat::new(ChatId(-42), GiftId("g".into()));
    assert_eq!(SendGiftChat::NAME, "sendGift");
    assert_eq!(to_value(user).unwrap(), json!({"user_id": 7, "gift_id": "g"}));
    assert_eq!(to_value(chat).unwrap(), json!({"chat_id": -42, "gift_id": "g"}));
}

#[test]
fn sticker_types_are_single_string_arguments() {
    use teloxide_methods::payloads::CreateNewStickerSet;

    let payload = CreateNewStickerSet::new(UserId(7), "set", "Title", [])
        .sticker_type(types::StickerType::CustomEmoji);
    assert_eq!(to_value(payload).unwrap()["sticker_type"], "custom_emoji");
}

#[test]
fn ephemeral_replies_can_omit_the_chat() {
    use teloxide_methods::payloads::SendMessageEphemeral;

    let params = json!({"callback_query_id": "query"});
    let reply = SendMessageEphemeral::new(from_value(params.clone()).unwrap(), "hello");
    assert_eq!(SendMessageEphemeral::NAME, "sendMessage");
    assert_eq!(
        to_value(reply).unwrap(),
        json!({"ephemeral_message_parameters": params, "text": "hello"})
    );
}

#[test]
fn widget_requests_support_the_new_fields() {
    use teloxide_methods::payloads::SendWidget;

    let widget = SendWidget::new(ChatId(42), "<p>Hello</p>").width(320).allow_queries(true);
    assert_eq!(SendWidget::NAME, "sendWidget");
    assert_eq!(
        to_value(widget).unwrap(),
        json!({"chat_id": 42, "html": "<p>Hello</p>", "width": 320, "allow_queries": true})
    );
}

#[test]
fn long_polling_sets_the_request_timeout_hint() {
    let updates = GetUpdates::new();
    assert_eq!(updates.timeout_hint(), None);
    let updates = updates.timeout(30).allowed_updates([AllowedUpdate::CallbackQuery]);
    assert_eq!(updates.timeout_hint(), Some(Duration::from_secs(30)));
    assert_eq!(
        to_value(updates).unwrap(),
        json!({"timeout": 30, "allowed_updates": ["callback_query"]})
    );
}

#[tokio::test]
async fn get_my_name_uses_the_configured_api_url() {
    use axum::{routing::post, Json, Router};
    use tokio::net::TcpListener;

    let api = Router::new().route(
        "/bot/getMyName",
        post(|Json(body): Json<serde_json::Value>| async move {
            assert_eq!(body, json!({"language_code": "en"}));
            Json(json!({"ok": true, "result": {"name": "Echo"}}))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let bot = Bot::new("").set_api_url(url.parse().unwrap());
    let result: BotName = bot.get_my_name().language_code("en").await.unwrap();
    server.abort();
    assert_eq!(result.name, "Echo");
}

#[test]
fn optional_dates_use_unix_seconds() {
    use chrono::DateTime;
    use teloxide_methods::payloads::BanChatMember;

    let payload = BanChatMember::new(ChatId(-42), UserId(7));
    assert_eq!(to_value(&payload).unwrap(), json!({"chat_id": -42, "user_id": 7}));
    let payload =
        payload.until_date(DateTime::from_timestamp(1_900_000_000, 0).unwrap().fixed_offset());
    assert_eq!(to_value(payload).unwrap()["until_date"], 1_900_000_000);
}

#[test]
fn direct_message_topics_keep_all_52_bits() {
    let topic = from_value::<types::DirectMessagesTopic>(json!({"topic_id": 1_i64 << 51})).unwrap();
    let msg = SendMessage::new(ChatId(42), "Hi");
    let wide = msg.clone().direct_messages_topic_id(topic.topic_id);
    assert_eq!(to_value(wide).unwrap()["direct_messages_topic_id"], 1_i64 << 51);
    let small = msg.direct_messages_topic_id(types::TopicId(23));
    assert_eq!(to_value(small).unwrap()["direct_messages_topic_id"], 23);
}

mod compatibility {
    use teloxide_methods::{
        payloads::{GetChatMembersCount, KickChatMember, SendMediaGroup, SendMessage},
        prelude::*,
        requests::{HasPayload, JsonRequest, MultipartRequest, Payload},
        types::{BotName, ChatAction, InputMedia, Me, Message, MessageId},
    };

    // The prelude provides the trait and all setters, even on requests
    // whose concrete transport is unknown.
    fn greet<R: Requester>(bot: &R, chat: ChatId) -> R::SendMessage {
        bot.send_message::<ChatId, &str>(chat, "Hello").disable_notification(true)
    }

    #[test]
    fn generic_requests_support_send_and_await() {
        // Type-check both send paths without contacting Telegram.
        async fn example<R: Requester>(bot: &R, chat: ChatId) -> Result<BotName, R::Err> {
            let _: Me = bot.get_me().await?;
            let _: Message = greet(bot, chat).send().await?;
            bot.get_my_name().language_code("en").await
        }

        let _ = example::<Bot>;
    }

    fn media<R: Requester>(bot: &R, chat: ChatId, album: Vec<InputMedia>) -> R::SendMediaGroup {
        bot.send_media_group(chat, album).protect_content(true)
    }

    fn aliases<R: Requester>(bot: &R, chat: ChatId) -> (R::KickChatMember, R::GetChatMembersCount) {
        (bot.kick_chat_member(chat, UserId(7)), bot.get_chat_members_count(chat))
    }

    #[test]
    fn prelude_supports_generic_requesters() {
        let bot = Bot::new("TOKEN");
        let chat = ChatId(-42);
        let message: JsonRequest<SendMessage> = greet(&bot, chat);
        assert_eq!(message.payload_ref().disable_notification, Some(true));
        let _: MultipartRequest<SendMediaGroup> = media(&bot, chat, vec![]);
        let _: (JsonRequest<KickChatMember>, JsonRequest<GetChatMembersCount>) =
            aliases(&bot, chat);
        assert_eq!(KickChatMember::NAME, teloxide_methods::payloads::BanChatMember::NAME);
        assert_eq!(GetChatMembersCount::NAME, teloxide_methods::payloads::GetChatMemberCount::NAME);
    }

    #[test]
    fn one_bot_builds_both_json_and_multipart_requests() {
        use teloxide_methods::{
            payloads::{DeleteMessage, GetMyName, SendRichMessage, SetChatPhoto},
            types::{InputFile, InputRichMessage, ParseMode},
        };

        let bot = Bot::new("token");
        let chat = ChatId(42);
        let id = MessageId(7);
        let delete: JsonRequest<DeleteMessage> = bot.delete_message(chat, id);
        let _: MultipartRequest<SetChatPhoto> =
            bot.set_chat_photo(chat, InputFile::memory("photo"));
        let name: JsonRequest<GetMyName> = bot.get_my_name().language_code("en");
        let rich: MultipartRequest<SendRichMessage> = bot
            .send_rich_message(chat, InputRichMessage::html("<b>Hello</b>"))
            .disable_notification(true);
        assert_eq!(delete.payload_ref().message_id, id);
        assert_eq!(name.payload_ref().language_code.as_deref(), Some("en"));
        assert_eq!(rich.payload_ref().disable_notification, Some(true));

        let adapted = bot.parse_mode(ParseMode::Html);
        let request = adapted.send_message(chat, "formatted").disable_notification(false);
        assert_eq!(request.payload_ref().disable_notification, Some(false));
    }

    #[test]
    fn chat_action_preserves_explicit_type_arguments() {
        let bot = Bot::new("TOKEN");
        let chat = ChatId(-42);
        let req = bot.send_chat_action::<ChatId>(chat, ChatAction::Typing);
        assert_eq!(req.payload_ref().action, ChatAction::Typing);
    }

    #[test]
    fn game_score_accepts_legacy_and_full_width_chat_ids() {
        let bot = Bot::new("TOKEN");
        let legacy = bot.set_game_score(UserId(1), 10, 123_u32, MessageId(3));
        assert_eq!(legacy.payload_ref().chat_id, ChatId(123));
        let literal = bot.set_game_score(UserId(1), 10, 123, MessageId(3));
        assert_eq!(literal.payload_ref().chat_id, ChatId(123));
        let chat = ChatId(-1_000_123_456_789);
        let wide = bot.set_game_score(UserId(1), 10, chat, MessageId(3));
        assert_eq!(wide.payload_ref().chat_id, chat);
    }
}

#[test]
fn legacy_setters_write_current_api_fields() {
    use teloxide_methods::{
        payloads::{EditMessageTextInline, GetBusinessAccountGifts, SendPoll},
        types::{BusinessConnectionId, InputPollOption},
    };
    let poll = SendPoll::new(ChatId(5), "Question", ["A", "B"].map(InputPollOption::from))
        .correct_option_id(1);
    let value = to_value(poll).unwrap();
    assert_eq!(value["correct_option_ids"], json!([1]));
    assert!(value.get("correct_option_id").is_none());

    let gifts =
        GetBusinessAccountGifts::new(BusinessConnectionId("id".into())).exclude_limited(true);
    let value = to_value(gifts).unwrap();
    assert_eq!(value["exclude_limited_upgradable"], true);
    assert_eq!(value["exclude_limited_non_upgradable"], true);
    assert!(value.get("exclude_limited").is_none());

    let edit = EditMessageTextInline::new("id", "text")
        .link_preview_options(
            from_value::<types::LinkPreviewOptions>(json!({"show_above_text": true})).unwrap(),
        )
        .disable_web_page_preview(true);
    let value = to_value(edit).unwrap();
    assert_eq!(value["link_preview_options"], json!({"is_disabled":true,"show_above_text":true}));
    assert!(value.get("disable_web_page_preview").is_none());
}

#[test]
fn explicit_conversions_have_a_concrete_target() {
    use teloxide_methods::payloads::{CreateForumTopic, GetFile};

    let bot = Bot::new("token");
    let file = bot.get_file("abc".into());
    assert_eq!(file.payload_ref(), &GetFile::new("abc".into()));
    let callback = bot.answer_callback_query("query".into());
    assert_eq!(callback.payload_ref().callback_query_id.0, "query");

    fn key<T: Eq + std::hash::Hash>(_: &T) {}
    let topic = bot
        .create_forum_topic(ChatId(-42), "Rust")
        .icon_color(types::Rgb::from_u32(0x6fb9f0))
        .icon_custom_emoji_id("icon".into());
    let payload: &CreateForumTopic = topic.payload_ref();
    key(payload);
    assert_eq!(
        to_value(payload).unwrap(),
        json!({
            "chat_id": -42, "name": "Rust", "icon_color": 0x6fb9f0, "icon_custom_emoji_id": "icon"
        })
    );
}
