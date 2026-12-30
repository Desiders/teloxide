//! Bot API requests using the same module layout as teloxide-core.
//!
//! With the usual teloxide prelude, import [`addon`] and [`setters`] to opt
//! into individual requests. For generated requests only, [`prelude`] also
//! brings [`requests::Requester`] into scope for direct calls on [`Bot`].
#![forbid(unsafe_code)]

pub mod adaptors;

pub use teloxide_core::{errors, net, ApiError, Bot, DownloadError, RequestError};
pub use teloxide_types as types;

/// Access generated methods without importing a second `Requester` trait.
/// The returned requests own a clone of the original bot and share its client.
///
/// ```
/// use teloxide_core::prelude::*;
/// use teloxide_methods::{addon, setters::*, types::InputRichMessage};
///
/// let bot = Bot::new("token");
/// let chat = ChatId(42);
/// let original = bot.send_message(chat, "Hello");
/// let rich = addon(&bot)
///     .send_rich_message(chat, InputRichMessage::html("<b>Hello</b>"))
///     .disable_notification(true);
/// ```
pub const fn addon(bot: &Bot) -> Addon<'_> {
    Addon(bot)
}

/// Borrowed view of a [`Bot`]. Construct it with [`addon`].
#[derive(Clone, Copy)]
pub struct Addon<'a>(&'a Bot);

/// Core request transports and the generated Telegram API.
pub mod requests {
    pub use crate::{adaptors::RequesterExt, Requester};
    pub use teloxide_core::requests::{
        HasPayload, JsonRequest, MultipartPayload, MultipartRequest, Output, Payload, Request,
        ResponseResult,
    };
}

/// Common imports for generated requests.
pub mod prelude {
    #[doc(no_inline)]
    pub use crate::{
        payloads::setters::*,
        requests::{Request, Requester, RequesterExt},
        types::{ChatId, UserId},
        Bot,
    };
}

// Keep the original root imports usable without introducing another trait.
pub use self::{payloads::setters, Requester as BotMethods};

use requests::{HasPayload, JsonRequest, MultipartPayload, MultipartRequest, Payload, Request};

include!("generated.rs");

// setGameScore used u32 in core. Accept those calls without requiring
// global integer conversions on core's ChatId or narrowing modern IDs.
mod game_score {
    use crate::types::{ChatId, UserId};

    pub struct Target(pub ChatId);

    impl From<ChatId> for Target {
        fn from(id: ChatId) -> Self {
            Self(id)
        }
    }

    impl From<UserId> for Target {
        fn from(id: UserId) -> Self {
            Self(id.into())
        }
    }

    impl From<u32> for Target {
        fn from(id: u32) -> Self {
            Self(ChatId(id.into()))
        }
    }

    impl From<i32> for Target {
        fn from(id: i32) -> Self {
            Self(ChatId(id.into()))
        }
    }
}

// Core writes "{{}}" for an empty struct part. For records with only optional
// fields the default is empty, so emit the JSON text directly in that case.
fn serialize_multipart_object<T: serde::Serialize + Default + PartialEq, S: serde::Serializer>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if *value == T::default() {
        serializer.serialize_str("{}")
    } else {
        value.serialize(serializer)
    }
}

fn serialize_optional_multipart_object<
    T: serde::Serialize + Default + PartialEq,
    S: serde::Serializer,
>(
    value: &Option<T>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => serialize_multipart_object(value, serializer),
        None => serializer.serialize_none(),
    }
}

// As a response MessageId is an object. Request fields and list entries
// use bare integers, both for JSON and multipart.
fn serialize_message_id<S: serde::Serializer>(
    id: &(impl Copy + Into<Option<types::MessageId>>),
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match (*id).into() {
        Some(id) => serializer.serialize_i32(id.0),
        None => serializer.serialize_none(),
    }
}

fn serialize_message_ids<S: serde::Serializer>(
    ids: &[types::MessageId],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(ids.iter().map(|id| id.0))
}

// Core's internally tagged StickerType already contains a sticker_type
// key. Multipart arguments need just the value, without a nested object.
fn serialize_sticker_type<S: serde::Serializer>(
    kind: &Option<types::StickerType>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use types::StickerType;
    match kind {
        Some(StickerType::Regular) => serializer.serialize_str("regular"),
        Some(StickerType::Mask) => serializer.serialize_str("mask"),
        Some(StickerType::CustomEmoji) => serializer.serialize_str("custom_emoji"),
        None => serializer.serialize_none(),
    }
}
