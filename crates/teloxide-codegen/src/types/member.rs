//! Chat members share a user across every status. Keep Telegram's standalone
//! subtype records and present the union using teloxide's user + kind layout.
use std::collections::BTreeMap;

use heck::ToSnakeCase;
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

use crate::{ident, Field, Object, TypeKind};

pub(super) fn generate(
    object: &Object,
    types: &BTreeMap<String, Object>,
) -> Result<TokenStream, String> {
    let docs = object.docs();
    let mut payloads = TokenStream::new();
    let mut kinds = TokenStream::new();
    let mut statuses = TokenStream::new();
    let mut predicates = TokenStream::new();
    let mut status_arms = TokenStream::new();
    let mut checks = TokenStream::new();

    for variant in &object.variants {
        let TypeKind::Telegram(name) = &variant.kind else {
            return Err("ChatMember subtype must be a named record".into());
        };
        let record = &types[name];
        let tag = record
            .tag
            .as_ref()
            .filter(|tag| tag.key == "status")
            .ok_or_else(|| format!("{name} has no status discriminator"))?;
        let wire = &tag.value;
        let kind = ident(&variant.name)?;
        let full = ident(name)?;
        let predicate = format_ident!("is_{}", variant.name.to_snake_case());
        let mut fields = TokenStream::new();
        let mut init = TokenStream::new();
        for field in &record.fields {
            if matches!(field.name.as_str(), "status" | "user") {
                continue;
            }
            let member = super::Member::new(name, field)?;
            let id = member.id;
            fields.extend(member.declaration);
            init.extend(quote!(#id: value.#id,));
            if variant.name == "Administrator" && field.name.starts_with("can_") {
                // A bot cannot edit the owner, who otherwise has every right.
                let owner = field.name != "can_be_edited";
                let restricted = types
                    .get("ChatMemberRestricted")
                    .is_some_and(|ty| ty.fields.iter().any(|f| f.name == field.name))
                    .then(|| quote!(Self::Restricted(user) => user.#id,));
                checks.extend(quote! {
                    #[must_use]
                    pub fn #id(&self) -> bool {
                        match self {
                            Self::Owner(_) => #owner,
                            Self::Administrator(admin) => admin.#id,
                            #restricted
                            _ => false,
                        }
                    }
                });
            }
        }
        let (ty, value) = if fields.is_empty() {
            (quote!(), quote!())
        } else {
            payloads.extend(quote! {
                #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
                pub struct #kind { #fields }
            });
            (quote!((#kind)), quote!((#kind { #init })))
        };
        payloads.extend(quote! {
            impl From<crate::#full> for ChatMember {
                fn from(value: crate::#full) -> Self {
                    Self { user: value.user, kind: ChatMemberKind::#kind #value }
                }
            }
        });
        kinds.extend(quote!(#[serde(rename = #wire)] #kind #ty,));
        statuses.extend(quote!(#[serde(rename = #wire)] #kind,));
        predicates.extend(quote! {
            #[must_use]
            pub fn #predicate(&self) -> bool { matches!(self, Self::#kind) }
        });
        status_arms.extend(quote!(Self::#kind { .. } => ChatMemberStatus::#kind,));
        checks.extend(quote! {
            #[must_use]
            pub fn #predicate(&self) -> bool { self.status().#predicate() }
        });
    }

    Ok(quote! {
        #docs
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct ChatMember {
            pub user: crate::User,
            #[serde(flatten)]
            pub kind: ChatMemberKind,
        }
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "status")]
        pub enum ChatMemberKind { #kinds }

        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub enum ChatMemberStatus { #statuses }
        impl ChatMemberStatus {
            #predicates
            #[must_use]
            pub fn is_privileged(&self) -> bool { self.is_owner() || self.is_administrator() }
        }

        impl ChatMemberKind {
            #[must_use]
            pub fn status(&self) -> ChatMemberStatus {
                match self { #status_arms }
            }
            #checks
        }
        #payloads
    })
}

// Keep the stable bit positions used by teloxide-core. Telegram reordered
// the fields when it split media permissions into individual flags.
const LEGACY_BITS: &[&str] = &[
    "send_messages",
    "send_polls",
    "send_other_messages",
    "add_web_page_previews",
    "change_info",
    "invite_users",
    "pin_messages",
    "manage_topics",
    "send_audios",
    "send_documents",
    "send_photos",
    "send_videos",
    "send_video_notes",
    "send_voice_notes",
];

struct Permission<'a> {
    field: &'a Field,
    key: &'a str,
    flag: Ident,
    index: usize,
}

fn flags(object: &Object) -> Result<(Ident, Vec<Permission<'_>>), String> {
    let mut next = LEGACY_BITS.len();
    let mut flags = Vec::with_capacity(object.fields.len());
    for field in &object.fields {
        let key = field
            .name
            .strip_prefix("can_")
            .filter(|_| field.kind == TypeKind::Boolean)
            .ok_or_else(|| format!("unsupported chat permission: {}", field.name))?;
        let flag = ident(&key.to_ascii_uppercase())?;
        let index = LEGACY_BITS.iter().position(|&old| key == old).unwrap_or_else(|| {
            next += 1;
            next - 1
        });
        flags.push(Permission { field, key, flag, index });
    }
    let bits = match next {
        0..=16 => "u16",
        17..=32 => "u32",
        33..=64 => "u64",
        _ => return Err("too many ChatPermissions flags".into()),
    };
    Ok((ident(bits)?, flags))
}

// The bitflags! syntax is opaque to Rust formatters.
pub(crate) fn render_flags(object: &Object) -> Result<String, String> {
    let (bits, flags) = flags(object)?;
    let mut output = format!("bitflags::bitflags! {{\n    impl ChatPermissions: {bits} {{\n");
    for Permission { field, flag, index, .. } in flags {
        for line in crate::generator::markdown(&field.description).lines() {
            output.push_str("        ///");
            if !line.is_empty() {
                output.push(' ');
                output.push_str(line);
            }
            output.push('\n');
        }
        output.push_str(&format!("        const {flag} = 1 << {index};\n\n"));
    }
    output.push_str(
        "        const SEND_MEDIA_MESSAGES = Self::SEND_AUDIOS.bits()
            | Self::SEND_DOCUMENTS.bits()
            | Self::SEND_PHOTOS.bits()
            | Self::SEND_VIDEOS.bits()
            | Self::SEND_VIDEO_NOTES.bits()
            | Self::SEND_VOICE_NOTES.bits();
    }
}
",
    );
    Ok(output)
}

pub(super) fn permissions(object: &Object) -> Result<TokenStream, String> {
    let docs = object.docs();
    let (bits, flags) = flags(object)?;
    let mut getters = TokenStream::new();
    let mut fields = TokenStream::new();
    let mut serialize = TokenStream::new();
    let mut deserialize = TokenStream::new();
    for Permission { field, key, flag, .. } in flags {
        let name = ident(&field.name)?;
        getters.extend(quote! {
            #[must_use]
            pub fn #name(&self) -> bool { self.contains(Self::#flag) }
        });
        // These flags inherit another permission when omitted. Preserve an
        // explicit false so sending a bitset never grants additional rights.
        let fallback = match key {
            "manage_topics" | "edit_tag" => Some(quote!(can_pin_messages)),
            "react_to_messages" => Some(quote!(can_send_messages)),
            _ => None,
        };
        if let Some(fallback) = fallback {
            fields.extend(quote!(#name: Option<bool>,));
            serialize.extend(quote!(#name: Some(flags.#name()),));
            deserialize.extend(quote!(flags.set(Self::#flag, raw.#name.unwrap_or(raw.#fallback));));
        } else {
            fields.extend(quote! {
                #[serde(default, skip_serializing_if = "std::ops::Not::not")]
                #name: bool,
            });
            serialize.extend(quote!(#name: flags.#name(),));
            deserialize.extend(quote!(flags.set(Self::#flag, raw.#name);));
        }
    }

    Ok(quote! {
        #docs
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(from = "ChatPermissionsRaw", into = "ChatPermissionsRaw")]
        pub struct ChatPermissions(#bits);

        impl ChatPermissions {
            #getters
            #[must_use]
            pub fn can_send_media_messages(&self) -> bool { self.contains(Self::SEND_MEDIA_MESSAGES) }
        }

        #[derive(serde::Serialize, serde::Deserialize)]
        struct ChatPermissionsRaw { #fields }

        impl From<ChatPermissions> for ChatPermissionsRaw {
            fn from(flags: ChatPermissions) -> Self { Self { #serialize } }
        }

        impl From<ChatPermissionsRaw> for ChatPermissions {
            fn from(raw: ChatPermissionsRaw) -> Self {
                let mut flags = Self::empty();
                #deserialize
                flags
            }
        }
    })
}
