use serde::{Deserialize, Deserializer, Serializer};
use serde_with::{DeserializeAs, SerializeAs};

use crate::{Chat, FileId, InputFile, MaybeAnonymousUser, MessageId, User};

// A method returning MessageId sends an object. Fields in other objects
// carry only its integer, including lists of deleted messages.
pub(crate) struct Id;

impl SerializeAs<MessageId> for Id {
    fn serialize_as<S: Serializer>(id: &MessageId, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(id.0)
    }
}

impl<'de> DeserializeAs<'de, MessageId> for Id {
    fn deserialize_as<D: Deserializer<'de>>(deserializer: D) -> Result<MessageId, D::Error> {
        i32::deserialize(deserializer).map(MessageId)
    }
}

pub(crate) struct RemoteFile;

impl<'de> DeserializeAs<'de, InputFile> for RemoteFile {
    fn deserialize_as<D: Deserializer<'de>>(deserializer: D) -> Result<InputFile, D::Error> {
        let value = String::deserialize(deserializer)?;
        // Never interpret an API string as a local path.
        if value.starts_with("https://") || value.starts_with("http://") {
            let url = value.parse().map_err(serde::de::Error::custom)?;
            Ok(InputFile::url(url))
        } else {
            Ok(InputFile::file_id(FileId(value)))
        }
    }
}

/// Only inaccessible messages have date zero. Keep that invariant even when
/// someone constructs an inaccessible message directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Zero;

impl serde::Serialize for Zero {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(0)
    }
}

impl<'de> Deserialize<'de> for Zero {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match i64::deserialize(deserializer)? {
            0 => Ok(Self),
            _ => Err(serde::de::Error::custom("inaccessible messages must have date zero")),
        }
    }
}

// Telegram can supply a placeholder user alongside an anonymous chat. Prefer
// the chat in that case, and always serialize under the original wire key.
fn sender<E: serde::de::Error>(
    user: Option<User>,
    chat: Option<Chat>,
) -> Result<MaybeAnonymousUser, E> {
    chat.map(MaybeAnonymousUser::Chat)
        .or_else(|| user.map(MaybeAnonymousUser::User))
        .ok_or_else(|| E::custom("missing user or chat"))
}

fn serialize_sender<S: Serializer>(
    sender: &MaybeAnonymousUser,
    chat_key: &'static str,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;

    let mut map = serializer.serialize_map(Some(1))?;
    match sender {
        MaybeAnonymousUser::Chat(chat) => map.serialize_entry(chat_key, chat)?,
        MaybeAnonymousUser::User(user) => map.serialize_entry("user", user)?,
    }
    map.end()
}

pub(crate) mod actor {
    use super::*;

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<MaybeAnonymousUser, D::Error> {
        #[derive(Deserialize)]
        struct Actor {
            user: Option<User>,
            actor_chat: Option<Chat>,
        }

        let actor = Actor::deserialize(d)?;
        sender(actor.user, actor.actor_chat)
    }

    pub fn serialize<S: Serializer>(actor: &MaybeAnonymousUser, s: S) -> Result<S::Ok, S::Error> {
        serialize_sender(actor, "actor_chat", s)
    }
}

pub(crate) mod voter {
    use super::*;

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<MaybeAnonymousUser, D::Error> {
        #[derive(Deserialize)]
        struct Voter {
            user: Option<User>,
            voter_chat: Option<Chat>,
        }

        let voter = Voter::deserialize(d)?;
        sender(voter.user, voter.voter_chat)
    }

    pub fn serialize<S: Serializer>(voter: &MaybeAnonymousUser, s: S) -> Result<S::Ok, S::Error> {
        serialize_sender(voter, "voter_chat", s)
    }
}

pub(crate) const fn one() -> u8 {
    1
}
pub(crate) fn is_one(value: &u8) -> bool {
    *value == 1
}

// Telegram message IDs start at 1. Ephemeral replies carry only an
// ephemeral_message_id and use the default MessageId for the absent target.
pub(crate) fn absent_message_id(id: &MessageId) -> bool {
    id.0 == 0
}

pub(crate) fn single_answer(ids: Option<&[u8]>) -> Option<u8> {
    match ids? {
        [id] => Some(*id),
        _ => None,
    }
}

pub(crate) fn star_count(currency: Option<&str>, amount: Option<i64>) -> Option<u32> {
    if currency? == "XTR" {
        amount?.try_into().ok()
    } else {
        None
    }
}
