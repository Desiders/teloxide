mod common;

use serde_json::{from_value, json, to_value, Value};
use teloxide_core::types as core;
use teloxide_types::{
    BotFullInfo, Chat, ChatFullInfo, ChatFullInfoKind, ChatFullInfoPublicKind, ChatId,
    MaybeAnonymousUser, Me, User,
};

#[test]
fn bot_identity_matches_the_flattened_core_user() {
    let data = json!({
        "id": 42, "first_name":"Example", "username":"ExampleBot", "is_bot":true,
        "can_join_groups":true,
        "can_read_all_group_messages":false,
        "supports_guest_queries":true,
        "supports_inline_queries":true,
        "needs_inline_query_location":false,
        "can_connect_to_business":false,
        "has_main_web_app":false,
        "has_topics_enabled":false,
        "allows_users_to_create_topics":false,
        "has_topic_sidebar":false,
        "can_manage_bots":true,
        "supports_join_request_queries":true
    });
    let bot: Me = from_value(data.clone()).unwrap();
    let reference: core::Me = from_value(data.clone()).unwrap();
    let identity: &User = &bot;
    assert_eq!(to_value(identity).unwrap(), to_value(&reference.user).unwrap());
    assert_eq!(bot.username(), reference.username());
    assert_eq!(bot.mention(), reference.mention());
    assert_eq!(bot.tme_url(), reference.tme_url());
    assert_eq!(bot.full_name(), reference.full_name());
    assert!(bot.can_manage_bots);
    assert_eq!(to_value(bot).unwrap(), data);

    let mut invalid = data;
    invalid["is_bot"] = json!(false);
    assert!(from_value::<BotFullInfo>(invalid).is_err());
}

#[test]
fn older_bot_records_and_alternative_usernames() {
    let bot: Me = from_value(json!({
        "id": 44, "first_name":"Example", "is_bot":true,
        "can_join_groups":true, "can_read_all_group_messages":false,
        "supports_inline_queries":false, "has_main_web_app":false,
        "active_usernames":["ActiveBot"]
    }))
    .unwrap();
    assert!(!bot.supports_guest_queries);
    assert_eq!(bot.mention(), "@ActiveBot");
    let user: User = bot.user;
    assert_eq!(user.preferably_tme_url(), user.id.url());
}

fn chat(mut data: Value) -> (ChatFullInfo, core::ChatFullInfo) {
    data["accent_color_id"] = json!(4);
    data["max_reaction_count"] = json!(3);
    data["accepted_gift_types"] = json!({
        "unlimited_gifts": false,
        "limited_gifts": true,
        "unique_gifts": true,
        "premium_subscription": true,
        "gifts_from_channels": true
    });
    let chat: ChatFullInfo = from_value(data.clone()).unwrap();
    assert_eq!(to_value(&chat).unwrap(), data);
    let reference = from_value(data).unwrap();
    (chat, reference)
}

#[test]
fn extended_chat_retains_identity_and_group_helpers() {
    let (info, reference) = chat(json!({
        "id": -1001160242915_i64, "type":"supergroup", "title":"News",
        "is_forum":true, "username":"Example", "description":"Daily news",
        "slow_mode_delay":60, "unrestrict_boost_count":3, "join_by_request":true,
        "linked_chat_id":-1001555296434_i64, "has_protected_content":true
    }));
    let ChatFullInfo { id: ChatId(id), kind, .. } = &info;
    assert_eq!(*id, reference.id.0);
    let ChatFullInfoKind::Public(public) = kind else { panic!("expected public chat") };
    let ChatFullInfoPublicKind::Supergroup(group) = &public.kind else {
        panic!("expected supergroup")
    };
    assert!(group.is_forum);
    assert_eq!(group.linked_chat_id, Some(-1001555296434_i64));
    assert_eq!(info.title(), reference.title());
    assert_eq!(info.username(), reference.username());
    assert_eq!(info.is_group_chat(), reference.is_group_chat());
    assert_eq!(info.is_supergroup(), reference.is_supergroup());
    assert_eq!(info.description(), reference.description());
    assert_eq!(
        to_value(info.slow_mode_delay()).unwrap(),
        to_value(reference.slow_mode_delay()).unwrap()
    );
    assert_eq!(info.unrestrict_boost_count(), reference.unrestrict_boost_count());
    assert_eq!(info.join_by_request(), reference.join_by_request());
    assert_eq!(info.linked_chat_id(), reference.linked_chat_id());
    assert_eq!(info.has_protected_content(), reference.has_protected_content());
}

