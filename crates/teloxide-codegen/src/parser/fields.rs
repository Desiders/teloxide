//! One schema-to-Rust mapping for both request arguments and data objects.
//! Teloxide's scalar wrappers and narrower integer widths live here.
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
        // Telegram documents nested uploads as String with attach:// semantics.
        if (types == ["String"] && self.description.contains("attach://"))
            || (types.iter().any(|ty| ty == "InputFile")
                && types.iter().all(|ty| matches!(ty.as_str(), "InputFile" | "String")))
        {
            return Ok(InputFile);
        }
        let raw = match types {
            [one] => one.as_str(),
            [a, b]
                if matches!(key, "chat_id" | "from_chat_id")
                    && ((a == "Integer" && b == "String") || (a == "String" && b == "Integer")) =>
            {
                return Ok(Scalar("Recipient"))
            }
            _ if key == "reply_markup" && !types.is_empty() => {
                return Ok(Telegram("ReplyMarkup".into()))
            }
            _ if (owner, key) == ("InputRichMessageMedia", "media") && !types.is_empty() => {
                return Ok(Telegram("InputRichMedia".into()))
            }
            _ if (owner, key) == ("sendMediaGroup", "media")
                && !types.is_empty()
                && types.iter().all(|ty| ty.starts_with("Array of InputMedia")) =>
            {
                return Ok(Array(Box::new(Telegram("InputMedia".into()))))
            }
            _ => return Err(format!("unsupported argument types {types:?}")),
        };

        Ok(match raw {
            // These payloads accepted an inline keyboard already wrapped in
            // ReplyMarkup. Keep that builder API even though Telegram accepts
            // only the inline variant here.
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
            "Integer" => integer(owner, key, method),
            "String" => string(owner, key, method),
            "Boolean"
                if matches!(
                    (owner, key),
                    ("ForceReply", "force_reply")
                        | ("ReplyKeyboardRemove", "remove_keyboard")
                        | ("BotFullInfo", "is_bot")
                ) =>
            {
                Scalar("True")
            }
            "Array of Integer" => Array(Box::new(match key {
                "message_ids" => Scalar("MessageId"),
                "colors" if owner == "BackgroundFillFreeformGradient" => Scalar("Rgb"),
                "added_user_ids" => Scalar("UserId"),
                "marked_as_done_task_ids" | "marked_as_not_done_task_ids" => {
                    Scalar("ChecklistTaskId")
                }
                "suggested_tip_amounts" => Integer("u32"),
                "correct_option_ids" | "option_ids" => Integer("u8"),
                _ => Integer("i64"),
            })),
            "Array of String" if key == "custom_emoji_ids" => {
                Array(Box::new(Scalar("CustomEmojiId")))
            }
            "Array of String" if (owner, key) == ("Giveaway", "country_codes") => {
                Array(Box::new(Scalar("CountryCode")))
            }
            "Array of String" if key == "allowed_updates" => {
                Array(Box::new(Telegram("AllowedUpdate".into())))
            }
            "Chat" if owner == "ChatFullInfo" && key == "personal_chat" => {
                Boxed(Box::new(Telegram(raw.into())))
            }
            "MaybeInaccessibleMessage" if owner == "Message" => {
                Boxed(Box::new(Telegram(raw.into())))
            }
            // Recursion through a Vec already has indirection. A direct reference
            // to the containing record must be boxed, including future records.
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
        })
    }
}

