//! Resolve subtype names and discriminators before either emitter sees them.
use std::{cmp::Reverse, collections::BTreeSet};

use heck::ToUpperCamelCase;

use super::{Field, NormalizedSchema, Object, RawType, Schema, TypeKind};
use crate::ident;

#[derive(Clone, Debug)]
pub(crate) struct Tag {
    pub key: String,
    pub value: String,
}

#[derive(Debug)]
pub(crate) struct Variant {
    pub name: String,
    pub kind: TypeKind,
    pub discriminator: VariantKind,
    pub upload: bool,
}

#[derive(Debug)]
pub(crate) enum VariantKind {
    Tagged(Tag, Option<String>),
    Unit(String),
    Untagged,
    PlainText,
    Array,
    Field(String),
}

impl RawType {
    // Limit tag detection to fixed values. Descriptions such as "must be
    // one of ..." describe ordinary fields, not discriminators.
    fn discriminator(&self) -> Option<(&str, &str)> {
        self.fields.iter().find_map(|field| {
            if !field.required
                || field.types != ["String"]
                || !matches!(field.name.as_str(), "type" | "source" | "status")
            {
                return None;
            }
            let rule = field.description.rsplit([',', ';']).next()?.trim().trim_end_matches('.');
            let (prefix, value) = rule.rsplit_once(' ')?;
            if !prefix.eq_ignore_ascii_case("always") && !prefix.eq_ignore_ascii_case("must be") {
                return None;
            }
            let value = value.trim_matches(['"', '“', '”', '`']);
            (!value.is_empty() && value.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
                .then_some((field.name.as_str(), value))
        })
    }

    pub(super) fn tag(&self) -> Option<Tag> {
        self.discriminator().map(|(key, value)| Tag { key: key.into(), value: value.into() })
    }
}

impl Schema {
    // These unions occur inline in Telegram's fields. Give them names once,
    // just like ordinary schema types, and share their constructors and uploads.
    pub(super) fn compose_unions(&mut self) -> Result<(), String> {
        let markup = self
            .methods
            .values()
            .flat_map(|m| &m.fields)
            .filter(|f| f.name == "reply_markup" && f.types.len() > 1);
        let mut choices: Option<Vec<String>> = None;
        for field in markup {
            if let Some(previous) = &choices {
                if previous.iter().collect::<BTreeSet<_>>()
                    != field.types.iter().collect::<BTreeSet<_>>()
                {
                    return Err("reply_markup has inconsistent alternatives across methods".into());
                }
            } else {
                choices = Some(field.types.clone());
            }
        }
        if let Some(choices) = choices {
            self.add_union("ReplyMarkup", "Keyboard choices accepted by reply_markup.", choices)?;
        }
        if let Some(field) = self
            .types
            .get("InputRichMessageMedia")
            .and_then(|ty| ty.fields.iter().find(|f| f.name == "media" && f.types.len() > 1))
        {
            self.add_union(
                "InputRichMedia",
                "Media attached to a rich message.",
                field.types.clone(),
            )?;
        }
        Ok(())
    }

    fn add_union(&mut self, name: &str, doc: &str, subtypes: Vec<String>) -> Result<(), String> {
        if self.types.contains_key(name) {
            return Err(format!("schema already declares synthetic type {name}"));
        }
        self.types.insert(
            name.into(),
            RawType {
                name: name.into(),
                description: vec![doc.into()],
                subtypes,
                ..RawType::default()
            },
        );
        Ok(())
    }

