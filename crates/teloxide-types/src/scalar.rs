//! Teloxide's scalar conventions for fields that Telegram calls just
//! "Integer", "String" or "Boolean".
use chrono::{DateTime, Utc};
use derive_more::Display;
use serde::{Deserialize, Serialize};
use teloxide_core::types as core;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct True;

impl TryFrom<bool> for True {
    type Error = ();
    fn try_from(value: bool) -> Result<Self, ()> {
        value.then_some(Self).ok_or(())
    }
}

impl Serialize for True {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::try_from(bool::deserialize(d)?).map_err(|_| serde::de::Error::custom("expected true"))
    }
}

#[derive(Clone, Copy, Debug, Display, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[display("{_0}s")]
pub struct Seconds(u32);

impl Seconds {
    pub const fn from_seconds(seconds: u32) -> Self {
        Self(seconds)
    }
    pub const fn seconds(self) -> u32 {
        self.0
    }
    pub const fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(self.0 as u64)
    }
    pub fn chrono_duration(self) -> chrono::Duration {
        chrono::Duration::seconds(i64::from(self.0))
    }
}

impl From<core::Seconds> for Seconds {
    fn from(value: core::Seconds) -> Self {
        Self(value.seconds())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub enum UntilDate {
    Date(DateTime<Utc>),
    Forever,
}

impl TryFrom<i64> for UntilDate {
    type Error = &'static str;
    fn try_from(timestamp: i64) -> Result<Self, Self::Error> {
        if timestamp == 0 {
            return Ok(Self::Forever);
        }
        DateTime::from_timestamp(timestamp, 0).map(Self::Date).ok_or("invalid Unix timestamp")
    }
}

impl From<UntilDate> for i64 {
    fn from(value: UntilDate) -> Self {
        match value {
            UntilDate::Date(date) => date.timestamp(),
            UntilDate::Forever => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Display, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub enum LivePeriod {
    Timeframe(Seconds),
    Indefinite,
}

impl LivePeriod {
    pub fn timeframe(&self) -> Option<Seconds> {
        match self {
            Self::Timeframe(duration) => Some(*duration),
            Self::Indefinite => None,
        }
    }
    pub fn is_indefinite(&self) -> bool {
        matches!(self, Self::Indefinite)
    }
    pub fn from_u32(seconds: u32) -> Self {
        seconds.into()
    }
    pub fn from_seconds(seconds: Seconds) -> Self {
        seconds.into()
    }
}

impl From<Seconds> for LivePeriod {
    fn from(s: Seconds) -> Self {
        Self::Timeframe(s)
    }
}
impl From<u32> for LivePeriod {
    fn from(s: u32) -> Self {
        if s == i32::MAX as u32 {
            Self::Indefinite
        } else {
            Self::Timeframe(Seconds(s))
        }
    }
}
impl From<LivePeriod> for u32 {
    fn from(period: LivePeriod) -> Self {
        period.timeframe().map_or(i32::MAX as u32, Seconds::seconds)
    }
}
impl TryFrom<&LivePeriod> for Seconds {
    type Error = &'static str;
    fn try_from(value: &LivePeriod) -> Result<Self, Self::Error> {
        value.timeframe().ok_or("indefinite live period")
    }
}
impl TryFrom<LivePeriod> for Seconds {
    type Error = &'static str;
    fn try_from(value: LivePeriod) -> Result<Self, Self::Error> {
        (&value).try_into()
    }
}

#[derive(Clone, Copy, Debug, Display, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[display("{_0}%")]
#[serde(try_from = "u8")]
pub struct Percentage(u8);
impl Percentage {
    pub const fn from_u8(value: u8) -> Self {
        assert!(value <= 100);
        Self(value)
    }
    pub const fn value(self) -> u8 {
        self.0
    }
}
impl std::ops::Deref for Percentage {
    type Target = u8;
    fn deref(&self) -> &u8 {
        &self.0
    }
}
impl TryFrom<u8> for Percentage {
    type Error = &'static str;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        (value <= 100).then_some(Self(value)).ok_or("percentage exceeds 100")
    }
}

// Use core's channel packing and validation without exposing core types in
// the generated records.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<core::Rgb> for Rgb {
    fn from(color: core::Rgb) -> Self {
        Self { r: color.r, g: color.g, b: color.b }
    }
}

impl From<Rgb> for core::Rgb {
    fn from(color: Rgb) -> Self {
        Self { r: color.r, g: color.g, b: color.b }
    }
}

impl From<u32> for Rgb {
    fn from(value: u32) -> Self {
        Self::from_u32(value)
    }
}

impl From<Rgb> for u32 {
    fn from(color: Rgb) -> u32 {
        color.to_u32()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub struct Argb {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<core::Argb> for Argb {
    fn from(color: core::Argb) -> Self {
        Self { a: color.a, r: color.r, g: color.g, b: color.b }
    }
}

impl From<Argb> for core::Argb {
    fn from(color: Argb) -> Self {
        Self { a: color.a, r: color.r, g: color.g, b: color.b }
    }
}

impl From<u32> for Argb {
    fn from(value: u32) -> Self {
        Self::from_u32(value)
    }
}

impl From<Argb> for u32 {
    fn from(color: Argb) -> u32 {
        color.to_u32()
    }
}

impl Rgb {
    pub fn from_u32(value: u32) -> Self {
        core::Rgb::from_u32(value).into()
    }
    pub fn to_u32(self) -> u32 {
        core::Rgb::from(self).to_u32()
    }
}
impl Argb {
    pub fn from_u32(value: u32) -> Self {
        core::Argb::from_u32(value).into()
    }
    pub fn to_u32(self) -> u32 {
        core::Argb::from(self).to_u32()
    }
}

impl From<rgb::Argb<u8>> for Argb {
    fn from(c: rgb::Argb<u8>) -> Self {
        core::Argb::from(c).into()
    }
}

impl From<rgb::RGB8> for Rgb {
    fn from(c: rgb::RGB8) -> Self {
        core::Rgb::from(c).into()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum ParseMode {
    MarkdownV2,
    #[serde(rename = "HTML")]
    Html,
    Markdown,
}

#[allow(deprecated)]
impl From<core::ParseMode> for ParseMode {
    fn from(mode: core::ParseMode) -> Self {
        match mode {
            core::ParseMode::Html => Self::Html,
            core::ParseMode::MarkdownV2 => Self::MarkdownV2,
            core::ParseMode::Markdown => Self::Markdown,
        }
    }
}
impl std::str::FromStr for ParseMode {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        s.parse::<core::ParseMode>().map(Into::into)
    }
}
impl TryFrom<&str> for ParseMode {
    type Error = ();
    fn try_from(s: &str) -> Result<Self, ()> {
        s.parse()
    }
}
impl TryFrom<String> for ParseMode {
    type Error = ();
    fn try_from(s: String) -> Result<Self, ()> {
        s.parse()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum DiceEmoji {
    #[serde(rename = "🎲")]
    Dice,
    #[serde(rename = "🎯")]
    Darts,
    #[serde(rename = "🎳")]
    Bowling,
    #[serde(rename = "🏀")]
    Basketball,
    #[serde(rename = "⚽")]
    Football,
    #[serde(rename = "🎰")]
    SlotMachine,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatType {
    Sender,
    Private,
    Group,
    Supergroup,
    Channel,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PollType {
    Regular,
    Quiz,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskPoint {
    Forehead,
    Eyes,
    Mouth,
    Chin,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestedPostState {
    Pending,
    Approved,
    Declined,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UniqueGiftOrigin {
    Upgrade,
    Transfer,
    Resale,
    GiftedUpgrade,
    Offer,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestedPostRefundReason {
    PostDeleted,
    PaymentRefunded,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickerFormat {
    Static,
    Animated,
    Video,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "sticker_type")]
pub enum StickerType {
    Regular,
    Mask,
    CustomEmoji,
}

impl StickerType {
    pub fn is_regular(&self) -> bool {
        matches!(self, Self::Regular)
    }
    pub fn is_mask(&self) -> bool {
        matches!(self, Self::Mask)
    }
    pub fn is_custom_emoji(&self) -> bool {
        matches!(self, Self::CustomEmoji)
    }
}

impl StickerFormat {
    pub fn is_static(&self) -> bool {
        matches!(self, Self::Static)
    }
    pub fn is_animated(&self) -> bool {
        matches!(self, Self::Animated)
    }
    pub fn is_video(&self) -> bool {
        matches!(self, Self::Video)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct StickerFormatFlags {
    #[serde(default)]
    pub is_animated: bool,
    #[serde(default)]
    pub is_video: bool,
}

impl StickerFormatFlags {
    pub fn format(&self) -> StickerFormat {
        match (self.is_animated, self.is_video) {
            (false, false) => StickerFormat::Static,
            (true, false) => StickerFormat::Animated,
            (false, true) => StickerFormat::Video,
            (true, true) => panic!("a sticker cannot be both animated and video"),
        }
    }
}

/// ISO 3166-1 alpha-2 country code.
#[rustfmt::skip]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum CountryCode {
    AD, AE, AF, AG, AI, AL, AM, AO, AQ, AR, AS, AT, AU, AW, AX, AZ, BA, BB,
    BD, BE, BF, BG, BH, BI, BJ, BL, BM, BN, BO, BQ, BR, BS, BT, BV, BW, BY,
    BZ, CA, CC, CD, CF, CG, CH, CI, CK, CL, CM, CN, CO, CR, CU, CV, CW, CX,
    CY, CZ, DE, DJ, DK, DM, DO, DZ, EC, EE, EG, EH, ER, ES, ET, FI, FJ, FK,
    FM, FO, FR, GA, GB, GD, GE, GF, GG, GH, GI, GL, GM, GN, GP, GQ, GR, GS,
    GT, GU, GW, GY, HK, HM, HN, HR, HT, HU, ID, IE, IL, IM, IN, IO, IQ, IR,
    IS, IT, JE, JM, JO, JP, KE, KG, KH, KI, KM, KN, KP, KR, KW, KY, KZ, LA,
    LB, LC, LI, LK, LR, LS, LT, LU, LV, LY, MA, MC, MD, ME, MF, MG, MH, MK,
    ML, MM, MN, MO, MP, MQ, MR, MS, MT, MU, MV, MW, MX, MY, MZ, NA, NC, NE,
    NF, NG, NI, NL, NO, NP, NR, NU, NZ, OM, PA, PE, PF, PG, PH, PK, PL, PM,
    PN, PR, PS, PT, PW, PY, QA, RE, RO, RS, RU, RW, SA, SB, SC, SD, SE, SG,
    SH, SI, SJ, SK, SL, SM, SN, SO, SR, SS, ST, SV, SX, SY, SZ, TC, TD, TF,
    TG, TH, TJ, TK, TL, TM, TN, TO, TR, TT, TV, TW, TZ, UA, UG, UM, US, UY,
    UZ, VA, VC, VE, VG, VI, VN, VU, WF, WS, YE, YT, ZA, ZM, ZW,
}
