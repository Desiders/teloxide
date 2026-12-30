//! Telegram objects generated from the same Bot API schema as teloxide-methods.
//! The data model is local. File transport and utility functions use core.
#![forbid(unsafe_code)]

use crate as types;

mod compat;
mod files;
mod ids;
mod input;
mod media;
mod member;
mod message;
mod scalar;
mod update;
mod user;
mod wire;

pub use compat::*;
pub use files::{FileMeta, InputFile};
pub use ids::*;
pub use input::*;
pub use media::*;
pub use message::*;
pub use scalar::*;
pub use update::ChatAction;
pub use user::MaybeAnonymousUser;
pub use ReplyKeyboardRemove as KeyboardRemove;

/// The full bot profile returned by `get_me`.
pub type Me = BotFullInfo;

/// An identifier of a direct messages topic can have 52 significant bits.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize
)]
#[serde(transparent)]
pub struct TopicId(pub i64);

impl From<teloxide_core::types::TopicId> for TopicId {
    fn from(id: teloxide_core::types::TopicId) -> Self {
        Self(i64::from(id.0))
    }
}

include!("generated.rs");

impl std::ops::Deref for File {
    type Target = FileMeta;
    fn deref(&self) -> &FileMeta {
        &self.meta
    }
}
