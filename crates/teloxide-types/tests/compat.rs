mod common;

use serde_json::{from_value, json, to_value};

// Compile the same call against both APIs and compare the resulting JSON.
macro_rules! assert_core_json {
    ($value:expr) => {{
        let core = {
            use teloxide_core::types::*;
            to_value($value).unwrap()
        };
        let generated = {
            use teloxide_types::*;
            to_value($value).unwrap()
        };
        assert_eq!(generated, core);
    }};
}

#[test]
fn generated_subtypes_convert_to_their_public_enums() {
    use teloxide_types::*;

    let scope: BotCommandScope = BotCommandScopeChat::new(ChatId(42)).into();
    assert_eq!(to_value(scope).unwrap(), json!({"type": "chat", "chat_id": 42}));

    let app = WebAppInfo { url: "https://example.org/bot".parse().unwrap() };
    let menu: MenuButton = MenuButtonWebApp::new("Open", app).into();
    assert_eq!(
        to_value(menu).unwrap(),
        json!({"type":"web_app", "text":"Open", "web_app":{"url":"https://example.org/bot"}})
    );

    let reaction: ReactionType = ReactionTypeEmoji::new("👍").into();
    assert_eq!(reaction.emoji().unwrap(), "👍");
    let remove = KeyboardRemove::new().selective();
    assert_eq!(ReplyMarkup::from(remove), ReplyMarkup::KeyboardRemove(remove));
    assert_eq!(ReplyMarkup::from(ForceReply::new()), ReplyMarkup::force_reply());
}

#[test]
fn keyboard_polls_and_response_parameters_keep_their_variants() {
    use teloxide_types::KeyboardButtonPollType;

    assert_core_json!(
        KeyboardButton::new("Quiz").request(ButtonRequest::Poll(KeyboardButtonPollType::Quiz))
    );
    assert_core_json!(KeyboardButtonPollType::Any);
    assert_core_json!(KeyboardButtonPollType::Regular);
    assert_eq!(
        from_value::<KeyboardButtonPollType>(json!({})).unwrap(),
        KeyboardButtonPollType::Any
    );
    assert_core_json!(ResponseParameters::RetryAfter(Seconds::from_seconds(17)));
    assert_core_json!(ResponseParameters::MigrateToChatId(ChatId(-42)));
}

#[test]
fn webhook_urls_and_addresses_preserve_their_rust_types() {
    use teloxide_types::WebhookInfo;

    let mut data = json!({"url":"", "has_custom_certificate":false, "pending_update_count":0});
    let empty: WebhookInfo = from_value(data.clone()).unwrap();
    assert!(empty.url.is_none());
    assert_eq!(to_value(empty).unwrap(), data);

    data["url"] = json!("https://example.org/hook");
    data["ip_address"] = json!("127.0.0.1");
    data["max_connections"] = json!(512);
    let configured: WebhookInfo = from_value(data.clone()).unwrap();
    assert_eq!(configured.url.as_ref().unwrap().path(), "/hook");
    assert!(configured.ip_address.unwrap().is_loopback());
    assert_eq!(configured.max_connections, Some(512_u32));
    assert_eq!(to_value(configured).unwrap(), data);
}

#[test]
fn sticker_sets_and_file_metadata_support_deref_and_typed_access() {
    use teloxide_types::*;

    let data = json!({"name":"set","title":"Set","sticker_type":"mask","stickers":[]});
    let set: StickerSet = from_value(data.clone()).unwrap();
    assert!(set.is_mask() && !set.kind.is_regular());
    assert_eq!(to_value(set).unwrap(), data);

    let data = json!({"file_id":"f", "file_unique_id":"u", "file_size":42, "file_date":123});
    let file: PassportFile = from_value(data.clone()).unwrap();
    assert_eq!(file.id, FileId("f".into()));
    assert_eq!(file.date.timestamp(), 123);
    assert_eq!(to_value(file).unwrap(), data);

    let mut data = json!({"file_id":"v","file_unique_id":"u","width":10,"height":10,"duration":2});
    let video: Video = from_value(data.clone()).unwrap();
    assert_eq!(video.duration.seconds(), 2);
    assert!(video.mime_type.is_none());
    assert_eq!(to_value(video).unwrap(), data);
    data["mime_type"] = json!("video/mp4");
    let video: Video = from_value(data.clone()).unwrap();
    assert_eq!(video.mime_type.as_ref().unwrap().subtype(), "mp4");
    assert_eq!(to_value(video).unwrap(), data);
}

