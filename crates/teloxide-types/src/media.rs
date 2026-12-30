//! Teloxide's view of fields grouped by the sticker and payment discriminators.
use std::ops::Deref;

use serde::{Deserialize, Serialize};

use crate::{
    AffiliateInfo, CustomEmojiId, File, Gift, MaskPosition, PaidMedia, PaidMediaPreview, PhotoSize,
    Seconds, Sticker, StickerFormat, StickerSet, StickerType, TransactionPartnerUser, Video,
};

impl Deref for StickerSet {
    type Target = StickerType;

    fn deref(&self) -> &Self::Target {
        &self.kind
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StickerKind {
    Regular {
        #[serde(skip_serializing_if = "Option::is_none")]
        premium_animation: Option<File>,
    },
    Mask {
        mask_position: MaskPosition,
    },
    CustomEmoji {
        custom_emoji_id: CustomEmojiId,
    },
}

impl Deref for Sticker {
    type Target = StickerKind;

    fn deref(&self) -> &Self::Target {
        &self.kind
    }
}

impl Sticker {
    #[must_use]
    pub fn format(&self) -> StickerFormat {
        self.flags.format()
    }

    #[must_use]
    pub fn is_static(&self) -> bool {
        self.format().is_static()
    }

    #[must_use]
    pub fn is_animated(&self) -> bool {
        self.format().is_animated()
    }

    #[must_use]
    pub fn is_video(&self) -> bool {
        self.format().is_video()
    }
}

impl StickerKind {
    #[must_use]
    pub fn type_(&self) -> StickerType {
        match self {
            Self::Regular { .. } => StickerType::Regular,
            Self::Mask { .. } => StickerType::Mask,
            Self::CustomEmoji { .. } => StickerType::CustomEmoji,
        }
    }

    #[must_use]
    pub fn is_regular(&self) -> bool {
        self.type_().is_regular()
    }

    #[must_use]
    pub fn is_mask(&self) -> bool {
        self.type_().is_mask()
    }

    #[must_use]
    pub fn is_custom_emoji(&self) -> bool {
        self.type_().is_custom_emoji()
    }

    #[must_use]
    pub fn premium_animation(&self) -> Option<&File> {
        match self {
            Self::Regular { premium_animation } => premium_animation.as_ref(),
            _ => None,
        }
    }

    #[must_use]
    pub fn mask_position(&self) -> Option<MaskPosition> {
        match self {
            Self::Mask { mask_position } => Some(*mask_position),
            _ => None,
        }
    }

    #[must_use]
    pub fn custom_emoji_id(&self) -> Option<&CustomEmojiId> {
        match self {
            Self::CustomEmoji { custom_emoji_id } => Some(custom_emoji_id),
            _ => None,
        }
    }
}

impl PaidMedia {
    pub fn preview(&self) -> Option<PaidMediaPreview> {
        match self {
            Self::Preview(preview) => Some(*preview),
            _ => None,
        }
    }

    pub fn photo(&self) -> Option<PhotoSize> {
        match self {
            Self::Photo(photo) => photo.photo.last().cloned(),
            _ => None,
        }
    }

    pub fn video(&self) -> Option<&Video> {
        match self {
            Self::Video(video) => Some(&video.video),
            _ => None,
        }
    }
}

impl Gift {
    pub fn is_limited(&self) -> bool {
        self.total_count.is_some()
    }

    pub fn limited_count(&self) -> Option<(u32, u32)> {
        self.remaining_count.zip(self.total_count)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "transaction_type", rename_all = "snake_case")]
// TransactionPartner::User already boxes this payload. Preserve the public
// GiftPurchase constructor without adding a second allocation.
#[allow(clippy::large_enum_variant)]
pub enum TransactionPartnerUserKind {
    InvoicePayment(TransactionPartnerUserInvoicePayment),
    PaidMediaPayment(TransactionPartnerUserPaidMediaPayment),
    GiftPurchase(TransactionPartnerUserGiftPurchase),
    PremiumPurchase(TransactionPartnerUserPremiumPurchase),
    BusinessAccountTransfer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransactionPartnerUserInvoicePayment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affiliate: Option<AffiliateInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice_payload: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_period: Option<Seconds>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransactionPartnerUserPaidMediaPayment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affiliate: Option<AffiliateInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid_media: Option<Vec<PaidMedia>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid_media_payload: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransactionPartnerUserGiftPurchase {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gift: Option<Gift>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransactionPartnerUserPremiumPurchase {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premium_subscription_duration: Option<u8>,
}

impl Deref for TransactionPartnerUser {
    type Target = TransactionPartnerUserKind;

    fn deref(&self) -> &Self::Target {
        &self.kind
    }
}

impl TransactionPartnerUserKind {
    pub fn gift_purchase(&self) -> Option<TransactionPartnerUserGiftPurchase> {
        match self {
            Self::GiftPurchase(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub fn invoice_payment(&self) -> Option<TransactionPartnerUserInvoicePayment> {
        match self {
            Self::InvoicePayment(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub fn paid_media_payment(&self) -> Option<TransactionPartnerUserPaidMediaPayment> {
        match self {
            Self::PaidMediaPayment(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub fn premium_purchase(&self) -> Option<TransactionPartnerUserPremiumPurchase> {
        match self {
            Self::PremiumPurchase(value) => Some(value.clone()),
            _ => None,
        }
    }
}
