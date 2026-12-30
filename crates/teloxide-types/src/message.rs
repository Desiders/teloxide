//! Message helpers that depend on teloxide's API rather than the wire schema.
use std::ops::Range;

use chrono::{DateTime, Utc};
use url::Url;

use crate::{
    ids::BareChatId, Chat, ChatId, Game, MediaKind, Message, MessageEntity, MessageEntityKind,
    MessageId, MessageOrigin, Poll, User,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ChatMigration {
    To {
        #[serde(rename = "migrate_to_chat_id")]
        chat_id: ChatId,
    },
    From {
        #[serde(rename = "migrate_from_chat_id")]
        chat_id: ChatId,
    },
}

impl From<Message> for MessageId {
    fn from(message: Message) -> Self {
        message.id
    }
}

impl From<&Message> for MessageId {
    fn from(message: &Message) -> Self {
        message.id
    }
}

impl MessageOrigin {
    #[must_use]
    pub fn date(&self) -> DateTime<Utc> {
        match self {
            Self::User { date, .. }
            | Self::HiddenUser { date, .. }
            | Self::Chat { date, .. }
            | Self::Channel { date, .. } => *date,
        }
    }
}

impl Message {
    #[must_use]
    pub fn from(&self) -> Option<&User> {
        self.from.as_ref()
    }

    #[must_use]
    pub fn sender_chat(&self) -> Option<&Chat> {
        self.sender_chat.as_ref()
    }

    #[must_use]
    pub fn forward_date(&self) -> Option<DateTime<Utc>> {
        self.forward_origin().map(MessageOrigin::date)
    }

    #[must_use]
    pub fn forward_from_user(&self) -> Option<&User> {
        match self.forward_origin()? {
            MessageOrigin::User { sender_user, .. } => Some(sender_user),
            _ => None,
        }
    }

    #[must_use]
    pub fn forward_from_chat(&self) -> Option<&Chat> {
        match self.forward_origin()? {
            MessageOrigin::Chat { sender_chat, .. } => Some(sender_chat),
            _ => None,
        }
    }

    #[must_use]
    pub fn forward_from_sender_name(&self) -> Option<&str> {
        match self.forward_origin()? {
            MessageOrigin::HiddenUser { sender_user_name, .. } => Some(sender_user_name),
            _ => None,
        }
    }

    #[must_use]
    pub fn forward_from_message_id(&self) -> Option<MessageId> {
        match self.forward_origin()? {
            MessageOrigin::Channel { message_id, .. } => Some(*message_id),
            _ => None,
        }
    }

    #[must_use]
    pub fn forward_author_signature(&self) -> Option<&str> {
        match self.forward_origin()? {
            MessageOrigin::Chat { author_signature, .. }
            | MessageOrigin::Channel { author_signature, .. } => author_signature.as_deref(),
            _ => None,
        }
    }

    #[must_use]
    pub fn chat_migration(&self) -> Option<&ChatMigration> {
        match self.media_kind()? {
            MediaKind::Migration(migration) => Some(migration),
            _ => None,
        }
    }

    #[must_use]
    pub fn migrate_to_chat_id(&self) -> Option<&ChatId> {
        match self.chat_migration()? {
            ChatMigration::To { chat_id } => Some(chat_id),
            _ => None,
        }
    }

    #[must_use]
    pub fn migrate_from_chat_id(&self) -> Option<&ChatId> {
        match self.chat_migration()? {
            ChatMigration::From { chat_id } => Some(chat_id),
            _ => None,
        }
    }

    #[must_use]
    pub fn url(&self) -> Option<Url> {
        Self::url_of(self.chat.id, self.chat.username(), self.id)
    }

    #[must_use]
    pub fn url_of(chat_id: ChatId, username: Option<&str>, message_id: MessageId) -> Option<Url> {
        let BareChatId::Channel(channel) = chat_id.to_bare() else { return None };
        let link = match username {
            Some(name) => format!("https://t.me/{name}/{message_id}"),
            None => format!("https://t.me/c/{channel}/{message_id}"),
        };
        Some(Url::parse(&link).unwrap())
    }

    #[must_use]
    pub fn comment_url(&self, comment_id: MessageId) -> Option<Url> {
        Self::comment_url_of(self.chat.id, self.chat.username(), self.id, comment_id)
    }

    #[must_use]
    pub fn comment_url_of(
        chat_id: ChatId,
        username: Option<&str>,
        post_id: MessageId,
        comment_id: MessageId,
    ) -> Option<Url> {
        let mut url = Self::url_of(chat_id, username, post_id)?;
        url.set_query(Some(&format!("comment={comment_id}")));
        Some(url)
    }

    #[must_use]
    pub fn url_in_thread(&self, thread_starter_msg_id: MessageId) -> Option<Url> {
        Self::url_in_thread_of(self.chat.id, self.chat.username(), thread_starter_msg_id, self.id)
    }

    #[must_use]
    pub fn url_in_thread_of(
        chat_id: ChatId,
        username: Option<&str>,
        thread_starter_msg_id: MessageId,
        message_id: MessageId,
    ) -> Option<Url> {
        let mut url = Self::url_of(chat_id, username, message_id)?;
        url.set_query(Some(&format!("thread={thread_starter_msg_id}")));
        Some(url)
    }

    #[must_use]
    pub fn parse_entities(&self) -> Option<Vec<MessageEntityRef<'_>>> {
        Some(MessageEntityRef::parse(self.text()?, self.entities()?))
    }

    #[must_use]
    pub fn parse_caption_entities(&self) -> Option<Vec<MessageEntityRef<'_>>> {
        Some(MessageEntityRef::parse(self.caption()?, self.caption_entities()?))
    }

    /// The sender and other users referenced by the message, including replies.
    /// The same user can occur more than once.
    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        // Only the recursive reply branch needs indirection.
        fn reply_users(message: &Message) -> Box<dyn Iterator<Item = &User> + Send + Sync + '_> {
            Box::new(message.mentioned_users())
        }

        self.from
            .iter()
            .chain(&self.via_bot)
            .chain(self.reply_to_message().into_iter().flat_map(reply_users))
            .chain(self.new_chat_members().into_iter().flatten())
            .chain(self.left_chat_member())
            .chain(self.forward_from_user())
            .chain(self.game().into_iter().flat_map(Game::mentioned_users))
            .chain(entity_users(self.entities()))
            .chain(entity_users(self.caption_entities()))
            .chain(self.poll().into_iter().flat_map(Poll::mentioned_users))
            .chain(
                self.proximity_alert_triggered()
                    .into_iter()
                    .flat_map(|a| [&a.traveler, &a.watcher]),
            )
            .chain(self.video_chat_participants_invited().into_iter().flat_map(|i| &i.users))
    }
}

