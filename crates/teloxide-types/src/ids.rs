//! Typed identifiers keep similar wire values distinct. Conversions let an
//! existing dispatcher pass IDs to the add-on without unpacking them first.
use derive_more::Display;
use serde::{Deserialize, Serialize};
use teloxide_core::types as core;

macro_rules! id {
    ($( $(#[$attr:meta])* $name:ident($inner:ty)),* $(,)?) => {$(
        #[derive(Clone, Debug, Default, Display, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        $(#[$attr])*
        pub struct $name(pub $inner);

        impl From<core::$name> for $name {
            fn from(id: core::$name) -> Self { Self(id.0) }
        }
        impl From<$name> for core::$name {
            fn from(id: $name) -> Self { Self(id.0) }
        }
    )*};
}

id! {
    #[derive(Copy)] ChatId(i64),
    #[derive(Copy)] UserId(u64),
    #[derive(Copy)] StoryId(u64),
    #[derive(Copy)] RequestId(i32),
    #[derive(Copy)] ChecklistTaskId(i32),
    #[derive(Copy)] UpdateId(u32),
    #[derive(Copy)]
    #[serde(from = "MessageIdObject", into = "MessageIdObject")]
    MessageId(i32),
}

macro_rules! string_ids {
    ($($name:ident),* $(,)?) => {
        id! { $($name(String)),* }
        $(
            impl From<String> for $name {
                fn from(id: String) -> Self { Self(id) }
            }
            impl From<&str> for $name {
                fn from(id: &str) -> Self { Self(id.to_owned()) }
            }
        )*
    };
}

string_ids! {
    BoostId, BusinessConnectionId, CallbackQueryId, CustomEmojiId, EffectId,
    FileId, FileUniqueId, GiftId, InlineQueryId, MediaGroupId, OwnedGiftId,
    PollId, PreCheckoutQueryId, ShippingQueryId, TelegramTransactionId,
}

// copyMessage returns an object. A thread or a field in a request carries
// only its numeric value.
#[derive(Serialize, Deserialize)]
struct MessageIdObject {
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
pub struct ThreadId(#[serde(with = "serde_with::As::<crate::wire::Id>")] pub MessageId);

impl From<core::ThreadId> for ThreadId {
    fn from(id: core::ThreadId) -> Self {
        Self(id.0.into())
    }
}
impl From<ThreadId> for core::ThreadId {
    fn from(id: ThreadId) -> Self {
        Self(id.0.into())
    }
}

impl UpdateId {
    #[must_use]
    pub fn as_offset(self) -> i32 {
        core::UpdateId::from(self).as_offset()
    }
}

impl ChatId {
    #[must_use]
    pub fn is_user(self) -> bool {
        core::ChatId::from(self).is_user()
    }
    #[must_use]
    pub fn is_group(self) -> bool {
        core::ChatId::from(self).is_group()
    }
    #[must_use]
    pub fn is_channel_or_supergroup(self) -> bool {
        core::ChatId::from(self).is_channel_or_supergroup()
    }
    #[must_use]
    pub fn as_user(self) -> Option<UserId> {
        core::ChatId::from(self).as_user().map(Into::into)
    }
}

impl UserId {
    pub const MIN: Self = Self(core::UserId::MIN.0);
    pub const MAX: Self = Self(core::UserId::MAX.0);
    #[must_use]
    pub fn url(self) -> url::Url {
        core::UserId::from(self).url()
    }
    #[must_use]
    pub fn is_anonymous(self) -> bool {
        core::UserId::from(self).is_anonymous()
    }
    #[must_use]
    pub fn is_channel(self) -> bool {
        core::UserId::from(self).is_channel()
    }
    #[must_use]
    pub fn is_telegram(self) -> bool {
        core::UserId::from(self).is_telegram()
    }
}

impl From<UserId> for ChatId {
    fn from(id: UserId) -> Self {
        Self(id.0 as i64)
    }
}
impl From<core::UserId> for ChatId {
    fn from(id: core::UserId) -> Self {
        UserId::from(id).into()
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
impl From<core::ChatId> for Recipient {
    fn from(id: core::ChatId) -> Self {
        Self::Id(id.into())
    }
}
impl From<core::UserId> for Recipient {
    fn from(id: core::UserId) -> Self {
        Self::Id(id.into())
    }
}
impl From<core::Recipient> for Recipient {
    fn from(recipient: core::Recipient) -> Self {
        match recipient {
            core::Recipient::Id(id) => id.into(),
            core::Recipient::ChannelUsername(name) => Self::ChannelUsername(name),
        }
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

impl From<core::TargetMessage> for TargetMessage {
    fn from(value: core::TargetMessage) -> Self {
        match value {
            core::TargetMessage::Common { chat_id, message_id } => {
                Self::Common { chat_id: chat_id.into(), message_id: message_id.into() }
            }
            core::TargetMessage::Inline { inline_message_id } => Self::Inline { inline_message_id },
        }
    }
}