fn integer(owner: &str, key: &str, method: bool) -> TypeKind {
    match (owner, key) {
        ("BusinessConnection", "user_chat_id") => Scalar("UserId"),
        (
            "ChatInviteLink",
            "member_limit"
            | "pending_join_request_count"
            | "subscription_period"
            | "subscription_price",
        )
        | ("RefundedPayment", "total_amount")
        | ("ProximityAlertTriggered", "distance") => Integer("u32"),
        ("ReactionCount", "total_count") => Integer("u64"),
        ("Dice", "value") => Integer("u8"),
        ("StoryAreaTypeWeather", "background_color") => Scalar("Argb"),
        ("BackgroundFillSolid", "color")
        | ("BackgroundFillGradient", "top_color" | "bottom_color")
        | (
            "UniqueGiftBackdropColors",
            "center_color" | "edge_color" | "symbol_color" | "text_color",
        ) => Scalar("Rgb"),
        ("MessageAutoDeleteTimerChanged", "message_auto_delete_time") => Scalar("Seconds"),
        ("KeyboardButtonRequestUsers", "max_quantity") => Integer("u8"),
        ("ChatMemberMember" | "ChatMemberRestricted" | "ChatMemberBanned", "until_date") => {
            Scalar("UntilDate")
        }
        ("ChatFullInfo", "accent_color_id" | "profile_accent_color_id" | "max_reaction_count") => {
            Integer("u8")
        }
        ("ChatFullInfo", "slow_mode_delay" | "message_auto_delete_time")
        | ("PaidMediaPreview", "duration") => Scalar("Seconds"),
        ("ChatFullInfo", "unrestrict_boost_count") | ("Sticker", "width" | "height") => {
            Integer("u16")
        }
        ("Gift", "total_count" | "remaining_count" | "star_count" | "upgrade_star_count")
        | ("PaidMediaInfo", "star_count") => Integer("u32"),
        ("Poll", "open_period")
        | ("ResponseParameters", "retry_after")
        | ("Animation" | "Audio" | "Video" | "VideoNote" | "Voice", "duration") => {
            Scalar("Seconds")
        }
        ("BackgroundTypePattern", "intensity")
        | ("BackgroundTypeFill" | "BackgroundTypeWallpaper", "dark_theme_dimming") => {
            Scalar("Percentage")
        }
        ("BackgroundFillGradient", "rotation_angle")
        | ("GiveawayWinners", "additional_chat_count") => Integer("u16"),
        ("Giveaway" | "GiveawayWinners", "premium_subscription_month_count") => Integer("u8"),
        ("GameHighScore", "position" | "score")
        | ("PreCheckoutQuery" | "SuccessfulPayment", "total_amount")
        | ("TextQuote", "position")
        | ("WebhookInfo", "pending_update_count" | "max_connections")
        | ("StarTransaction", "amount" | "nanostar_amount")
        | ("SuggestedPostPaid", "amount")
        | ("TransactionPartnerTelegramApi", "request_count")
        | ("TransactionPartnerAffiliateProgram", "commission_per_mille")
        | ("OwnedGifts" | "UserProfilePhotos", "total_count")
        | ("UniqueGiftBackdrop" | "UniqueGiftModel" | "UniqueGiftSymbol", "rarity_per_mille")
        | (
            "Giveaway" | "GiveawayCompleted" | "GiveawayWinners",
            "winner_count" | "unclaimed_prize_count",
        )
        | (
            _,
            "convert_star_count"
            | "prepaid_upgrade_star_count"
            | "transfer_star_count"
            | "prize_star_count",
        ) if !method => Integer("u32"),
        ("UniqueGift", "number") => Integer("u64"),
        ("Poll", "total_voter_count") | ("PollOption", "voter_count") => Integer("u32"),
        (_, "date" | "unix_time") => DateTime,
        _ if key.ends_with("_date") => DateTime,
        (_, "message_id" | "giveaway_message_id") => Scalar("MessageId"),
        ("User" | "BotFullInfo", "id") | (_, "user_id" | "receiver_user_id") => Scalar("UserId"),
        ("ChatFullInfo", "linked_chat_id") => Integer("i64"),
        ("Chat" | "ChatFullInfo", "id")
        | (
            _,
            "chat_id"
            | "from_chat_id"
            | "actor_chat_id"
            | "sender_chat_id"
            | "new_owner_chat_id"
            | "migrate_from_chat_id"
            | "migrate_to_chat_id"
            | "linked_chat_id"
            | "user_chat_id",
        ) => Scalar("ChatId"),
        (_, "message_thread_id") => Scalar("ThreadId"),
        (_, "topic_id" | "direct_messages_topic_id") => Telegram("TopicId".into()),
        (_, "request_id") => Scalar("RequestId"),
        ("Story", "id") | (_, "story_id" | "from_story_id") => Scalar("StoryId"),
        ("ChecklistTask" | "InputChecklistTask", "id")
        | (_, "checklist_task_id" | "reply_to_checklist_task_id") => Scalar("ChecklistTaskId"),
        (_, "start_timestamp" | "video_start_timestamp") | ("InputPaidMediaVideo", "duration") => {
            Scalar("Seconds")
        }
        (_, "subscription_period" | "active_period") if method => Scalar("Seconds"),
        (_, "live_period") => Scalar("LivePeriod"),
        (_, "icon_color") => Scalar("Rgb"),
        ("getUpdates", "offset") | ("StarAmount", "amount" | "nanostar_amount") => Integer("i32"),
        ("Birthdate", "day" | "month") | (_, "limit" | "max_connections" | "month_count") => {
            Integer("u8")
        }
        ("LabeledPrice", "amount")
        | (
            _,
            "proximity_alert_radius"
            | "photo_size"
            | "photo_width"
            | "photo_height"
            | "max_tip_amount",
        ) => Integer("u32"),
        _ if owner.starts_with("InlineQueryResult") && key.ends_with("_duration") => {
            Scalar("Seconds")
        }
        _ if owner.starts_with("InlineQueryResult")
            && (key.ends_with("_width") || key.ends_with("_height")) =>
        {
            Integer("u32")
        }
        ("Message", "sender_boost_count") => Integer("u16"),
        ("Message", "paid_star_count") => Integer("u32"),
        ("BusinessOpeningHoursInterval", "opening_minute" | "closing_minute")
        | ("ChatBoostAdded", "boost_count")
        | ("InputMediaVideo" | "InputMediaAnimation" | "InputPaidMediaVideo", "width" | "height")
        | ("InputMediaVideo" | "InputMediaAnimation" | "InputMediaAudio", "duration")
        | (_, "heading") => Integer("u16"),
        ("Birthdate", "year")
        | ("DirectMessagePriceChanged", "direct_message_star_count")
        | ("Invoice", "total_amount")
        | ("PaidMessagePriceChanged", "paid_message_star_count")
        | (_, "width" | "height" | "duration" | "length" | "quote_position" | "open_period") => {
            Integer("u32")
        }
        (
            _,
            "offset" | "timeout" | "member_limit" | "subscription_price" | "cache_time"
            | "star_count" | "position",
        ) if method => Integer("u32"),
        (_, "file_size" | "score") => Integer("u64"),
        _ => Integer("i64"),
    }
}

