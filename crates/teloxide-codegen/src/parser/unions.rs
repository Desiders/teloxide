//! Resolve subtype names and discriminators.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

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
    // Normalize inline alternatives before parsing fields. Share one enum
    // across methods even if Telegram lists the alternatives in a different order.
    pub(super) fn compose_unions(&mut self) -> Result<(), String> {
        let declared = self
            .types
            .values()
            .filter(|ty| !ty.subtypes.is_empty())
            .map(|ty| (ty.name.clone(), ty.subtypes.iter().cloned().collect::<BTreeSet<_>>()))
            .collect::<Vec<_>>();
        let mut unions = BTreeMap::<String, RawType>::new();
        let fields = self
            .types
            .values_mut()
            .flat_map(|ty| &mut ty.fields)
            .chain(self.methods.values_mut().flat_map(|method| &mut method.fields));
        for field in fields.filter(|f| f.types.len() > 1) {
            let first = &field.types[0];
            let prefix = &first[..first.len() - first.trim_start_matches("Array of ").len()];
            let Some(choices) = field
                .types
                .iter()
                .map(|ty| {
                    ty.strip_prefix(prefix)
                        .filter(|item| !item.starts_with("Array of "))
                        .map(str::to_owned)
                })
                .collect::<Option<Vec<_>>>()
            else {
                return Err(format!("{} has alternatives with different array depths", field.name));
            };
            // Pairs of primitives and file references have scalar representations.
            if choices.iter().any(|ty| {
                matches!(ty.as_str(), "String" | "Integer" | "Float" | "Boolean" | "InputFile")
            }) {
                continue;
            }
            let alternatives = choices.iter().cloned().collect::<BTreeSet<_>>();
            let existing = declared.iter().find(|(_, set)| *set == alternatives).or_else(|| {
                declared.iter().find(|(name, set)| {
                    // Albums accept a subset of InputMedia. Keep the enum
                    // when all elements are members of the named family.
                    !prefix.is_empty()
                        && alternatives.is_subset(set)
                        && choices.iter().all(|ty| ty.starts_with(name))
                })
            });
            let name = if let Some((name, _)) = existing {
                name.clone()
            } else {
                let (name, doc) = match field.name.as_str() {
                    "reply_markup" => {
                        ("ReplyMarkup".into(), "Keyboard choices accepted by reply_markup.")
                    }
                    "media" if choices.iter().all(|ty| ty.starts_with("InputMedia")) => {
                        ("InputRichMedia".into(), "Media attached to a rich message.")
                    }
                    _ => (field.name.to_upper_camel_case(), field.description.as_str()),
                };
                let union = unions.entry(name.clone()).or_insert_with(|| RawType {
                    name: name.clone(),
                    description: vec![doc.to_owned()],
                    subtypes: choices,
                    ..RawType::default()
                });
                if union.subtypes.iter().cloned().collect::<BTreeSet<_>>() != alternatives {
                    return Err(format!("{} has inconsistent alternatives", field.name));
                }
                name
            };
            field.types = vec![format!("{prefix}{name}")];
        }
        for (name, union) in unions {
            if self.types.insert(name.clone(), union).is_some() {
                return Err(format!("schema already declares synthetic type {name}"));
            }
        }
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
