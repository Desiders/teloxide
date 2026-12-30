//! Infer integer widths from the value ranges in Bot API descriptions.
use std::sync::LazyLock;

use regex::Regex;

use super::TypeKind::{self, Integer};

const WIDTHS: &[(&str, i128, i128)] = &[
    ("u8", 0, u8::MAX as i128),
    ("u16", 0, u16::MAX as i128),
    ("u32", 0, u32::MAX as i128),
    ("u64", 0, u64::MAX as i128),
    ("i8", i8::MIN as i128, i8::MAX as i128),
    ("i16", i16::MIN as i128, i16::MAX as i128),
    ("i32", i32::MIN as i128, i32::MAX as i128),
    ("i64", i64::MIN as i128, i64::MAX as i128),
];

/// Keep the public width of an existing field as long as it covers all
/// documented alternatives. New fields use the narrowest suitable width.
pub(super) fn infer(description: &str, array: bool, previous: Option<&str>) -> Option<TypeKind> {
    let old = WIDTHS.iter().copied().find(|&(ty, _, _)| Some(ty) == previous);
    let Some((min, max)) = bounds(description, array) else {
        return old.map(|(ty, _, _)| Integer(ty));
    };
    old.into_iter()
        .chain(WIDTHS.iter().copied())
        .find(|&(_, low, high)| low <= min && max <= high)
        .map(|(ty, _, _)| Integer(ty))
}

fn bounds(description: &str, array: bool) -> Option<(i128, i128)> {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(-?[0-9]+)(?:\s*[-–]\s*|\s+(?:to|and)\s+)(-?[0-9]+)").unwrap()
    });
    // For arrays, only an explicit per-element constraint can narrow the
    // element type. Other ranges such as "a list of 1-100 IDs" bound length.
    let text = if array { description.split_once("each ")?.1 } else { description };
    let mut result: Option<(i128, i128)> = None;
    for caps in RANGE.captures_iter(text) {
        let before = &text[..caps.get(1)?.start()];
        let after = &text[caps.get(2)?.end()..];
        // Ignore numbers inside dates, fractions, and expressions such as
        // "0 - 7 * 24 * 60".
        if before.ends_with(['.', '/', '-'])
            || after.trim_start().starts_with(['*', '/', '+', '-'])
            || after.strip_prefix('.').is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
        {
            continue;
        }
        let (min, max) = (caps[1].parse().ok()?, caps[2].parse().ok()?);
        if min > max {
            continue;
        }
        result = Some(match result {
            Some((lo, hi)) => (lo.min(min), hi.max(max)),
            None => (min, max),
        });
    }
    result
}