#[test]
fn administrator_rights_distinguish_omission_from_explicit_denial() {
    use teloxide_types::ChatAdministratorRights;

    let rights: ChatAdministratorRights = from_value(json!({
        "is_anonymous": false, "can_manage_chat": true, "can_delete_messages": true,
        "can_manage_video_chats": false, "can_restrict_members": true,
        "can_promote_members": false, "can_change_info": true, "can_invite_users": true,
        "can_post_stories": false
    }))
    .unwrap();
    assert_eq!(rights.can_post_stories, Some(false));
    assert_eq!(rights.can_edit_stories, None);
    assert!(!rights.can_manage_direct_messages);
    assert!(!rights.can_send_welcome_messages);
    let value = to_value(rights).unwrap();
    assert_eq!(value["can_post_stories"], false);
    assert!(value.get("can_edit_stories").is_none());
}

#[test]
fn old_gifts_do_not_require_a_new_gift_id() {
    use teloxide_types::{UniqueGift, UniqueGiftInfo, UniqueGiftOrigin};

    let sticker = json!({
        "file_id":"f", "file_unique_id":"u", "type":"regular",
        "width":512, "height":512, "is_animated":false, "is_video":false
    });
    let data = json!({
        "origin":"upgrade",
        "gift":{
            "base_name":"base", "name":"name", "number":42,
            "model":{"name":"model", "sticker":sticker, "rarity_per_mille":100},
            "symbol":{"name":"symbol", "sticker":sticker, "rarity_per_mille":80},
            "backdrop":{
                "name":"backdrop", "rarity_per_mille":90,
                "colors":{"center_color":0,"edge_color":0,"symbol_color":0,"text_color":0}
            }
        }
    });
    let info: UniqueGiftInfo = from_value(data.clone()).unwrap();
    assert_eq!(info.origin, UniqueGiftOrigin::Upgrade);
    assert_eq!(to_value(&info).unwrap(), data);
    let mut previous = data;
    previous["last_resale_star_count"] = json!(42);
    let purchase: UniqueGiftInfo = from_value(previous).unwrap();
    assert_eq!(purchase.last_resale_star_count, Some(42));
    assert_eq!(purchase.last_resale_currency.as_deref(), Some("XTR"));
    assert_eq!(purchase.last_resale_amount, Some(42));
    assert_eq!(purchase.last_resale_currency("TON").last_resale_star_count, None);
    let gift: UniqueGift = info.gift;
    assert_eq!(gift.number, 42_u64);
    assert_eq!(to_value(UniqueGiftOrigin::GiftedUpgrade).unwrap(), "gifted_upgrade");
    assert_eq!(to_value(UniqueGiftOrigin::Offer).unwrap(), "offer");
}

#[test]
fn builders_accept_explicit_type_arguments() {
    assert_core_json!(BotCommand::new::<&str, String>("start", "Start".into())
        .description::<&str>("Open the menu"));
    assert_core_json!(ShippingOption::new::<&str, &str, Vec<_>>("pickup", "Pickup", vec![])
        .prices::<[_; 1]>([LabeledPrice::new("Packing", 50)]));
    assert_core_json!({
        let next = InlineKeyboardButton::callback::<String, &str>("Next".into(), "next");
        InlineKeyboardMarkup::new::<[_; 1]>([[InlineKeyboardButton::pay::<&str>("Pay")]])
            .append_row::<[_; 1]>([next])
    });
    assert_core_json!({
        let button =
            KeyboardButton::new::<&str>("Share").request::<ButtonRequest>(ButtonRequest::Contact);
        ReplyMarkup::keyboard::<[_; 1]>([[button]])
    });
}

