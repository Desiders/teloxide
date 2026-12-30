//! Shared rendering rules. The parser has already resolved the Bot API's
//! strings and field alternatives into typed nodes.
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote, ToTokens};

use crate::{Field, NormalizedSchema, TypeKind};

impl NormalizedSchema {
    pub(crate) fn comparisons<'a>(
        &self,
        members: impl Iterator<Item = &'a TypeKind>,
    ) -> TokenStream {
        let mut partial_only = false;
        for kind in members {
            if let Some(name) = kind.reference() {
                if self.contains_files.contains(name) {
                    return quote!();
                }
                partial_only |= self.partial_only.contains(name);
            } else {
                partial_only |= kind.is_float();
            }
        }
        if partial_only {
            quote!(PartialEq,)
        } else {
            quote!(PartialEq, Eq, Hash,)
        }
    }
}

impl ToTokens for TypeKind {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        use TypeKind::*;
        tokens.extend(match self {
            String => quote!(String),
            Integer(name) => {
                let name = format_ident!("{name}");
                quote!(#name)
            }
            Float => quote!(f64),
            Boolean => quote!(bool),
            Url => quote!(url::Url),
            WebhookUrl => quote!(Option<url::Url>),
            IpAddr => quote!(std::net::IpAddr),
            Mime => quote!(mime::Mime),
            DateTime => quote!(chrono::DateTime<chrono::Utc>),
            InputFile => quote!(crate::types::InputFile),
            Telegram(name) => {
                let name = format_ident!("{name}");
                quote!(crate::types::#name)
            }
            Scalar(name) => {
                let name = format_ident!("{name}");
                quote!(crate::types::#name)
            }
            Array(inner) => quote!(Vec<#inner>),
            Boxed(inner) => quote!(Box<#inner>),
        });
    }
}

pub(crate) fn argument_bound(kind: &TypeKind) -> Option<TokenStream> {
    match kind {
        TypeKind::Array(inner) => Some(quote!(IntoIterator<Item = #inner>)),
        TypeKind::String
        | TypeKind::DateTime
        | TypeKind::Scalar("Recipient" | "ChatId" | "TargetMessage") => Some(quote!(Into<#kind>)),
        TypeKind::Telegram(name)
            if matches!(name.as_str(), "ReplyMarkup" | "ChatAction" | "TopicId") =>
        {
            Some(quote!(Into<#kind>))
        }
        _ => None,
    }
}

/// The generic bound, if any, and the expression that initializes the field.
pub(crate) fn argument(field: &Field, name: &Ident) -> (Option<TokenStream>, TokenStream) {
    let kind = &field.kind;
    let Some(bound) = argument_bound(kind) else { return (None, quote!(#name)) };
    let value = match kind {
        TypeKind::Array(_) => quote!(#name.into_iter().collect()),
        _ => quote!(#name.into()),
    };
    (Some(bound), value)
}

pub(crate) fn method_attrs(field: &Field) -> TokenStream {
    if field.flatten {
        return quote!(#[serde(flatten)]);
    }
    if field.kind == TypeKind::Scalar("StickerType") {
        return quote!(#[serde(serialize_with = "crate::serialize_sticker_type")]);
    }
    wire_attrs(&field.kind, !field.required, true)
}

// Keep the scalar representation through any number of array levels.
// InputFile already serializes as an attachment, file ID or URL. Only
// incoming records need to turn a remote reference back into an InputFile.
pub(crate) fn wire_attrs(kind: &TypeKind, optional: bool, method: bool) -> TokenStream {
    let mut scalar = kind;
    let mut depth = 0;
    while let TypeKind::Array(inner) = scalar {
        depth += 1;
        scalar = inner;
    }
    let adapter = match scalar {
        TypeKind::Scalar("MessageId") => "crate::types::MessageId",
        TypeKind::Mime => "serde_with::DisplayFromStr",
        TypeKind::InputFile if !method => "crate::wire::RemoteFile",
        TypeKind::DateTime if depth == 0 => return timestamp(!optional),
        TypeKind::DateTime => "serde_with::TimestampSeconds",
        _ => return quote!(),
    };
    let mut shape = format!("{}{adapter}{}", "Vec<".repeat(depth), ">".repeat(depth));
    if optional {
        shape = format!("Option<{shape}>");
    }
    let path = format!("serde_with::As::<{shape}>");
    if *scalar == TypeKind::InputFile {
        let path = format!("{path}::deserialize");
        quote!(#[serde(deserialize_with = #path)])
    } else {
        quote!(#[serde(with = #path)])
    }
}

pub(crate) fn timestamp(required: bool) -> TokenStream {
    if required {
        quote!(#[serde(with = "chrono::serde::ts_seconds")])
    } else {
        quote!(#[serde(with = "chrono::serde::ts_seconds_option")])
    }
}

impl crate::Object {
    pub fn docs(&self) -> TokenStream {
        docs(&self.description.join("\n\n"))
    }
}

impl Field {
    pub fn docs(&self) -> TokenStream {
        docs(&self.description)
    }
}

pub(crate) fn docs(text: &str) -> TokenStream {
    let text = markdown(text);
    let lines =
        text.lines().map(|line| if line.is_empty() { String::new() } else { format!(" {line}") });
    quote!(#(#[doc = #lines])*)
}

// Telegram descriptions are plain text. An HTML tag or URL template is
// an example for the reader, while an ordinary URL should be clickable.
pub(crate) fn markdown(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for part in text.split_inclusive(char::is_whitespace) {
        let word = part.trim_start_matches(['(', '"']);
        let token = word.trim_end().trim_end_matches(['.', ',', ';', ')', '"']);
        let (open, close) = if token.contains('<') && token.contains('>') {
            ('`', '`')
        } else if token.starts_with("https://") || token.starts_with("http://") {
            ('<', '>')
        } else {
            output.push_str(part);
            continue;
        };
        output.push_str(&part[..part.len() - word.len()]);
        output.push(open);
        output.push_str(token);
        output.push(close);
        output.push_str(&word[token.len()..]);
    }
    // After rustfmt wraps a sentence an inline hyphen can start a Markdown list.
    output.replace(" - ", r" \- ")
}

#[test]
fn rustdoc_distinguishes_links_from_telegram_markup() {
    assert_eq!(markdown("- First - second"), r"- First \- second");
    assert_eq!(
        markdown("Use <pre> or <code>.\nSee (https://telegram.org), https://t.me/<bot_username>."),
        "Use `<pre>` or `<code>`.\nSee (<https://telegram.org>), `https://t.me/<bot_username>`."
    );
}
