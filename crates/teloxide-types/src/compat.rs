//! Builders and accessors whose signatures are specific to teloxide.

use crate::{
    Chat, ForceReply, InlineKeyboardButton, InlineKeyboardMarkup, InputPollOption, KeyboardButton,
    KeyboardRemove, MaybeInaccessibleMessage, Message, MessageId, ReplyMarkup, ReplyParameters,
};

pub use crate::{
    AreaPosition as StoryAreaPosition, MediaPaidMedia as MediaPaid,
    ReplyKeyboardMarkup as KeyboardMarkup,
};

// Telegram permits both a missing type and the empty string for unrestricted
// polls.
impl<'de> serde::Deserialize<'de> for crate::KeyboardButtonPollType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Poll {
            #[serde(default, rename = "type")]
            kind: String,
        }

        match Poll::deserialize(deserializer)?.kind.as_str() {
            "" => Ok(Self::Any),
            "quiz" => Ok(Self::Quiz),
            "regular" => Ok(Self::Regular),
            other => Err(serde::de::Error::unknown_variant(other, &["", "quiz", "regular"])),
        }
    }
}

impl ReplyParameters {
    /// Reply to a regular message. Use `default()` for an ephemeral reply.
    #[must_use]
    pub fn new(message_id: MessageId) -> Self {
        Self::default().message_id(message_id)
    }
}

fn rows<T>(buttons: impl IntoIterator<Item = impl IntoIterator<Item = T>>) -> Vec<Vec<T>> {
    buttons.into_iter().map(|row| row.into_iter().collect()).collect()
}

fn append_button<T>(rows: &mut Vec<Vec<T>>, index: usize, button: T) {
    match rows.get_mut(index) {
        Some(row) => row.push(button),
        None => rows.push(vec![button]),
    }
}

impl InlineKeyboardMarkup {
    #[must_use]
    pub fn new<I>(buttons: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoIterator<Item = InlineKeyboardButton>,
    {
        Self::default().inline_keyboard(buttons)
    }

    #[must_use]
    pub fn inline_keyboard<I>(mut self, buttons: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoIterator<Item = InlineKeyboardButton>,
    {
        self.inline_keyboard = rows(buttons);
        self
    }

    #[must_use]
    pub fn append_row<R: IntoIterator<Item = InlineKeyboardButton>>(mut self, buttons: R) -> Self {
        self.inline_keyboard.push(buttons.into_iter().collect());
        self
    }

    #[must_use]
    pub fn append_to_row(mut self, index: usize, button: InlineKeyboardButton) -> Self {
        append_button(&mut self.inline_keyboard, index, button);
        self
    }
}

impl crate::ReplyKeyboardMarkup {
    #[must_use]
    pub fn new<K>(buttons: K) -> Self
    where
        K: IntoIterator,
        K::Item: IntoIterator<Item = KeyboardButton>,
    {
        Self { keyboard: rows(buttons), ..Self::default() }
    }

    #[must_use]
    pub fn append_row<R: IntoIterator<Item = KeyboardButton>>(mut self, buttons: R) -> Self {
        self.keyboard.push(buttons.into_iter().collect());
        self
    }

    #[must_use]
    pub fn append_to_row(mut self, index: usize, button: KeyboardButton) -> Self {
        append_button(&mut self.keyboard, index, button);
        self
    }
}

impl ReplyMarkup {
    #[must_use]
    pub fn inline_kb<I>(buttons: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoIterator<Item = InlineKeyboardButton>,
    {
        Self::InlineKeyboard(InlineKeyboardMarkup::new(buttons))
    }

    #[must_use]
    pub fn keyboard<K>(buttons: K) -> Self
    where
        K: IntoIterator,
        K::Item: IntoIterator<Item = KeyboardButton>,
    {
        Self::Keyboard(KeyboardMarkup::new(buttons))
    }

    #[must_use]
    pub fn kb_remove() -> Self {
        Self::KeyboardRemove(KeyboardRemove::new())
    }

    #[must_use]
    pub fn force_reply() -> Self {
        Self::ForceReply(ForceReply::new())
    }
}

impl From<String> for InputPollOption {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for InputPollOption {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl MaybeInaccessibleMessage {
    #[must_use]
    pub fn id(&self) -> MessageId {
        match self {
            Self::Regular(message) => message.id,
            Self::Inaccessible(message) => message.message_id,
        }
    }

    #[must_use]
    pub fn regular_message(&self) -> Option<&Message> {
        match self {
            Self::Regular(message) => Some(message),
            Self::Inaccessible(_) => None,
        }
    }

    #[must_use]
    pub fn chat(&self) -> &Chat {
        match self {
            Self::Regular(message) => &message.chat,
            Self::Inaccessible(message) => &message.chat,
        }
    }
}

impl crate::ChecklistTask {
    pub fn is_completed(&self) -> bool {
        self.completion_date.is_some_and(|date| date.timestamp() > 0)
    }
}

impl crate::MessageReactionUpdated {
    pub fn chat(&self) -> Option<&Chat> {
        self.actor.chat()
    }
    pub fn user(&self) -> Option<&crate::User> {
        self.actor.user()
    }
}

impl InputPollOption {
    #[must_use]
    pub fn text_parse_mode(self, mode: crate::ParseMode) -> Self {
        self.formatting(crate::InputPollOptionFormatting::TextParseMode(mode))
    }

    #[must_use]
    pub fn text_entities(self, entities: Vec<crate::MessageEntity>) -> Self {
        self.formatting(crate::InputPollOptionFormatting::TextEntities(entities))
    }
}

impl crate::ReactionType {
    #[must_use]
    pub fn emoji(&self) -> Option<&String> {
        if let Self::Emoji { emoji } = self {
            Some(emoji)
        } else {
            None
        }
    }

    #[must_use]
    pub fn custom_emoji_id(&self) -> Option<&crate::CustomEmojiId> {
        if let Self::CustomEmoji { custom_emoji_id } = self {
            Some(custom_emoji_id)
        } else {
            None
        }
    }
}

impl crate::Story {
    #[must_use]
    pub fn url(&self) -> Option<url::Url> {
        let username = self.chat.username()?;
        let mut url = url::Url::parse("tg://resolve").ok()?;
        url.query_pairs_mut()
            .append_pair("domain", username)
            .append_pair("story", &self.id.to_string());
        Some(url)
    }
}
