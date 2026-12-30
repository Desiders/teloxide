//! Typed identifiers keep similar wire values distinct.
use derive_more::Display;
use serde::{Deserialize, Serialize};

use crate::{ChatId, MessageId, UpdateId, UserId};

// copyMessage returns an object. A thread or a field in a request carries
// only its numeric value.
#[derive(Serialize, Deserialize)]
pub(crate) struct MessageIdObject {
    message_id: i32,
}
impl From<MessageIdObject> for MessageId {
    fn from(value: MessageIdObject) -> Self {
        Self(value.message_id)
    }
}
impl From<MessageId> for MessageIdObject {
    fn from(id: MessageId) -> Self {
        Self { message_id: id.0 }
    }
}

#[derive(Clone, Copy, Debug, Display, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ThreadId(#[serde(with = "serde_with::As::<MessageId>")] pub MessageId);

impl UpdateId {
    /// The next offset for `get_updates` after processing this update.
    #[must_use]
    pub fn as_offset(self) -> i32 {
        debug_assert!(self.0 < i32::MAX as u32);
        self.0 as i32 + 1
    }
}

// Bot API IDs encode the peer kind. Private t.me/c links use the channel's
// underlying MTProto ID without the Bot API marker.
pub(crate) enum BareChatId {
    User(UserId),
    Group,
    Channel(u64),
}

impl ChatId {
    pub(crate) fn to_bare(self) -> BareChatId {
        const MIN_CHANNEL: i64 = -1_997_852_516_352;
        const MAX_CHANNEL: i64 = -1_000_000_000_000;
        const MIN_GROUP: i64 = MAX_CHANNEL + 1;
        const MAX_USER: i64 = UserId::MAX.0 as i64;
        match self.0 {
            id @ MIN_CHANNEL..=MAX_CHANNEL => BareChatId::Channel((MAX_CHANNEL - id) as u64),
            MIN_GROUP..=-1 => BareChatId::Group,
            id @ 0..=MAX_USER => BareChatId::User(UserId(id as u64)),
            id => panic!("malformed chat id: {id}"),
        }
    }

    #[must_use]
    pub fn is_user(self) -> bool {
        matches!(self.to_bare(), BareChatId::User(_))
    }

    #[must_use]
    pub fn is_group(self) -> bool {
        matches!(self.to_bare(), BareChatId::Group)
    }

    #[must_use]
    pub fn is_channel_or_supergroup(self) -> bool {
        matches!(self.to_bare(), BareChatId::Channel(_))
    }

    #[must_use]
    pub fn as_user(self) -> Option<UserId> {
        match self.to_bare() {
            BareChatId::User(user) => Some(user),
            BareChatId::Group | BareChatId::Channel(_) => None,
        }
    }
}

impl UserId {
    pub const MIN: Self = Self(0);
    pub const MAX: Self = Self((1 << 40) - 1);

    #[must_use]
    pub fn url(self) -> url::Url {
        url::Url::parse(&format!("tg://user/?id={self}")).unwrap()
    }

    /// Telegram's stand-in for an anonymous group administrator.
    #[must_use]
    pub fn is_anonymous(self) -> bool {
        self == Self(1_087_968_824)
    }

    /// Telegram's stand-in for a sender posting on behalf of a channel.
    #[must_use]
    pub fn is_channel(self) -> bool {
        self == Self(136_817_688)
    }

    #[must_use]
    pub fn is_telegram(self) -> bool {
        self == Self(777_000)
    }
}

impl From<UserId> for ChatId {
    fn from(id: UserId) -> Self {
        Self(id.0 as i64)
    }
}

impl PartialEq<UserId> for ChatId {
    fn eq(&self, user: &UserId) -> bool {
        self.as_user() == Some(*user)
    }
}
impl PartialEq<ChatId> for UserId {
    fn eq(&self, chat: &ChatId) -> bool {
        chat == self
    }
}

/// A numeric chat identifier or a public channel username.
#[derive(Clone, Debug, Display, derive_more::From, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Recipient {
    Id(ChatId),
    ChannelUsername(String),
}

impl From<UserId> for Recipient {
    fn from(id: UserId) -> Self {
        Self::Id(id.into())
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TargetMessage {
    Common {
        chat_id: Recipient,
        #[serde(flatten)]
        message_id: MessageId,
    },
    Inline {
        inline_message_id: String,
    },
}

impl From<String> for TargetMessage {
    fn from(inline_message_id: String) -> Self {
        Self::Inline { inline_message_id }
    }
}
