//! User, chat and extended identity helpers.
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::{
    BotFullInfo, Chat, ChatFullInfo, ChatFullInfoPublicKind, ChatFullInfoPublicSupergroup,
    ChatLocation, ChatPermissions, Message, ReactionType, Seconds, User,
};

impl User {
    #[must_use]
    pub fn full_name(&self) -> String {
        match &self.last_name {
            Some(last) => format!("{} {last}", self.first_name),
            None => self.first_name.clone(),
        }
    }

    #[must_use]
    pub fn mention(&self) -> Option<String> {
        Some(format!("@{}", self.username.as_deref()?))
    }

    #[must_use]
    pub fn url(&self) -> Url {
        self.id.url()
    }

    #[must_use]
    pub fn tme_url(&self) -> Option<Url> {
        format!("https://t.me/{}", self.username.as_deref()?).parse().ok()
    }

    #[must_use]
    pub fn preferably_tme_url(&self) -> Url {
        self.tme_url().unwrap_or_else(|| self.url())
    }

    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        self.id.is_anonymous()
    }

    #[must_use]
    pub fn is_channel(&self) -> bool {
        self.id.is_channel()
    }

    #[must_use]
    pub fn is_telegram(&self) -> bool {
        self.id.is_telegram()
    }
}

/// A user acting directly or a chat acting on an anonymous user's behalf.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, Deserialize)]
#[serde(untagged)]
pub enum MaybeAnonymousUser {
    User(User),
    Chat(Chat),
}

impl MaybeAnonymousUser {
    #[must_use]
    pub fn is_user(&self) -> bool {
        matches!(self, Self::User(_))
    }

    #[must_use]
    pub fn is_chat(&self) -> bool {
        matches!(self, Self::Chat(_))
    }

    #[must_use]
    pub fn chat(&self) -> Option<&Chat> {
        match self {
            Self::Chat(chat) => Some(chat),
            Self::User(_) => None,
        }
    }

    #[must_use]
    pub fn user(&self) -> Option<&User> {
        match self {
            Self::User(user) => Some(user),
            Self::Chat(_) => None,
        }
    }
}

pub(crate) fn deserialize_bot<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<User, D::Error> {
    let user = User::deserialize(deserializer)?;
    if !user.is_bot {
        return Err(serde::de::Error::custom("BotFullInfo.is_bot must be true"));
    }
    Ok(user)
}

impl BotFullInfo {
    /// The bot's primary username, falling back to an active username.
    ///
    /// # Panics
    /// Like teloxide-core's `Me::username`, requires a bot with a username.
    /// Use `user.username.as_deref()` when the bot may lack a username.
    #[must_use]
    pub fn username(&self) -> &str {
        self.user
            .username
            .as_deref()
            .or_else(|| self.active_usernames.as_ref()?.first().map(String::as_str))
            .expect("bot has no username")
    }

    #[must_use]
    pub fn mention(&self) -> String {
        format!("@{}", self.username())
    }

    #[must_use]
    pub fn tme_url(&self) -> Url {
        format!("https://t.me/{}", self.username()).parse().expect("invalid Telegram username")
    }
}

impl ChatFullInfo {
    fn supergroup(&self) -> Option<&ChatFullInfoPublicSupergroup> {
        match &self.public()?.kind {
            ChatFullInfoPublicKind::Supergroup(chat) => Some(chat),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_group_chat(&self) -> bool {
        self.is_group() || self.is_supergroup()
    }

    #[must_use]
    pub fn linked_chat_id(&self) -> Option<i64> {
        match &self.public()?.kind {
            ChatFullInfoPublicKind::Channel(chat) => chat.linked_chat_id,
            ChatFullInfoPublicKind::Supergroup(chat) => chat.linked_chat_id,
            ChatFullInfoPublicKind::Group(_) => None,
        }
    }

    #[must_use]
    pub fn permissions(&self) -> Option<ChatPermissions> {
        match &self.public()?.kind {
            ChatFullInfoPublicKind::Group(chat) => chat.permissions.clone(),
            ChatFullInfoPublicKind::Supergroup(chat) => chat.permissions.clone(),
            ChatFullInfoPublicKind::Channel(_) => None,
        }
    }

    #[must_use]
    pub fn sticker_set_name(&self) -> Option<&str> {
        self.supergroup()?.sticker_set_name.as_deref()
    }

    #[must_use]
    pub fn can_set_sticker_set(&self) -> bool {
        self.supergroup().is_some_and(|chat| chat.can_set_sticker_set)
    }

    #[must_use]
    pub fn custom_emoji_sticker_set_name(&self) -> Option<&str> {
        self.supergroup()?.custom_emoji_sticker_set_name.as_deref()
    }

    #[must_use]
    pub fn slow_mode_delay(&self) -> Option<Seconds> {
        self.supergroup()?.slow_mode_delay
    }

    #[must_use]
    pub fn unrestrict_boost_count(&self) -> Option<u16> {
        self.supergroup()?.unrestrict_boost_count
    }

    #[must_use]
    pub fn location(&self) -> Option<&ChatLocation> {
        self.supergroup()?.location.as_ref()
    }

    #[must_use]
    pub fn join_to_send_messages(&self) -> bool {
        self.supergroup().is_some_and(|chat| chat.join_to_send_messages)
    }

    #[must_use]
    pub fn join_by_request(&self) -> bool {
        self.supergroup().is_some_and(|chat| chat.join_by_request)
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.public()?.description.as_deref()
    }

    #[must_use]
    pub fn invite_link(&self) -> Option<&str> {
        self.public()?.invite_link.as_deref()
    }

    #[must_use]
    pub fn has_protected_content(&self) -> bool {
        self.public().is_some_and(|chat| chat.has_protected_content)
    }

    #[must_use]
    pub fn available_reactions(&self) -> Option<&[ReactionType]> {
        self.public()?.available_reactions.as_deref()
    }

    #[must_use]
    pub fn bio(&self) -> Option<&str> {
        self.private()?.bio.as_deref()
    }

    #[must_use]
    pub fn has_private_forwards(&self) -> bool {
        self.private().is_some_and(|chat| chat.has_private_forwards)
    }

    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        self.pinned_message.as_deref().into_iter().flat_map(Message::mentioned_users)
    }
}