    pub(super) fn variants(&self, object: &RawType) -> Result<Vec<Variant>, String> {
        let parent = object.name.as_str();
        let mut variants = vec![];
        let mut names = BTreeSet::new();
        let mut tags = BTreeSet::new();
        for raw in &object.subtypes {
            self.check_reference(raw, parent)?;
            let mut kind = TypeKind::parse(raw);
            let (name, discriminator) = match &kind {
                TypeKind::String => ("String", VariantKind::PlainText),
                TypeKind::Array(inner) if inner.reference() == Some(parent) => {
                    ("Array", VariantKind::Array)
                }
                TypeKind::Telegram(name) => {
                    let child = &self.types[name];
                    let variant = variant_name(parent, raw);
                    let rule = match child.tag() {
                        Some(tag) => {
                            // Inline results can share the same type tag with a cached result.
                            let cache = (parent == "InlineQueryResult")
                                .then(|| {
                                    child
                                        .fields
                                        .iter()
                                        .find(|f| f.required && f.name.ends_with("_file_id"))
                                        .map(|f| f.name.clone())
                                })
                                .flatten();
                            if !tags.insert((tag.key.clone(), tag.value.clone(), cache.clone())) {
                                return Err(format!(
                                    "{parent}: duplicate discriminator {}={} for {raw}",
                                    tag.key, tag.value
                                ));
                            }
                            if matches!(parent, "RevenueWithdrawalState" | "TransactionPartner")
                                && tag.key == "type"
                                && child.fields.len() == 1
                            {
                                VariantKind::Unit(tag.value)
                            } else {
                                VariantKind::Tagged(tag, cache)
                            }
                        }
                        None if matches!(
                            parent,
                            "InputMessageContent" | "MaybeInaccessibleMessage" | "ReplyMarkup"
                        ) =>
                        {
                            VariantKind::Untagged
                        }
                        None => return Err(format!("{parent}: missing discriminator for {raw}")),
                    };
                    (variant, rule)
                }
                _ => return Err(format!("{parent}: unsupported subtype {raw}")),
            };
            ident(name)?;
            if !names.insert(name) {
                return Err(format!("{parent}: duplicate variant {name}"));
            }
            if matches!(kind, TypeKind::Telegram(_))
                && (parent == "RichText"
                    || parent == "OwnedGift"
                    || matches!(
                        raw.as_str(),
                        "InputPaidMediaVideo"
                            | "PaidMediaVideo"
                            | "TransactionPartnerUser"
                            | "TransactionPartnerChat"
                    )
                    || (parent == "MaybeInaccessibleMessage" && raw == "Message"))
            {
                kind = TypeKind::Boxed(Box::new(kind));
            }
            variants.push(Variant { name: name.into(), kind, discriminator, upload: false });
        }
        // Prefer a venue over a location, and a cached result over its URL
        // alternative. InaccessibleMessage validates that its date is zero.
        match parent {
            "InputMessageContent" => variants.sort_by_key(|v| {
                Reverse(
                    self.types[v.kind.reference().unwrap()]
                        .fields
                        .iter()
                        .filter(|f| f.required)
                        .count(),
                )
            }),
            "MaybeInaccessibleMessage" => variants.sort_by_key(|v| v.name != "Inaccessible"),
            "InlineQueryResult" => variants
                .sort_by_key(|v| !matches!(v.discriminator, VariantKind::Tagged(_, Some(_)))),
            _ => {}
        }
        Ok(variants)
    }
}

fn variant_name<'a>(parent: &str, child: &'a str) -> &'a str {
    match (parent, child) {
        ("MaybeInaccessibleMessage", "InaccessibleMessage") => "Inaccessible",
        ("MaybeInaccessibleMessage", "Message") => "Regular",
        ("ReplyMarkup", "InlineKeyboardMarkup") => "InlineKeyboard",
        ("ReplyMarkup", "ReplyKeyboardMarkup") => "Keyboard",
        ("ReplyMarkup", "ReplyKeyboardRemove") => "KeyboardRemove",
        ("InputMessageContent", _) => child
            .strip_prefix("Input")
            .and_then(|s| s.strip_suffix("MessageContent"))
            .unwrap_or(child),
        ("InputPollMedia" | "InputPollOptionMedia" | "InputRichMedia", _) => {
            child.strip_prefix("InputMedia").unwrap_or(child)
        }
        _ => child.strip_prefix(parent).unwrap_or(child),
    }
}

