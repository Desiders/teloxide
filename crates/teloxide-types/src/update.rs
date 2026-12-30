//! Conversions from the narrower teloxide-core enums. New Bot API events
//! can extend the generated AllowedUpdate without a matching variant in core.
use teloxide_core::types as core;

use crate::AllowedUpdate;

/// The activity displayed to the recipient of `sendChatAction`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatAction {
    Typing,
    UploadPhoto,
    RecordVideo,
    UploadVideo,
    RecordVoice,
    UploadVoice,
    UploadDocument,
    ChooseSticker,
    FindLocation,
    RecordVideoNote,
    UploadVideoNote,
}

impl From<core::AllowedUpdate> for AllowedUpdate {
    fn from(value: core::AllowedUpdate) -> Self {
        match value {
            core::AllowedUpdate::Message => Self::Message,
            core::AllowedUpdate::EditedMessage => Self::EditedMessage,
            core::AllowedUpdate::ChannelPost => Self::ChannelPost,
            core::AllowedUpdate::EditedChannelPost => Self::EditedChannelPost,
            core::AllowedUpdate::BusinessConnection => Self::BusinessConnection,
            core::AllowedUpdate::BusinessMessage => Self::BusinessMessage,
            core::AllowedUpdate::EditedBusinessMessage => Self::EditedBusinessMessage,
            core::AllowedUpdate::DeletedBusinessMessages => Self::DeletedBusinessMessages,
            core::AllowedUpdate::MessageReaction => Self::MessageReaction,
            core::AllowedUpdate::MessageReactionCount => Self::MessageReactionCount,
            core::AllowedUpdate::InlineQuery => Self::InlineQuery,
            core::AllowedUpdate::ChosenInlineResult => Self::ChosenInlineResult,
            core::AllowedUpdate::CallbackQuery => Self::CallbackQuery,
            core::AllowedUpdate::ShippingQuery => Self::ShippingQuery,
            core::AllowedUpdate::PreCheckoutQuery => Self::PreCheckoutQuery,
            core::AllowedUpdate::PurchasedPaidMedia => Self::PurchasedPaidMedia,
            core::AllowedUpdate::Poll => Self::Poll,
            core::AllowedUpdate::PollAnswer => Self::PollAnswer,
            core::AllowedUpdate::MyChatMember => Self::MyChatMember,
            core::AllowedUpdate::ChatMember => Self::ChatMember,
            core::AllowedUpdate::ChatJoinRequest => Self::ChatJoinRequest,
            core::AllowedUpdate::ChatBoost => Self::ChatBoost,
            core::AllowedUpdate::RemovedChatBoost => Self::RemovedChatBoost,
        }
    }
}

impl From<core::ChatAction> for ChatAction {
    fn from(value: core::ChatAction) -> Self {
        match value {
            core::ChatAction::Typing => Self::Typing,
            core::ChatAction::UploadPhoto => Self::UploadPhoto,
            core::ChatAction::RecordVideo => Self::RecordVideo,
            core::ChatAction::UploadVideo => Self::UploadVideo,
            core::ChatAction::RecordVoice => Self::RecordVoice,
            core::ChatAction::UploadVoice => Self::UploadVoice,
            core::ChatAction::UploadDocument => Self::UploadDocument,
            core::ChatAction::FindLocation => Self::FindLocation,
            core::ChatAction::RecordVideoNote => Self::RecordVideoNote,
            core::ChatAction::UploadVideoNote => Self::UploadVideoNote,
        }
    }
}

impl crate::ChatBoostSource {
    /// The user who provided this boost, if known.
    #[must_use]
    pub fn user(&self) -> Option<&crate::User> {
        match self {
            Self::Premium(source) => Some(&source.user),
            Self::GiftCode(source) => Some(&source.user),
            Self::Giveaway(source) => source.user.as_ref(),
        }
    }
}
