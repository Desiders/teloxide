//! Map Telegram's flat Chat and ChatFullInfo records to teloxide's nested
//! private, public and public-kind records. New common fields remain visible
//! on the outer record.
use std::collections::BTreeSet;

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{compat, ident, parser::Tag, NormalizedSchema, Object, TypeKind};

// Only read an explicit list like "for private chats, supergroups and
// channels". A field can mention another chat without belonging to it.
fn chat_kinds(description: &str) -> BTreeSet<&'static str> {
    let mut kinds = BTreeSet::new();
    for list in description.to_ascii_lowercase().split("for ").skip(1) {
        for word in list.split_whitespace() {
            let kind = match word.trim_end_matches([',', ';', '.']) {
                "private" => "private",
                "group" | "groups" => "group",
                "supergroup" | "supergroups" => "supergroup",
                "channel" | "channels" => "channel",
                "chat" | "chats" | "and" | "or" => continue,
                _ => break,
            };
            kinds.insert(kind);
        }
    }
    kinds
}

pub(super) fn generate(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let full = object.name == "ChatFullInfo";
    let name = ident(&object.name)?;
    let kind = format_ident!("{name}Kind");
    let public = format_ident!("{name}Public");
    let private = format_ident!("{name}Private");
    let prefix = if full { "ChatFullInfoPublic" } else { "PublicChat" };
    let public_kind = format_ident!("{prefix}Kind");
    let channel = format_ident!("{prefix}Channel");
    let group = format_ident!("{prefix}Group");
    let supergroup = format_ident!("{prefix}Supergroup");
    let docs = object.docs();
    if !object.fields.iter().any(|f| f.name == "type" && f.required && f.kind == TypeKind::String) {
        return Err(format!("{name}.type must be a required string"));
    }

    let record = |name: &proc_macro2::Ident| Object {
        name: name.to_string(),
        href: object.href.clone(),
        ..Default::default()
    };
    let mut envelope = TokenStream::new();
    let mut common = TokenStream::new();
    let mut direct = record(&private);
    direct.tag = Some(Tag { key: "type".into(), value: "private".into() });
    let mut channels = record(&channel);
    let mut groups = record(&group);
    let mut supergroups = record(&supergroup);
    let outer = compat::record(&object.name)?;
    let shared = compat::record(&public.to_string())?;
    let mut variants = [
        ("private", &mut direct),
        ("group", &mut groups),
        ("supergroup", &mut supergroups),
        ("channel", &mut channels),
    ];
    for field in &object.fields {
        let key = field.name.as_str();
        match key {
            "type" => continue,
            "kind" => return Err(format!("{name}.kind conflicts with {kind}")),
            _ => {}
        }
        let mut kinds = BTreeSet::new();
        if !field.required && !outer.contains_key(key) {
            kinds = chat_kinds(&field.description);
            for (tag, variant) in &variants {
                if compat::record(&variant.name)?.contains_key(key) {
                    kinds.insert(*tag);
                }
            }
            // PublicChatKind::Group is a unit variant. Preserve it by storing
            // group fields on the enclosing ChatPublic record.
            if !full && kinds.contains("group") {
                kinds.extend(["supergroup", "channel"]);
            }
        }
        let all_public = kinds.len() + 1 == variants.len() && !kinds.contains("private");
        if shared.contains_key(key) || all_public {
            common.extend(super::Member::new(&object.name, field)?.declaration);
        } else if kinds.is_empty() || kinds.len() == variants.len() {
            if key == "accent_color_id" && field.required {
                envelope.extend(quote!(#[serde(default)]));
            }
            envelope.extend(super::Member::new(&object.name, field)?.declaration);
        } else {
            for (tag, variant) in &mut variants {
                if kinds.contains(*tag) {
                    variant.fields.push(field.clone());
                }
            }
        }
    }

    // The full records use indirection for their larger variants. A brief
    // group has no extra fields and is represented by a unit variant.
    let boxed = |ty: &proc_macro2::Ident| if full { quote!(Box<#ty>) } else { quote!(#ty) };
    let public_ty = boxed(&public);
    let private_ty = boxed(&private);
    let supergroup_ty = boxed(&supergroup);
    let group_ty = full.then(|| quote!((#group)));
    let group_pat = full.then(|| quote!((_)));
    let eq = (!full).then(|| quote!(Eq, Hash,));
    let derives =
        quote!(#[derive(Clone, Debug, #eq PartialEq, serde::Serialize, serde::Deserialize)]);
    let direct = super::record(&direct, schema)?;
    let channels = super::record(&channels, schema)?;
    let groups = full.then(|| super::record(&groups, schema)).transpose()?;
    let supergroups = super::record(&supergroups, schema)?;
    Ok(quote! {
        #docs
        #derives
        pub struct #name {
            #envelope
            #[serde(flatten)]
            pub kind: #kind,
        }

        #derives
        #[serde(untagged)]
        pub enum #kind {
            Public(#public_ty),
            Private(#private_ty),
        }

        #derives
        pub struct #public {
            #common
            #[serde(flatten)]
            pub kind: #public_kind,
        }

        #derives
        #[serde(tag = "type", rename_all = "snake_case")]
        pub enum #public_kind {
            Channel(#channel),
            Group #group_ty,
            Supergroup(#supergroup_ty),
        }

        #direct
        #channels
        #groups
        #supergroups

        impl #name {
            pub(crate) fn public(&self) -> Option<&#public> {
                match &self.kind {
                    #kind::Public(chat) => Some(chat),
                    #kind::Private(_) => None,
                }
            }

            pub(crate) fn private(&self) -> Option<&#private> {
                match &self.kind {
                    #kind::Private(chat) => Some(chat),
                    #kind::Public(_) => None,
                }
            }

            #[must_use]
            pub fn is_private(&self) -> bool {
                self.private().is_some()
            }

            #[must_use]
            pub fn is_group(&self) -> bool {
                self.public().is_some_and(|chat| matches!(chat.kind, #public_kind::Group #group_pat))
            }

            #[must_use]
            pub fn is_supergroup(&self) -> bool {
                self.public().is_some_and(|chat| matches!(chat.kind, #public_kind::Supergroup(_)))
            }

            #[must_use]
            pub fn is_channel(&self) -> bool {
                self.public().is_some_and(|chat| matches!(chat.kind, #public_kind::Channel(_)))
            }

            #[must_use]
            pub fn is_chat(&self) -> bool {
                !self.is_channel()
            }

            #[must_use]
            pub fn title(&self) -> Option<&str> {
                self.public()?.title.as_deref()
            }

            #[must_use]
            pub fn username(&self) -> Option<&str> {
                match &self.kind {
                    #kind::Private(chat) => chat.username.as_deref(),
                    #kind::Public(chat) => match &chat.kind {
                        #public_kind::Channel(channel) => channel.username.as_deref(),
                        #public_kind::Supergroup(group) => group.username.as_deref(),
                        #public_kind::Group #group_pat => None,
                    },
                }
            }

            #[must_use]
            pub fn first_name(&self) -> Option<&str> {
                self.private()?.first_name.as_deref()
            }

            #[must_use]
            pub fn last_name(&self) -> Option<&str> {
                self.private()?.last_name.as_deref()
            }
        }
    })
}
