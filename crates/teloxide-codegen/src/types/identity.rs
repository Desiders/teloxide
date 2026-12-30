//! Map Telegram's flat Chat and ChatFullInfo records to teloxide's nested
//! private, public and public-kind records. New common fields remain visible
//! on the outer record.
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{ident, parser::Tag, NormalizedSchema, Object, TypeKind};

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
    for field in &object.fields {
        match field.name.as_str() {
            "type" => {}
            "title"
            | "description"
            | "invite_link"
            | "has_protected_content"
            | "available_reactions" => {
                common.extend(super::Member::new(&object.name, field)?.declaration)
            }
            "username" | "active_usernames" => {
                direct.fields.push(field.clone());
                channels.fields.push(field.clone());
                supergroups.fields.push(field.clone());
            }
            "first_name"
            | "last_name"
            | "bio"
            | "has_private_forwards"
            | "has_restricted_voice_and_video_messages"
            | "personal_chat"
            | "birthdate"
            | "business_intro"
            | "business_location"
            | "business_opening_hours" => direct.fields.push(field.clone()),
            "is_forum"
            | "is_direct_messages"
            | "parent_chat"
            | "sticker_set_name"
            | "can_set_sticker_set"
            | "custom_emoji_sticker_set_name"
            | "slow_mode_delay"
            | "unrestrict_boost_count"
            | "location"
            | "join_to_send_messages"
            | "join_by_request" => supergroups.fields.push(field.clone()),
            "permissions" => {
                groups.fields.push(field.clone());
                supergroups.fields.push(field.clone());
            }
            "linked_chat_id" => {
                channels.fields.push(field.clone());
                supergroups.fields.push(field.clone());
            }
            "can_send_paid_media" => channels.fields.push(field.clone()),
            "kind" => return Err(format!("{name}.kind conflicts with {kind}")),
            _ => {
                if field.name == "accent_color_id" && field.required {
                    envelope.extend(quote!(#[serde(default)]));
                }
                envelope.extend(super::Member::new(&object.name, field)?.declaration);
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