#[test]
fn keyboard_builders_accept_rows_and_iterators() {
    assert_core_json!(KeyboardMarkup::new([[KeyboardButton::new("one")]])
        .append_row(["two", "three"].map(KeyboardButton::new))
        .append_to_row(0, KeyboardButton::new("four"))
        .persistent()
        .resize_keyboard()
        .one_time_keyboard()
        .input_field_placeholder("Choose")
        .selective());
    assert_core_json!(InlineKeyboardMarkup::default()
        .inline_keyboard([[InlineKeyboardButton::callback("next", "page-2")]])
        .append_row([InlineKeyboardButton::callback("back", "page-1")])
        .append_to_row(5, InlineKeyboardButton::callback("end", "stop")));
    assert_core_json!(ReplyMarkup::inline_kb([[InlineKeyboardButton::callback("ok", "yes")]]));
    assert_core_json!(ReplyMarkup::keyboard([[KeyboardButton::new("ok")]]));
    assert_core_json!(ReplyMarkup::kb_remove());
    assert_core_json!(ReplyMarkup::force_reply());
    assert_core_json!(ForceReply::new().selective());
    assert_core_json!(KeyboardRemove::new().selective());
}

#[test]
fn regular_and_ephemeral_replies() {
    assert_core_json!(ReplyParameters::new(MessageId(17))
        .chat_id(ChatId(42).into())
        .allow_sending_without_reply()
        .quote("reply".into()));
    let reply = teloxide_types::ReplyParameters::default().ephemeral_message_id(48);
    assert_eq!(to_value(reply).unwrap(), json!({"ephemeral_message_id":48}));
}

#[test]
fn media_and_poll_option_builders() {
    assert_core_json!(InputMedia::Video(
        InputMediaVideo::new(InputFile::file_id("cached".into()))
            .width(480_u16)
            .start_timestamp(Seconds::from_seconds(5))
            .caption::<String>("hello".into())
            .caption_entities::<[_; 1]>([MessageEntity::bold(0, 5)])
            .supports_streaming(true)
            .spoiler()
    ));
    assert_core_json!(InputPollOption::from("first").text_parse_mode(ParseMode::Html));
    assert_core_json!(InputPollOption::from(String::from("second")));
}

#[test]
fn accessible_and_inaccessible_message_accessors() {
    use teloxide_types::{ChatId, MaybeInaccessibleMessage, MessageId};

    for date in [0, 123] {
        let message: MaybeInaccessibleMessage = from_value(json!({
            "chat": {"type":"private", "id": 42}, "message_id": 17, "date": date
        }))
        .unwrap();
        assert_eq!(message.id(), MessageId(17));
        assert_eq!(message.chat().id, ChatId(42));
        assert_eq!(message.regular_message().is_some(), date != 0);
    }
}

#[test]
fn keyboard_request_flags_keep_the_zero_argument_form() {
    assert_core_json!(KeyboardButtonRequestUsers::new(RequestId(1))
        .user_is_bot(false)
        .max_quantity(3_u8)
        .request_name()
        .request_username()
        .request_photo());
    assert_core_json!(KeyboardButtonRequestChat::new(RequestId(2), false)
        .chat_is_forum(false)
        .bot_is_member(true)
        .request_title()
        .request_username()
        .request_photo());
}

#[test]
fn poll_formatting_is_exclusive_and_old_votes_still_decode() {
    use teloxide_types::*;
    assert_core_json!(InputPollOption::new("one")
        .text_parse_mode(ParseMode::Html)
        .text_entities(vec![MessageEntity::bold(0, 3)]));
    let answer: PollAnswer = from_value(json!({
        "poll_id":"p", "voter_chat":{"id":-5,"type":"group","title":"Anonymous"},
        "user":{"id":1,"is_bot":true,"first_name":"Placeholder"}, "option_ids":[0]
    }))
    .unwrap();
    assert!(answer.option_persistent_ids.is_empty());
    assert_eq!(answer.voter.chat().unwrap().id, ChatId(-5));
    let value = to_value(answer).unwrap();
    assert!(value.get("user").is_none());
    assert_eq!(value["voter_chat"]["id"], -5);
    let poll: Poll = from_value(json!({
        "id":"p","question":"q","options":[{"text":"a","voter_count":1}],
        "is_closed":true,"total_voter_count":1,"is_anonymous":true,
        "type":"regular","allows_multiple_answers":false,"country_codes":["DE","FT"]
    }))
    .unwrap();
    assert!(!poll.members_only);
    assert_eq!(to_value(&poll).unwrap()["country_codes"], json!(["DE", "FT"]));
    assert_eq!(poll.options[0].voter_count, 1_u32);
}

