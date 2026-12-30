//! Render MessageKind and MediaKind from the split Telegram message.
use std::collections::BTreeMap;

use heck::ToUpperCamelCase;
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

use super::Member;
use crate::{
    ident,
    parser::message::{fallback, split_message},
    Field, Object, TypeKind,
};

#[derive(Default)]
struct Variants {
    records: TokenStream,
    variants: TokenStream,
    dispatch: TokenStream,
}

impl Variants {
    fn push(
        &mut self,
        field: &Field,
        variant: &Ident,
        record: &Ident,
        extras: &[&Field],
    ) -> Result<(), String> {
        let key = &field.name;
        let docs = crate::generator::markdown(field.description.trim_start_matches("Optional. "));
        let mut primary = field.clone();
        primary.required = true;
        if matches!(primary.kind, TypeKind::Boolean) {
            // Service flags identify a variant only when true.
            primary.kind = TypeKind::Scalar("True");
        }
        let mut fields = Member::new("Message", &primary)?.declaration;
        for extra in extras {
            if matches!(extra.name.as_str(), "entities" | "caption_entities") {
                let name = ident(&extra.name)?;
                let ty = &extra.kind;
                fields.extend(quote! {
                    #[serde(default, skip_serializing_if = "Vec::is_empty")]
                    pub #name: #ty,
                });
            } else {
                fields.extend(Member::new("Message", extra)?.declaration);
            }
        }
        self.records.extend(quote! {
            #[doc = #docs]
            #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
            pub struct #record { #fields }
        });
        self.variants.extend(quote!(#variant(#record),));
        self.dispatch.extend(quote! {
            if value.get(#key).is_some() {
                return serde_json::from_value(value).map(Self::#variant).map_err(serde::de::Error::custom);
            }
        });
        Ok(())
    }
}

// One getter per wire field. Caption and text metadata can occur on more
// than one media variant. Match the same variants used in the declarations.
fn getter(
    field: &Field,
    target: TokenStream,
    cases: impl IntoIterator<Item = (TokenStream, bool)>,
) -> Result<TokenStream, String> {
    let name = field.rust_name("Message")?;
    let method = ident(match field.name.as_str() {
        "chat_shared" => "shared_chat",
        "users_shared" => "shared_users",
        "gift" => "gift_info",
        "unique_gift" => "unique_gift_info",
        other => other,
    })?;
    let ty = &field.kind;
    let (result, missing) = match ty {
        TypeKind::Boolean => (quote!(bool), quote!(false)),
        TypeKind::Integer(_) => (quote!(Option<#ty>), quote!(None)),
        TypeKind::Array(item) => (quote!(Option<&[#item]>), quote!(None)),
        TypeKind::Boxed(inner) => (quote!(Option<&#inner>), quote!(None)),
        TypeKind::String => (quote!(Option<&str>), quote!(None)),
        _ => (quote!(Option<&#ty>), quote!(None)),
    };
    let arms = cases.into_iter().map(|(pattern, required)| {
        let value = match ty {
            TypeKind::Integer(_) if required => quote!(Some(data.#name)),
            TypeKind::Boolean | TypeKind::Integer(_) => quote!(data.#name),
            _ if required => quote!(Some(&data.#name)),
            TypeKind::Array(_) | TypeKind::Boxed(_) | TypeKind::String => {
                quote!(data.#name.as_deref())
            }
            _ => quote!(data.#name.as_ref()),
        };
        quote!(#pattern => #value,)
    });
    Ok(quote! {
        #[must_use]
        pub fn #method(&self) -> #result {
            match #target {
                #(#arms)*
                _ => #missing,
            }
        }
    })
}

pub(super) fn generate(object: &Object) -> Result<TokenStream, String> {
    let parts = split_message(object)?;
    let mut envelope = TokenStream::new();
    let mut common = TokenStream::new();
    let mut getters = TokenStream::new();
    for field in parts.envelope {
        envelope.extend(Member::new("Message", field)?.declaration);
    }
    // Dice and invoices are standalone MessageKind variants in teloxide,
    // but sendDice and sendInvoice also accept inline keyboards.
    let markup = parts.common.iter().copied().find(|f| f.name == "reply_markup");
    for field in parts.common {
        common.extend(Member::new("Message", field)?.declaration);
        let mut cases = vec![(quote!(MessageKind::Common(data)), field.required)];
        if field.name == "reply_markup" {
            for event in &parts.events {
                if matches!(event.name.as_str(), "dice" | "invoice") {
                    let variant = ident(&event.name.to_upper_camel_case())?;
                    cases.push((quote!(MessageKind::#variant(data)), false));
                }
            }
        }
        getters.extend(getter(field, quote!(&self.kind), cases)?);
    }

    let mut events = Variants::default();
    for field in parts.events {
        let key = field.name.as_str();
        let variant = ident(&match key {
            "pinned_message" => "Pinned".into(),
            "boost_added" => "ChatBoostAdded".into(),
            "chat_background_set" => "ChatBackground".into(),
            "gift" => "GiftInfo".into(),
            "unique_gift" => "UniqueGiftInfo".into(),
            _ => key.to_upper_camel_case(),
        })?;
        let record = format_ident!("Message{variant}");
        let extras = markup.filter(|_| matches!(key, "dice" | "invoice"));
        events.push(field, &variant, &record, extras.as_slice())?;
        if matches!(field.kind, TypeKind::Boolean) {
            let method = ident(if key == "supergroup_chat_created" {
                "super_group_chat_created"
            } else {
                key
            })?;
            let predicate = format_ident!("is_{method}");
            getters.extend(quote! {
                #[must_use]
                pub fn #method(&self) -> Option<&#record> {
                    match &self.kind {
                        MessageKind::#variant(data) => Some(data),
                        _ => None,
                    }
                }

                #[must_use]
                pub fn #predicate(&self) -> bool {
                    self.#method().is_some()
                }
            });
        } else {
            getters.extend(getter(
                field,
                quote!(&self.kind),
                [(quote!(MessageKind::#variant(data)), true)],
            )?);
        }
    }
    let Variants { records: event_records, variants: events, dispatch: event_dispatch } = events;

    let mut media = Variants::default();
    if !parts.migration.is_empty() {
        let keys = parts.migration.iter().map(|field| &field.name);
        media.variants.extend(quote!(Migration(ChatMigration),));
        media.dispatch.extend(quote! {
            if [#(#keys),*].iter().any(|key| value.get(*key).is_some()) {
                return serde_json::from_value(value).map(Self::Migration).map_err(serde::de::Error::custom);
            }
        });
    }
    let mut accessors = BTreeMap::<&str, (&Field, Vec<_>)>::new();
    for content in parts.media {
        let field = content.field;
        let variant = ident(&field.name.to_upper_camel_case())?;
        let record = format_ident!("Media{variant}");
        media.push(field, &variant, &record, &content.extras)?;
        let pattern = quote!(Some(MediaKind::#variant(data)));
        for data in std::iter::once(field).chain(content.extras) {
            // As in core, document()/location() only see the primary media.
            // Keep the plain text fallback available on rich messages.
            if fallback(&field.name) == Some(data.name.as_str()) && data.name != "text" {
                continue;
            }
            let required = data.name == field.name
                || matches!(data.name.as_str(), "entities" | "caption_entities");
            let (_, cases) = accessors.entry(&data.name).or_insert_with(|| (data, Vec::new()));
            cases.push((pattern.clone(), required));
        }
    }
    for (field, cases) in accessors.into_values() {
        getters.extend(getter(field, quote!(self.media_kind()), cases)?);
    }
    let Variants { records: media_records, variants: media, dispatch: media_dispatch } = media;
    let docs = object.docs();
    Ok(quote! {
        #[doc = #docs]
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct Message {
            #envelope
            #[serde(flatten)]
            pub kind: MessageKind,
        }

        #[derive(Clone, Debug, PartialEq, serde::Serialize)]
        #[serde(untagged)]
        #[allow(clippy::large_enum_variant)]
        pub enum MessageKind {
            Common(MessageCommon),
            #events
            Empty {},
        }

        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct MessageCommon {
            #common
            #[serde(flatten)]
            pub media_kind: MediaKind,
        }

        #[derive(Clone, Debug, PartialEq, serde::Serialize)]
        #[serde(untagged)]
        pub enum MediaKind { #media }

        impl<'de> serde::Deserialize<'de> for MessageKind {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
                #event_dispatch
                if value.as_object().is_some_and(|obj| obj.is_empty()) {
                    return Ok(Self::Empty {});
                }
                serde_json::from_value(value).map(Self::Common).map_err(serde::de::Error::custom)
            }
        }

        impl<'de> serde::Deserialize<'de> for MediaKind {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
                #media_dispatch
                Err(serde::de::Error::custom("unrecognized message media"))
            }
        }

        impl Message {
            #[must_use]
            pub fn media_kind(&self) -> Option<&MediaKind> {
                match &self.kind {
                    MessageKind::Common(common) => Some(&common.media_kind),
                    _ => None,
                }
            }

            #getters
        }
        #event_records
        #media_records
    })
}
