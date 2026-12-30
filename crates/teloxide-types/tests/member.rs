use serde_json::{from_value, json, to_value, Value};
use teloxide_types::{
    ChatMember, ChatMemberKind, ChatMemberOwner, ChatMemberStatus, ChatMemberUpdated,
    ChatPermissions, UntilDate, UserId,
};

fn user(id: u64) -> Value {
    json!({"id": id, "is_bot": false, "first_name": "Ann"})
}

#[test]
fn creator_has_a_shared_user_and_owner_rights() {
    let source = json!({
        "user": user(4), "status": "creator", "is_anonymous": true, "custom_title": "Founder"
    });
    let owner = from_value::<ChatMemberOwner>(source.clone()).unwrap();
    let member: ChatMember = owner.into();
    assert_eq!(to_value(&member).unwrap(), source);
    assert_eq!(member.user.id, UserId(4));
    assert_eq!(member.status(), ChatMemberStatus::Owner);
    assert_eq!(to_value(member.status()).unwrap(), "creator");
    assert!(matches!(member.kind, ChatMemberKind::Owner(_)));
    assert!(member.status().is_owner());
    assert!(member.is_privileged() && member.is_present());
    assert!(member.can_promote_members() && member.can_edit_stories());
    assert!(!member.can_be_edited());
    assert!(member.is_anonymous());
    assert_eq!(member.custom_title(), Some("Founder"));
}

#[test]
fn older_administrators_default_new_rights_to_false() {
    let admin = from_value::<ChatMember>(json!({
        "user": user(5), "status": "administrator", "is_anonymous": false,
        "can_be_edited": true, "can_manage_chat": true, "can_delete_messages": true,
        "can_manage_video_chats": false, "can_restrict_members": true,
        "can_promote_members": false, "can_change_info": true, "can_invite_users": true
    }))
    .unwrap();
    assert!(admin.is_administrator() && admin.can_be_edited());
    assert!(admin.can_delete_messages());
    assert!(!admin.can_promote_members());
    assert!(!admin.can_edit_stories());
    assert!(!admin.can_send_welcome_messages());
}

#[test]
fn membership_and_expiration_are_distinct() {
    let mut source = json!({
        "user": user(6), "status": "restricted", "is_member": false, "until_date": 0,
        "can_send_messages": true, "can_send_audios": false, "can_send_documents": false,
        "can_send_photos": false, "can_send_videos": true, "can_send_video_notes": false,
        "can_send_voice_notes": false, "can_send_polls": false, "can_send_other_messages": false,
        "can_add_web_page_previews": false, "can_change_info": false, "can_invite_users": false,
        "can_pin_messages": false, "can_manage_topics": false
    });
    let restricted: ChatMember = from_value(source.clone()).unwrap();
    assert!(restricted.is_restricted());
    assert!(!restricted.is_present());
    assert_eq!(restricted.until_date(), Some(UntilDate::Forever));
    source["is_member"] = json!(true);
    assert!(from_value::<ChatMember>(source).unwrap().is_present());

    let source = json!({"user": user(7), "status": "kicked", "until_date": 0});
    let banned: ChatMember = from_value(source.clone()).unwrap();
    assert!(banned.is_banned() && !banned.is_present());
    assert_eq!(banned.until_date(), Some(UntilDate::Forever));
    assert_eq!(to_value(banned).unwrap(), source);

    let subscriber: ChatMember = from_value(json!({
        "user": user(8), "status": "member", "until_date": 1_900_000_000, "tag": "guest"
    }))
    .unwrap();
    let Some(UntilDate::Date(end)) = subscriber.until_date() else { panic!("missing expiration") };
    assert_eq!(end.timestamp(), 1_900_000_000);
    assert!(subscriber.is_member() && subscriber.is_present());
    let ChatMemberKind::Member(member) = subscriber.kind else { panic!("expected member") };
    assert_eq!(member.tag.as_deref(), Some("guest"));
}

#[test]
fn membership_update_mentions_actor_and_target_once() {
    let update: ChatMemberUpdated = from_value(json!({
        "chat": {"id": -1, "type": "group", "title": "Example"},
        "from": user(2), "date": 1_700_000_000,
        "old_chat_member": {"user": user(3), "status": "left"},
        "new_chat_member": {"user": user(3), "status": "member"}
    }))
    .unwrap();
    assert!(update.old_chat_member.is_left());
    assert!(!update.via_join_request && !update.via_chat_folder_invite_link);
    let ids = update.mentioned_users().map(|u| u.id).collect::<Vec<_>>();
    assert_eq!(ids, [UserId(2), UserId(3)]);
}

#[test]
fn permission_bits_match_core_and_preserve_explicit_denials() {
    use teloxide_core::types::ChatPermissions as Core;
    use ChatPermissions as Flags;

    let media = Flags::SEND_MEDIA_MESSAGES;
    assert_eq!(media.bits(), Core::SEND_MEDIA_MESSAGES.bits());
    assert!(media.can_send_media_messages());
    assert!(!(media - Flags::SEND_AUDIOS).can_send_media_messages());
    let flags = Flags::SEND_MESSAGES | Flags::PIN_MESSAGES;
    let raw = to_value(&flags).unwrap();
    assert_eq!(raw["can_react_to_messages"], false);
    assert_eq!(raw["can_edit_tag"], false);
    assert_eq!(raw["can_manage_topics"], false);
    assert_eq!(from_value::<Flags>(raw).unwrap(), flags);

    let inherited: Flags = from_value(json!({
        "can_send_messages": true, "can_pin_messages": true
    }))
    .unwrap();
    assert!(inherited.can_react_to_messages());
    assert!(inherited.can_edit_tag() && inherited.can_manage_topics());
    for flag in Flags::all().iter() {
        assert_eq!(from_value::<Flags>(to_value(&flag).unwrap()).unwrap(), flag);
    }
}