fn entity_users(entities: Option<&[MessageEntity]>) -> impl Iterator<Item = &User> {
    entities.into_iter().flatten().filter_map(|entity| match &entity.kind {
        MessageEntityKind::TextMention { user } => Some(user),
        _ => None,
    })
}

impl Game {
    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        entity_users(self.text_entities.as_deref())
    }
}

impl Poll {
    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        entity_users(self.explanation_entities.as_deref())
    }
}

/// A Telegram entity referring to a byte range of its original UTF-8 message.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct MessageEntityRef<'a> {
    kind: &'a MessageEntityKind,
    message: &'a str,
    range: Range<usize>,
}

impl<'a> MessageEntityRef<'a> {
    #[must_use]
    pub fn kind(&self) -> &'a MessageEntityKind {
        self.kind
    }

    #[must_use]
    pub fn text(&self) -> &'a str {
        &self.message[self.range.clone()]
    }

    #[must_use]
    pub fn message_text(&self) -> &'a str {
        self.message
    }

    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }

    #[must_use]
    pub fn start(&self) -> usize {
        self.range.start
    }

    #[must_use]
    pub fn end(&self) -> usize {
        self.range.end
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.range.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.range.is_empty()
    }

    /// Convert UTF-16 offsets to byte ranges while preserving entity order.
    ///
    /// # Panics
    /// Panics if an entity boundary is outside the text or splits a surrogate
    /// pair.
    #[must_use]
    pub fn parse(text: &'a str, entities: &'a [MessageEntity]) -> Vec<Self> {
        let mut result = entities
            .iter()
            .map(|entity| Self {
                kind: &entity.kind,
                message: text,
                range: entity.offset
                    ..entity.offset.checked_add(entity.length).expect("entity range overflow"),
            })
            .collect::<Vec<_>>();

        // A single traversal of the text also handles overlapping entities.
        let mut boundaries = result
            .iter_mut()
            .flat_map(|entity| [&mut entity.range.start, &mut entity.range.end])
            .collect::<Vec<_>>();
        boundaries.sort_unstable_by_key(|position| **position);
        let mut chars = text.chars();
        let (mut bytes, mut units) = (0, 0);
        for position in boundaries {
            while units < *position {
                let ch = chars.next().expect("entity outside message");
                units += ch.len_utf16();
                bytes += ch.len_utf8();
            }
            assert_eq!(units, *position, "entity splits a surrogate pair");
            *position = bytes;
        }
        result
    }
}