impl NormalizedSchema {
    // Unlike a tagged subtype, these choices use the field name as the tag.
    pub(super) fn split_content(&mut self) -> Result<(), String> {
        for (owner, key, suffix, required, alternatives) in [
            ("InputRichMessage", "content", "Kind", true, &["html", "markdown", "blocks"][..]),
            ("PollMedia", "kind", "Kind", false, &[]),
            ("ExternalReplyInfo", "kind", "Kind", true, &[]),
            (
                "InputPollOption",
                "formatting",
                "Formatting",
                false,
                &["text_parse_mode", "text_entities"],
            ),
        ] {
            let Some(object) = self.types.get_mut(owner) else { continue };
            let name = format!("{owner}{suffix}");
            let reply = owner == "ExternalReplyInfo";
            let (mut choices, rest): (Vec<_>, _) =
                std::mem::take(&mut object.fields).into_iter().partition(|field| {
                    if reply {
                        !matches!(
                            field.name.as_str(),
                            "origin"
                                | "chat"
                                | "message_id"
                                | "link_preview_options"
                                | "has_media_spoiler"
                        )
                    } else {
                        alternatives.is_empty() || alternatives.contains(&field.name.as_str())
                    }
                });
            if reply {
                // A reply may include the same legacy media keys as Message.
                choices.sort_by_key(|field| super::message::fallback(&field.name).is_none());
            }
            object.fields = rest;
            object.fields.insert(
                if reply { object.fields.len() } else { 0 },
                Field {
                    name: key.into(),
                    required,
                    flatten: true,
                    kind: TypeKind::Telegram(name.clone()),
                    description: "Content of the message or poll.".into(),
                    upload: false,
                },
            );
            let variants = choices
                .into_iter()
                .map(|field| Variant {
                    name: field.name.to_upper_camel_case(),
                    kind: field.kind,
                    upload: false,
                    discriminator: VariantKind::Field(field.name),
                })
                .collect::<Vec<_>>();
            if variants.is_empty()
                || variants.len() < alternatives.len()
                || self.types.contains_key(&name)
            {
                return Err(format!("invalid content union for {owner}"));
            }
            let description = vec![format!("Alternative values for `{owner}.{key}`.")];
            self.types
                .insert(name.clone(), Object { name, description, variants, ..Object::default() });
        }
        Ok(())
    }
}

impl NormalizedSchema {
    // Core represents these wire fields together. Keep the other fields of
    // each object schema-driven, including future additions.
    pub(super) fn group_fields(&mut self) -> Result<(), String> {
        for (owner, key, ty, members) in [
            ("PollAnswer", "voter", "MaybeAnonymousUser", &["user", "voter_chat"][..]),
            ("MessageReactionUpdated", "actor", "MaybeAnonymousUser", &["user", "actor_chat"]),
            ("Sticker", "flags", "StickerFormatFlags", &["is_animated", "is_video"]),
            (
                "Sticker",
                "kind",
                "StickerKind",
                &["type", "premium_animation", "mask_position", "custom_emoji_id"],
            ),
            (
                "TransactionPartnerUser",
                "kind",
                "TransactionPartnerUserKind",
                &[
                    "transaction_type",
                    "affiliate",
                    "invoice_payload",
                    "subscription_period",
                    "paid_media",
                    "paid_media_payload",
                    "gift",
                    "premium_subscription_duration",
                ],
            ),
        ] {
            let Some(object) = self.types.get_mut(owner) else { continue };
            for member in members {
                if !object.fields.iter().any(|f| f.name == *member) {
                    return Err(format!("{owner}.{member} is missing, review the {ty} mapping"));
                }
            }
            object.fields.retain(|f| !members.contains(&f.name.as_str()));
            object.fields.push(Field {
                name: key.into(),
                required: true,
                flatten: true,
                kind: TypeKind::Telegram(ty.into()),
                description: format!("The {key} of this object."),
                upload: false,
            });
        }
        Ok(())
    }
}
