//! Telegram Bot API requests for [`Bot`].
#![forbid(unsafe_code)]
#![cfg_attr(all(any(docsrs, dep_docsrs), feature = "nightly"), feature(doc_notable_trait))]
#![cfg_attr(feature = "nightly", feature(impl_trait_in_assoc_type))]

pub mod adaptors;
mod attachments;
mod bot;
pub mod payloads;
pub mod requests;
mod serde_multipart;

#[path = "../../teloxide-core/src"]
mod transport {
    pub mod errors;
    pub mod net;
}

pub use bot::Bot;
pub use payloads::*;
pub use requests::Requester;
pub use teloxide_types as types;
pub use transport::{
    errors,
    errors::{ApiError, DownloadError, RequestError},
    net,
};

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
