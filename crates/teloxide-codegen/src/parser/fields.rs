//! One schema-to-Rust mapping for both request arguments and data objects.
//! Teloxide's scalar wrappers and narrower integer widths live here.
use heck::{ToSnakeCase, ToUpperCamelCase};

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
            [raw] => Ok(self.single_type(raw, owner, method, false)),
            [a, b] if pair(a, b, "InputFile", "String") => Ok(InputFile),
            [a, b] if pair(a, b, "Integer", "String") && named(key, "chat_id") => {
                Ok(Scalar("Recipient"))
            }
            [] => Err("missing field type".into()),
            _ => Err(format!("unsupported argument types {types:?}")),
        }
    }

    fn single_type(&self, raw: &str, owner: &str, method: bool, array: bool) -> TypeKind {
        if let Some(inner) = raw.strip_prefix("Array of ") {
            return Array(Box::new(self.single_type(inner, owner, method, true)));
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
            "String" => string(owner, key, method),
            "Integer" => integer(owner, key, method, description, array),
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
            // These payloads accepted an inline keyboard already wrapped in ReplyMarkup.
            "InlineKeyboardMarkup"
                if method
                    && key == "reply_markup"
                    && matches!(
                        owner,
                        "sendGame"
                            | "sendChecklist"
                            | "editMessageChecklist"
                            | "editMessageLiveLocation"
                            | "stopMessageLiveLocation"
                    ) =>
            {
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

fn integer(owner: &str, key: &str, method: bool, description: &str, array: bool) -> TypeKind {
    match (owner, key) {
        // Compatibility exceptions where teloxide uses different Rust types
        // for the same Telegram field on different objects.
        ("BusinessConnection", "user_chat_id") => Scalar("UserId"),
        ("ChatFullInfo", "linked_chat_id" | "paid_message_star_count")
        | ("UserProfileAudios", "total_count")
        | (
            "Gift",
            "personal_total_count" | "personal_remaining_count" | "unique_gift_variant_count",
        )
        | ("TransactionPartnerUser", "subscription_period" | "premium_subscription_duration") => {
            Integer("i64")
        }
        ("GiftBackground" | "UniqueGiftColors", _) if named(key, "color") => Integer("i64"),
        ("ChatInviteLink", "subscription_period")
        | ("WebhookInfo", "max_connections")
        | ("GameHighScore", "score")
        | ("LivePhoto" | "VideoChatEnded" | "InputMediaVoiceNote", "duration") => Integer("u32"),
        ("ReactionCount", "total_count") | ("UniqueGift", "number") => Integer("u64"),
        (
            "Sticker" | "InputMediaVideo" | "InputMediaAnimation" | "InputPaidMediaVideo",
            "width" | "height",
        )
        | ("InputMediaVideo" | "InputMediaAnimation" | "InputMediaAudio", "duration") => {
            Integer("u16")
        }
        ("getUpdates", "offset") | ("StarAmount", "amount" | "nanostar_amount") => Integer("i32"),
        ("StarTransaction", "amount" | "nanostar_amount")
        | ("SuggestedPostPaid" | "LabeledPrice", "amount")
        | ("TransactionPartnerAffiliateProgram", "commission_per_mille") => Integer("u32"),
        ("Dice", "value") | ("Birthdate", "day" | "month") => Integer("u8"),
        ("Birthdate", "year") => Integer("u32"),
        (_, "until_date") if owner.starts_with("ChatMember") => Scalar("UntilDate"),

        _ if named(key, "task_id") && owner.starts_with("Checklist") => Scalar("ChecklistTaskId"),
        _ => match key {
            "ephemeral_message_id" => Integer("i64"),
            _ if named(key, "message_id") => Scalar("MessageId"),
            _ if key == "bot_full_info_id" || named(key, "user_id") => Scalar("UserId"),
            _ if key == "chat_full_info_id" || named(key, "chat_id") => Scalar("ChatId"),
            _ if named(key, "message_thread_id") => Scalar("ThreadId"),
            _ if named(key, "topic_id") => Telegram("TopicId".into()),
            _ if named(key, "story_id") => Scalar("StoryId"),
            _ if named(key, "checklist_task_id") => Scalar("ChecklistTaskId"),
            _ if named(key, "option_id") => Integer("u8"),
            "request_id" => Scalar("RequestId"),

            _ if named(key, "date") || key == "unix_time" => DateTime,
            "live_period" => Scalar("LivePeriod"),
            "duration" | "open_period" | "offset" if method => Integer("u32"),
            "slow_mode_delay"
            | "message_auto_delete_time"
            | "retry_after"
            | "open_period"
            | "active_period"
            | "subscription_period" => Scalar("Seconds"),
            _ if named(key, "start_timestamp") || named(key, "duration") => Scalar("Seconds"),
            "timeout" | "cache_time" => Integer("u32"),

            "icon_color" => Scalar("Rgb"),
            "intensity" | "dark_theme_dimming" => Scalar("Percentage"),
            _ if named(key, "accent_color_id") || named(key, "month_count") => Integer("u8"),
            "limit" | "max_connections" | "max_quantity" | "max_reaction_count" => Integer("u8"),
            _ if named(key, "boost_count") => Integer("u16"),
            "additional_chat_count"
            | "rotation_angle"
            | "opening_minute"
            | "closing_minute"
            | "heading" => Integer("u16"),
            _ if ["width", "height", "position", "count"]
                .iter()
                .any(|suffix| named(key, suffix)) =>
            {
                Integer("u32")
            }
            "length"
            | "distance"
            | "proximity_alert_radius"
            | "photo_size"
            | "total_amount"
            | "max_tip_amount"
            | "suggested_tip_amount"
            | "subscription_price"
            | "member_limit"
            | "rarity_per_mille" => Integer("u32"),
            "file_size" | "score" => Integer("u64"),
            _ => described_integer(description, array),
        },
    }
}

fn described_integer(description: &str, array: bool) -> TypeKind {
    let text = description.to_ascii_lowercase();
    if text.contains("argb") {
        Scalar("Argb")
    } else if text.contains("rgb") && !text.contains("rgba") {
        Scalar("Rgb")
    } else if text.contains("unix timestamp") || text.contains("unix time") {
        DateTime
    } else if text.contains("in seconds") || text.contains("number of seconds") {
        Scalar("Seconds")
    } else if array {
        // Bounds on an array describe its length, not individual elements.
        Integer("i64")
    } else {
        bounded_integer(&text).unwrap_or(Integer("i64"))
    }
}

// Infer a width only for a single explicit range. A second range, an
// arithmetic expression or additional conditions leave the default intact.
fn bounded_integer(text: &str) -> Option<TypeKind> {
    let (min, max) = match (text.split_once("between "), text.split_once("from ")) {
        (Some((_, range)), None) => range.split_once(" and ")?,
        (None, Some((_, range))) => range.split_once(" to ")?,
        _ => return None,
    };
    let (min, max) = (min.parse::<i64>().ok()?, max.parse::<i64>().ok()?);
    if min > max {
        return None;
    }
    let fits = |lo: i64, hi: i64| min >= lo && max <= hi;
    Some(Integer(if fits(0, u8::MAX.into()) {
        "u8"
    } else if fits(0, u16::MAX.into()) {
        "u16"
    } else if fits(0, u32::MAX.into()) {
        "u32"
    } else if fits(i8::MIN.into(), i8::MAX.into()) {
        "i8"
    } else if fits(i16::MIN.into(), i16::MAX.into()) {
        "i16"
    } else if fits(i32::MIN.into(), i32::MAX.into()) {
        "i32"
    } else {
        "i64"
    }))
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

fn string(owner: &str, key: &str, method: bool) -> TypeKind {
    match (owner, key) {
        ("WebhookInfo", "url") => WebhookUrl,
        ("Link" | "LinkPreviewOptions" | "InputMediaLink" | "RichTextUrl", "url")
        | ("createInvoiceLink", "photo_url")
        | ("sendChatJoinRequestWebApp", "web_app_url")
        | ("ReplyParameters", "quote_parse_mode")
        | ("LivePhoto", "mime_type")
        | ("Poll" | "sendPoll", "country_code")
        | ("WidgetQuery", "chat_type") => String,

        (_, "star_transaction_id" | "telegram_payment_charge_id") => {
            Scalar("TelegramTransactionId")
        }
        (_, "message_effect_id") => Scalar("EffectId"),
        _ if named(key, "custom_emoji_id") => Scalar("CustomEmojiId"),
        _ if named(key, "file_id") => Scalar("FileId"),
        _ if named(key, "file_unique_id") => Scalar("FileUniqueId"),
        _ if key.ends_with("_id") => {
            let name = key.to_upper_camel_case();
            STRING_IDS.iter().copied().find(|&id| id == name).map_or(String, Scalar)
        }
        _ if named(key, "parse_mode") => Scalar("ParseMode"),
        _ if named(key, "url") => Url,
        (_, "mime_type") => Mime,
        (_, "ip_address") if !method => IpAddr,
        (_, "country_code") => Scalar("CountryCode"),
        (_, "allowed_update") => Telegram("AllowedUpdate".into()),
        (_, "chat_type") => Scalar("ChatType"),
        (_, "sticker_format") => Scalar("StickerFormat"),
        (_, "format") if owner.contains("Sticker") => Scalar("StickerFormat"),
        (_, "sticker_type") => Scalar("StickerType"),
        (_, "type") if owner.ends_with("Poll") => Scalar("PollType"),
        (_, "emoji") if owner.ends_with("Dice") => Scalar("DiceEmoji"),
        (_, "action") if owner.ends_with("ChatAction") => Telegram("ChatAction".into()),
        ("MaskPosition", "point") => Scalar("MaskPoint"),
        ("SuggestedPostInfo", "state") => Scalar("SuggestedPostState"),
        ("SuggestedPostRefunded", "reason") => Scalar("SuggestedPostRefundReason"),
        ("UniqueGiftInfo", "origin") => Scalar("UniqueGiftOrigin"),
        _ => String,
    }
}
