//! One schema-to-Rust mapping for both request arguments and data objects.
//! Teloxide's scalar wrappers and narrower integer widths live here.
use heck::ToSnakeCase;

use super::RawField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TypeKind {
    String,
    Integer(&'static str),
    Float,
    Boolean,
    DateTime,
    Url,
    WebhookUrl,
    IpAddr,
    Mime,
    InputFile,
    Scalar(&'static str),
    Telegram(std::string::String),
    Array(Box<Self>),
    Boxed(Box<Self>),
}

use TypeKind::*;

impl TypeKind {
    pub fn is_float(&self) -> bool {
        match self {
            Float => true,
            Array(inner) | Boxed(inner) => inner.is_float(),
            _ => false,
        }
    }

    pub fn reference(&self) -> Option<&str> {
        match self {
            InputFile => Some("InputFile"),
            Telegram(name) => Some(name),
            Boxed(inner) | Array(inner) => inner.reference(),
            _ => None,
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "Integer" => Integer("i64"),
            "Float" => Float,
            "Boolean" => Boolean,
            "String" => String,
            "InputFile" => InputFile,
            _ => match raw.strip_prefix("Array of ") {
                Some(item) => Array(Box::new(Self::parse(item))),
                None => Telegram(raw.into()),
            },
        }
    }
}

impl RawField {
    pub(super) fn identify_field_type(
        &self,
        owner: &str,
        method: bool,
    ) -> Result<TypeKind, std::string::String> {
        let key = self.name.as_str();
        let types = self.types.as_slice();
        match types {
            [raw] => {
                let previous = crate::compat::field(owner, &self.name)?;
                Ok(self.single_type(raw, owner, method, false, previous))
            }
            [a, b] if pair(a, b, "InputFile", "String") => Ok(InputFile),
            [a, b] if pair(a, b, "Integer", "String") && named(key, "chat_id") => {
                Ok(Scalar("Recipient"))
            }
            [] => Err("missing field type".into()),
            _ => Err(format!("unsupported argument types {types:?}")),
        }
    }

    fn single_type(
        &self,
        raw: &str,
        owner: &str,
        method: bool,
        array: bool,
        previous: Option<&'static str>,
    ) -> TypeKind {
        if let Some(item) = raw.strip_prefix("Array of ") {
            return Array(Box::new(self.single_type(item, owner, method, true, previous)));
        }
        let name = self.name.as_str();
        // A record's id and references to it share a wrapper. Apply the same
        // rule to plural fields, including nested arrays of identifiers.
        let id;
        let key = if name == "id" {
            id = format!("{}_id", owner.to_snake_case());
            id.as_str()
        } else if array {
            name.strip_suffix('s').unwrap_or(name)
        } else {
            name
        };

        let description = self.description.trim().trim_end_matches('.');
        match raw {
            "String" if self.description.contains("attach://") => InputFile,
            "String" => string(owner, key, previous),
            "Integer" => integer(key, description, array, previous),
            "Boolean"
                if self.required
                    && !array
                    && (matches!(key, "force_reply" | "remove_keyboard")
                        || description.eq_ignore_ascii_case("always true")) =>
            {
                Scalar("True")
            }
            // Vec already provides indirection for recursive element types.
            _ if array => TypeKind::parse(raw),
            "InlineKeyboardMarkup" if previous == Some("ReplyMarkup") => {
                Telegram("ReplyMarkup".into())
            }
            "Chat" if owner == "ChatFullInfo" && key == "personal_chat" => {
                Boxed(Box::new(Telegram(raw.into())))
            }
            "MaybeInaccessibleMessage" if owner == "Message" => {
                Boxed(Box::new(Telegram(raw.into())))
            }
            ty if !method
                && owner != "Update"
                && (ty == owner
                    || matches!(ty, "Message" | "PollMedia")
                    || (ty == "UniqueGift"
                        && matches!(owner, "TonNft" | "ChatShareThemeUniqueGift"))) =>
            {
                Boxed(Box::new(Telegram(ty.into())))
            }
            _ => TypeKind::parse(raw),
        }
    }
}

fn pair(a: &str, b: &str, left: &str, right: &str) -> bool {
    (a == left && b == right) || (a == right && b == left)
}

// Match complete snake_case components: profile_id is not a file_id.
fn named(key: &str, suffix: &str) -> bool {
    key.strip_suffix(suffix).is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('_'))
}

pub(crate) const INTEGER_IDS: &[(&str, &str)] = &[
    ("ChatId", "i64"),
    ("UserId", "u64"),
    ("StoryId", "u64"),
    ("RequestId", "i32"),
    ("ChecklistTaskId", "i32"),
    ("UpdateId", "u32"),
];

// A prefixed reference may match several wrappers, e.g. OwnedGiftId
// and GiftId. Prefer the longest complete snake_case suffix.
fn id_suffix(key: &str, ids: impl Iterator<Item = &'static str>) -> Option<TypeKind> {
    ids.filter(|id| named(key, &id.to_snake_case())).max_by_key(|id| id.len()).map(Scalar)
}

fn integer_id(key: &str) -> Option<TypeKind> {
    match key {
        "ephemeral_message_id" => None,
        _ if named(key, "message_thread_id") => Some(Scalar("ThreadId")),
        _ if named(key, "topic_id") => Some(Telegram("TopicId".into())),
        _ if named(key, "option_id") => Some(Integer("u8")),
        _ => id_suffix(key, INTEGER_IDS.iter().map(|&(name, _)| name).chain(["MessageId"])),
    }
}

fn integer(key: &str, description: &str, array: bool, previous: Option<&'static str>) -> TypeKind {
    let text = description.to_ascii_lowercase();
    // Wrappers carry semantics that a range alone cannot express.
    if let Some(wrapper) = previous {
        if INTEGER_IDS.iter().any(|&(name, _)| name == wrapper)
            || matches!(wrapper, "UntilDate" | "Percentage" | "Seconds")
        {
            return Scalar(wrapper);
        }
    }
    if key.ends_with("_id") && previous != Some("i64") {
        if let Some(id) = integer_id(key) {
            return id;
        }
    }
    if text.contains("argb") {
        return Scalar("Argb");
    }
    if (text.contains("rgb") && !text.contains("rgba")) || key == "icon_color" {
        return Scalar("Rgb");
    }
    if named(key, "date") || text.contains("unix timestamp") || text.contains("unix time") {
        return DateTime;
    }
    if key == "live_period" {
        return Scalar("LivePeriod");
    }

    if let Some(ty) = super::integer::infer(&text, array, previous) {
        return ty;
    }
    if text.contains("in seconds")
        || text.contains("number of seconds")
        || named(key, "duration")
        || named(key, "start_timestamp")
    {
        return Scalar("Seconds");
    }
    if ["width", "height", "length", "position", "count", "offset"]
        .iter()
        .any(|suffix| named(key, suffix))
    {
        return Integer("u32");
    }
    Integer("i64")
}

// A single list drives both wrapper generation and field recognition.
pub(crate) const STRING_IDS: &[&str] = &[
    "BoostId",
    "BusinessConnectionId",
    "CallbackQueryId",
    "CustomEmojiId",
    "EffectId",
    "FileId",
    "FileUniqueId",
    "GiftId",
    "InlineQueryId",
    "MediaGroupId",
    "OwnedGiftId",
    "PollId",
    "PreCheckoutQueryId",
    "ShippingQueryId",
    "TelegramTransactionId",
];

fn string(owner: &str, key: &str, previous: Option<&'static str>) -> TypeKind {
    match previous {
        Some("String") => return String,
        // Polls also accept non-ISO country codes for anonymous numbers.
        Some("CountryCode") => return Scalar("CountryCode"),
        Some(
            wrapper @ ("MaskPoint"
            | "SuggestedPostState"
            | "SuggestedPostRefundReason"
            | "UniqueGiftOrigin"),
        ) => return Scalar(wrapper),
        _ => {}
    }
    match (owner, key) {
        ("WebhookInfo", "url") => WebhookUrl,
        (_, "star_transaction_id" | "telegram_payment_charge_id") => {
            Scalar("TelegramTransactionId")
        }
        _ if key.ends_with("_id") => id_suffix(key, STRING_IDS.iter().copied()).unwrap_or(String),
        _ if named(key, "parse_mode") => Scalar("ParseMode"),
        _ if named(key, "url") => Url,
        (_, "mime_type") => Mime,
        (_, "ip_address") => IpAddr,
        (_, "allowed_update") => Telegram("AllowedUpdate".into()),
        (_, "chat_type") => Scalar("ChatType"),
        (_, "sticker_format") => Scalar("StickerFormat"),
        (_, "format") if owner.contains("Sticker") => Scalar("StickerFormat"),
        (_, "sticker_type") => Scalar("StickerType"),
        (_, "type") if owner.ends_with("Poll") => Scalar("PollType"),
        (_, "emoji") if owner.ends_with("Dice") => Scalar("DiceEmoji"),
        (_, "action") if owner.ends_with("ChatAction") => Telegram("ChatAction".into()),
        _ => String,
    }
}