#[test]
fn anonymous_reactions_and_regular_users_are_distinct() {
    use teloxide_types::*;
    let mut value = json!({
        "chat": common::private_chat(9), "message_id":12, "date":45,
        "user":{"id":7,"first_name":"A","is_bot":false}, "old_reaction":[],
        "new_reaction":[{"type":"emoji","emoji":"❤"}]
    });
    let update: MessageReactionUpdated = from_value(value.clone()).unwrap();
    assert_eq!(update.user().unwrap().id, UserId(7));
    assert!(update.chat().is_none());
    assert_eq!(update.new_reaction[0].emoji().unwrap(), "❤");
    assert_eq!(to_value(update).unwrap(), value);
    value["actor_chat"] = json!({"type":"channel","id":-1000000000321_i64,"title":"Channel"});
    let update: MessageReactionUpdated = from_value(value).unwrap();
    assert!(update.user().is_none());
    assert!(update.chat().unwrap().is_channel());
    assert_eq!(to_value(update).unwrap()["actor_chat"]["type"], "channel");
}

#[test]
fn legacy_sticker_and_payment_accessors() {
    use teloxide_types::*;
    let data = json!({
        "file_id":"f", "file_unique_id":"u", "file_size":6_000_000_000_u64,
        "type":"custom_emoji", "custom_emoji_id":"123", "width":512, "height":512,
        "is_animated":false,"is_video":true
    });
    let sticker: Sticker = from_value(data.clone()).unwrap();
    assert!(sticker.is_video() && sticker.is_custom_emoji());
    assert_eq!(sticker.custom_emoji_id().unwrap().0, "123");
    assert_eq!(to_value(sticker).unwrap(), data);
    let value = json!({
        "type":"user", "transaction_type":"invoice_payment",
        "user":{"id":7,"first_name":"A","is_bot":false},
        "invoice_payload":"invoice", "subscription_period": 3600
    });
    let payment: TransactionPartnerUser = from_value(value.clone()).unwrap();
    assert_eq!(
        payment.invoice_payment().unwrap().subscription_period,
        Some(Seconds::from_seconds(3600))
    );
    assert!(payment.gift_purchase().is_none());
    assert_eq!(to_value(payment).unwrap(), value);
}

#[test]
fn passport_errors_preserve_typed_constructors() {
    assert_core_json!(PassportElementError::new(
        "invalid name",
        PassportElementErrorKind::DataField(
            PassportElementErrorDataField::new(
                PassportElementErrorDataFieldType::PersonalDetails,
                "first_name",
                "abc",
            )
            .r#type(PassportElementErrorDataFieldType::PersonalDetails)
        )
    ));
}

#[test]
fn empty_transaction_variants_do_not_require_a_payload() {
    use teloxide_types::{
        RevenueWithdrawalState, RevenueWithdrawalStatePending, TransactionPartner,
    };

    assert_core_json!(RevenueWithdrawalState::Pending);
    assert_core_json!(RevenueWithdrawalState::Failed);
    assert_core_json!(TransactionPartner::TelegramAds);
    assert_core_json!(TransactionPartner::Other);
    assert_eq!(
        RevenueWithdrawalState::from(RevenueWithdrawalStatePending::new()),
        RevenueWithdrawalState::Pending,
    );
    let data = json!({"type":"succeeded","date":7,"url":"https://example.org/transfer"});
    let state: RevenueWithdrawalState = from_value(data.clone()).unwrap();
    assert!(matches!(state, RevenueWithdrawalState::Succeeded(_)));
    assert_eq!(to_value(state).unwrap(), data);
    let partner: TransactionPartner = from_value(json!({"type":"other"})).unwrap();
    assert!(matches!(partner, TransactionPartner::Other));
}