#[test]
fn extended_private_chat_exposes_users_in_the_pinned_message() {
    let (info, reference) = chat(json!({
        "id": 11, "type":"private", "first_name":"Ann", "last_name":"Lee", "username":"ann",
        "bio":"Hi!", "has_private_forwards":true,
        "rating":{"level":2, "rating":140, "current_level_rating":100},
        "first_profile_audio":{"file_id":"song","file_unique_id":"audio","duration":5},
        "ton_wallet_card":{"address":"wallet","amount":"0","stickers":[]},
        "active_usernames":["ann"], "share_theme":{"type":"emoji","emojis":[]},
        "personal_chat": {"type":"channel","id":-5,"title":"Blog"},
        "pinned_message": {
            "message_id": 8, "chat": common::private_chat(11), "date":1234,
            "from":{"id":11, "first_name":"Ann", "is_bot":false}, "text":"Hello"
        }
    }));
    let ChatFullInfoKind::Private(private) = &info.kind else { panic!("expected private chat") };
    assert_eq!(private.personal_chat.as_deref().unwrap().title(), Some("Blog"));
    assert_eq!(private.rating.as_ref().unwrap().level, 2);
    assert_eq!(private.first_profile_audio.as_ref().unwrap().duration.seconds(), 5);
    assert_eq!(private.ton_wallet_card.as_ref().unwrap().address, "wallet");
    assert_eq!(private.active_usernames.as_ref().unwrap(), &["ann"]);
    assert!(private.share_theme.is_some());
    assert_eq!(info.first_name(), reference.first_name());
    assert_eq!(info.last_name(), reference.last_name());
    assert_eq!(info.is_private(), reference.is_private());
    assert_eq!(info.bio(), reference.bio());
    assert_eq!(info.has_private_forwards(), reference.has_private_forwards());
    assert_eq!(
        info.mentioned_users().map(|u| u.id.0).collect::<Vec<_>>(),
        reference.mentioned_users().map(|u| u.id.0).collect::<Vec<_>>()
    );
}

#[test]
fn chat_kinds_require_a_known_tag_and_omit_absent_names() {
    for data in [
        json!({"id": 42, "type": "private"}),
        json!({"id": 41, "type": "private", "username": "alice", "first_name":"Alice"}),
        json!({"id": -1, "type": "group", "title": "Friends"}),
        json!({"id": -2, "type": "channel", "username": "news"}),
        json!({"id": -3, "type": "supergroup", "is_forum": true}),
        json!({"id": -4, "type": "supergroup", "is_direct_messages": true}),
    ] {
        let chat: Chat = from_value(data.clone()).unwrap();
        let original: core::Chat = from_value(data.clone()).unwrap();
        assert_eq!(to_value(&chat).unwrap(), data);
        assert_eq!(chat.is_chat(), original.is_chat());
        assert_eq!(chat.is_private(), original.is_private());
        assert_eq!(chat.is_group(), original.is_group());
        assert_eq!(chat.is_supergroup(), original.is_supergroup());
        assert_eq!(chat.is_channel(), original.is_channel());
        assert_eq!(chat.username(), original.username());
        assert_eq!(chat.title(), original.title());
    }
    assert!(from_value::<Chat>(json!({"id": 1, "type": "unexpected"})).is_err());
    assert!(from_value::<Chat>(json!({"id": 1})).is_err());
}

#[test]
fn anonymous_actors_keep_user_and_chat_helpers() {
    let data = json!({
        "id": 42, "first_name":"Ann", "last_name":"Lee",
        "username":"ann", "is_bot":false, "is_premium":true
    });
    let actor: MaybeAnonymousUser = from_value(data.clone()).unwrap();
    let reference: core::User = from_value(data.clone()).unwrap();
    assert!(actor.is_user());
    assert!(actor.chat().is_none());
    let user = actor.user().unwrap();
    assert_eq!(to_value(user).unwrap(), data);
    assert_eq!(user.full_name(), reference.full_name());
    assert_eq!(user.mention(), reference.mention());
    assert_eq!(user.url(), reference.url());
    assert_eq!(user.preferably_tme_url(), reference.preferably_tme_url());

    let actor: MaybeAnonymousUser = from_value(json!({"id":-1, "type":"group"})).unwrap();
    assert!(actor.is_chat());
    assert!(actor.user().is_none());
    assert!(actor.chat().unwrap().is_group());
}

#[test]
fn full_channel_and_group_keep_their_distinct_kinds() {
    let (info, _) = chat(json!({
        "id":-10, "type":"channel", "title":"News", "can_send_paid_media":true,
        "linked_chat_id": -20, "active_usernames":["news"],
        "share_theme":{"type":"emoji","emojis":[]}
    }));
    assert!(info.is_channel());
    let ChatFullInfoKind::Public(public) = info.kind else { panic!("expected public chat") };
    let ChatFullInfoPublicKind::Channel(channel) = public.kind else { panic!("expected channel") };
    assert_eq!(channel.linked_chat_id, Some(-20));
    assert!(channel.can_send_paid_media);
    assert!(channel.share_theme.is_some());
    assert_eq!(channel.active_usernames.unwrap(), ["news"]);

    let (info, _) = chat(json!({"id":-1, "type":"group", "title":"Family"}));
    assert!(info.is_group_chat());
    let ChatFullInfoKind::Public(public) = info.kind else { panic!("expected public chat") };
    let ChatFullInfoPublicKind::Group(group) = public.kind else { panic!("expected group") };
    assert!(group.permissions.is_none());
}