fn string(owner: &str, key: &str, method: bool) -> TypeKind {
    match (owner, key) {
        ("MaskPosition", "point") => Scalar("MaskPoint"),
        ("WebAppInfo", "url") => Url,
        ("BusinessConnection", "id") | (_, "business_connection_id") => {
            Scalar("BusinessConnectionId")
        }
        ("CallbackQuery", "id") | (_, "callback_query_id") => Scalar("CallbackQueryId"),
        ("Gift", "id") | (_, "gift_id") => Scalar("GiftId"),
        ("Poll", "id") | (_, "poll_id") => Scalar("PollId"),
        ("InlineQuery", "id") | (_, "inline_query_id") => Scalar("InlineQueryId"),
        ("PreCheckoutQuery", "id") | (_, "pre_checkout_query_id") => Scalar("PreCheckoutQueryId"),
        ("ShippingQuery", "id") | (_, "shipping_query_id") => Scalar("ShippingQueryId"),
        ("StarTransaction", "id") | (_, "telegram_payment_charge_id") => {
            Scalar("TelegramTransactionId")
        }
        (_, "owned_gift_id") => Scalar("OwnedGiftId"),
        (_, "media_group_id") => Scalar("MediaGroupId"),
        (_, "effect_id" | "message_effect_id") => Scalar("EffectId"),
        (_, "boost_id") => Scalar("BoostId"),
        _ if key.ends_with("custom_emoji_id") => Scalar("CustomEmojiId"),
        _ if key.ends_with("file_id") => Scalar("FileId"),
        _ if key.ends_with("file_unique_id") => Scalar("FileUniqueId"),
        ("ReplyParameters", "quote_parse_mode") => String,
        _ if key.ends_with("parse_mode") => Scalar("ParseMode"),
        ("Poll" | "sendPoll", "type") => Scalar("PollType"),
        ("InputSticker", "format") => Scalar("StickerFormat"),
        (_, "sticker_format" | "format") if method => Scalar("StickerFormat"),
        (_, "sticker_type") if method || owner == "StickerSet" => Scalar("StickerType"),
        ("ShippingAddress" | "LocationAddress", "country_code") => Scalar("CountryCode"),
        ("SuggestedPostInfo", "state") => Scalar("SuggestedPostState"),
        ("SuggestedPostRefunded", "reason") => Scalar("SuggestedPostRefundReason"),
        ("UniqueGiftInfo", "origin") => Scalar("UniqueGiftOrigin"),
        ("WebhookInfo", "url") => WebhookUrl,
        ("WebhookInfo", "ip_address") => IpAddr,
        ("Dice" | "sendDice", "emoji") => Scalar("DiceEmoji"),
        ("sendChatAction", "action") => Telegram("ChatAction".into()),
        ("InlineQuery", "chat_type") => Scalar("ChatType"),
        (
            "Animation"
            | "Audio"
            | "Document"
            | "Video"
            | "Voice"
            | "InlineQueryResultVideo"
            | "InlineQueryResultDocument",
            "mime_type",
        ) => Mime,
        _ if (owner.starts_with("InlineQueryResult") || owner.ends_with("MessageContent"))
            && (key == "url" || key.ends_with("_url")) =>
        {
            Url
        }
        (
            "LoginUrl"
            | "MessageEntity"
            | "InlineKeyboardButton"
            | "RichMessageButton"
            | "RevenueWithdrawalStateSucceeded"
            | "StoryAreaTypeLink"
            | "answerCallbackQuery"
            | "setWebhook",
            "url",
        )
        | ("sendInvoice", "photo_url") => Url,
        _ => String,
    }
}