#[test]
fn ids_keep_peer_boundaries_and_special_accounts() {
    use teloxide_core::types as core;
    use teloxide_types::{ChatId, UpdateId, UserId};

    assert_eq!(UserId::MIN.0, core::UserId::MIN.0);
    assert_eq!(UserId::MAX.0, core::UserId::MAX.0);
    for raw in [-1_997_852_516_352, -1_000_000_000_000, -999_999_999_999, -1, 0, (1 << 40) - 1] {
        let chat = ChatId(raw);
        let original = core::ChatId(raw);
        assert_eq!(chat.is_user(), original.is_user());
        assert_eq!(chat.is_group(), original.is_group());
        assert_eq!(chat.is_channel_or_supergroup(), original.is_channel_or_supergroup());
        assert_eq!(chat.as_user().map(|u| u.0), original.as_user().map(|u| u.0));
    }
    for raw in [1_087_968_824, 136_817_688, 777_000, 42] {
        let user = UserId(raw);
        let original = core::UserId(raw);
        assert_eq!(user.url(), original.url());
        assert_eq!(user.is_anonymous(), original.is_anonymous());
        assert_eq!(user.is_channel(), original.is_channel());
        assert_eq!(user.is_telegram(), original.is_telegram());
        assert_eq!(ChatId::from(user), user);
    }
    for raw in [0, 42, i32::MAX as u32 - 1] {
        assert_eq!(UpdateId(raw).as_offset(), core::UpdateId(raw).as_offset());
    }
}

#[test]
fn scalar_parsing_and_color_channels_match_core() {
    use teloxide_types::{Argb, Rgb};

    for mode in ["HTML", "html", "MarkDown", "markdownV2", "", "invalid"] {
        assert_core_json!(mode.parse::<ParseMode>().ok());
    }
    assert_core_json!(Rgb::from_u32(0x99aabbcc));
    assert_core_json!(Argb::from_u32(0x99aabbcc));
    let rgb = rgb::RGB8::new(0xaa, 0xbb, 0xcc);
    let argb = rgb::Argb { a: 0x99, r: 0xaa, g: 0xbb, b: 0xcc };
    assert_eq!(Rgb::from(rgb).to_u32(), 0xaabbcc);
    assert_eq!(Argb::from(argb).to_u32(), 0x99aabbcc);
}

#[test]
fn topic_ids_and_colors_keep_their_teloxide_interface() {
    let json = json!({"message_thread_id":42, "name":"Rust", "icon_color":0x6fb9f0});
    macro_rules! read_topic {
        ($lib:ident) => {{
            use $lib::{ForumTopic, MessageId, Rgb, ThreadId};
            let topic: ForumTopic = from_value(json.clone()).unwrap();
            let ThreadId(MessageId(id)) = topic.thread_id;
            let color: Rgb = topic.icon_color;
            assert_eq!(id, 42);
            assert_eq!(color.to_u32(), 0x6fb9f0);
            assert_eq!(to_value(topic).unwrap(), json);
        }};
    }
    use teloxide_core::types as original;
    read_topic!(original);
    read_topic!(teloxide_types);
}

#[test]
fn old_and_current_quiz_answers_share_one_wire_format() {
    use teloxide_types::Poll;
    let data = json!({
        "id":"p", "question":"q", "options":[{"text":"a","voter_count":1}],
        "is_closed":true, "total_voter_count":1, "is_anonymous":true,
        "type":"quiz", "allows_multiple_answers":false, "correct_option_id":0
    });
    let poll: Poll = from_value(data).unwrap();
    assert_eq!(poll.correct_option_id, Some(0));
    assert_eq!(poll.correct_option_ids.as_deref(), Some(&[0_u8][..]));
    let json = to_value(&poll).unwrap();
    assert!(json.get("correct_option_id").is_none());
    let current: Poll = from_value(json).unwrap();
    assert_eq!(current.correct_option_id, Some(0));
    assert_eq!(current.correct_option_ids([0, 1]).correct_option_id, None);
}
