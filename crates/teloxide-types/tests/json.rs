use serde_json::{from_value, json, to_value};
use teloxide_types::{
    Birthdate, BusinessOpeningHours, LinkPreviewOptions, StarAmount, WriteAccessAllowed,
};

#[test]
fn nested_arrays_use_generated_records() {
    let json = json!({
        "time_zone_name": "Europe/Paris",
        "opening_hours": [{"opening_minute": 540, "closing_minute": 1020}]
    });
    let hours: BusinessOpeningHours = from_value(json.clone()).unwrap();
    let interval: &teloxide_types::BusinessOpeningHoursInterval = &hours.opening_hours[0];
    assert_eq!(interval.closing_minute, 1020);
    assert_eq!(to_value(hours).unwrap(), json);
}

#[test]
fn omits_absent_values_and_preserves_explicit_false() {
    let birthdate = Birthdate { day: 2, month: 8, year: None };
    assert_eq!(to_value(birthdate).unwrap(), json!({"day": 2, "month": 8}));

    let options: LinkPreviewOptions = from_value(json!({"is_disabled": false})).unwrap();
    assert_eq!(to_value(options).unwrap(), json!({}));

    let permission: WriteAccessAllowed = from_value(json!({"from_request": false})).unwrap();
    assert_eq!(permission.from_request, Some(false));
    assert_eq!(to_value(permission).unwrap(), json!({"from_request": false}));
}

#[test]
fn star_balances_keep_signed_units() {
    let amount = StarAmount { amount: -1, nanostar_amount: Some(-100) };
    assert_eq!(from_value::<StarAmount>(to_value(&amount).unwrap()).unwrap(), amount);
}

#[test]
fn gift_palettes_use_rgb_for_single_colors_and_array_elements() {
    use teloxide_types::{Rgb, UniqueGiftColors};

    let data = json!({
        "model_custom_emoji_id":"1", "symbol_custom_emoji_id":"2",
        "light_theme_main_color":0x112233, "light_theme_other_colors":[0xFFFFFF],
        "dark_theme_main_color":0x445566, "dark_theme_other_colors":[0, 0xAABBCC]
    });
    let palette: UniqueGiftColors = from_value(data.clone()).unwrap();
    assert_eq!(palette.light_theme_main_color, Rgb::from_u32(0x112233));
    assert_eq!(palette.dark_theme_other_colors[1], Rgb::from_u32(0xAABBCC));
    assert_eq!(to_value(palette).unwrap(), data);
}

#[test]
fn fixed_keyboard_flags_and_typed_stickers() {
    use teloxide_types::{ForceReply, InputFile, InputSticker, ReplyKeyboardRemove, StickerFormat};

    assert_eq!(to_value(ForceReply::new()).unwrap(), json!({"force_reply":true}));
    assert_eq!(to_value(ReplyKeyboardRemove::new()).unwrap(), json!({"remove_keyboard":true}));
    assert!(from_value::<ForceReply>(json!({"force_reply":false})).is_err());

    let sticker = InputSticker::new(
        InputFile::file_id("cached".into()),
        StickerFormat::Video,
        vec!["🎬".into()],
    );
    assert_eq!(
        to_value(sticker).unwrap(),
        json!({
            "sticker":"cached", "format":"video", "emoji_list":["🎬"]
        })
    );
}
