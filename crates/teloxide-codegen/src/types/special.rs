//! Wire objects whose mutually exclusive fields correspond to a Rust enum.
use std::collections::{BTreeMap, BTreeSet};

use heck::ToUpperCamelCase;
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use crate::{generator, ident, Field, Object, TypeKind};

pub(super) fn generate(
    object: &Object,
    objects: &BTreeMap<String, Object>,
) -> Result<Option<TokenStream>, String> {
    let tokens = match object.name.as_str() {
        "Update" => update(object, objects)?,
        "BotFullInfo" => bot_info(object, objects)?,
        "MessageEntity" => entity(object)?,
        "InlineKeyboardButton"
        | "KeyboardButton"
        | "InlineQueryResultsButton"
        | "RichMessageButton" => button(object)?,
        _ => return Ok(None),
    };
    Ok(Some(tokens))
}

// Keep the identity fields shared with User and pick up new bot capabilities
// from getMe as the schema evolves.
fn bot_info(object: &Object, objects: &BTreeMap<String, Object>) -> Result<TokenStream, String> {
    let identity = objects.get("User").ok_or("BotFullInfo requires User")?;
    let docs = object.docs();
    let mut fields = TokenStream::new();
    for field in &object.fields {
        if identity.fields.iter().any(|f| f.name == field.name) {
            continue;
        }
        // Older Bot API replies predate some capability flags.
        if field.required && field.kind == TypeKind::Boolean {
            fields.extend(quote!(#[serde(default)]));
        }
        fields.extend(super::Member::new(&object.name, field)?.declaration);
    }
    Ok(quote! {
        #docs
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct BotFullInfo {
            #[serde(flatten, deserialize_with = "crate::user::deserialize_bot")]
            pub user: crate::User,
            #fields
        }

        impl std::ops::Deref for BotFullInfo {
            type Target = crate::User;

            fn deref(&self) -> &Self::Target {
                &self.user
            }
        }
    })
}

// Most updates expose a user and/or chat directly. Derive their accessors
// from the payload rather than maintaining a second list of update names.
fn update_member(object: &Object, ty: &str, names: &[&str]) -> Result<Option<TokenStream>, String> {
    let member = names.iter().find_map(|name| {
        object
            .fields
            .iter()
            .find(|f| f.name == *name && matches!(&f.kind, TypeKind::Telegram(name) if name == ty))
    });
    let Some(field) = member else { return Ok(None) };
    let name = field.rust_name(&object.name)?;
    Ok(Some(if field.required { quote!(Some(&data.#name)) } else { quote!(data.#name.as_ref()) }))
}

fn update(object: &Object, objects: &BTreeMap<String, Object>) -> Result<TokenStream, String> {
    let mut users = TokenStream::new();
    let mut mentions = TokenStream::new();
    let mut chats = TokenStream::new();
    let mut variants = TokenStream::new();
    let mut allowed = TokenStream::new();
    for (field, variant) in object.update_variants()? {
        let key = &field.name;
        let ty = &field.kind;
        let payload = ty
            .reference()
            .and_then(|name| objects.get(name))
            .ok_or_else(|| format!("Update.{key}: expected a Telegram object"))?;
        let user = match payload.name.as_str() {
            "ChatBoostUpdated" => Some(quote!(data.boost.source.user())),
            "MessageReactionUpdated" => Some(quote!(data.user())),
            "PollAnswer" => Some(quote!(data.voter.user())),
            "ChatBoostRemoved" => Some(quote!(data.source.user())),
            _ => update_member(payload, "User", &["from", "user"])?,
        };
        let chat = match payload.name.as_str() {
            "CallbackQuery" => Some(quote!(Some(data.message.as_ref()?.chat()))),
            _ => update_member(payload, "Chat", &["chat"])?,
        };
        match payload.name.as_str() {
            "Message" | "CallbackQuery" | "Poll" | "ChatMemberUpdated" => {
                mentions.extend(
                    quote!(UpdateKind::#variant(data) => Box::new(data.mentioned_users()),),
                );
            }
            "ChatJoinRequest" | "BusinessConnection" => {
                mentions.extend(quote!(UpdateKind::#variant(_) => Box::new(std::iter::empty()),));
            }
            _ => {}
        }
        if let Some(user) = user {
            users.extend(quote!(UpdateKind::#variant(data) => #user,));
        }
        if let Some(chat) = chat {
            chats.extend(quote!(UpdateKind::#variant(data) => #chat,));
        }
        let docs = crate::generator::docs(field.description.trim_start_matches("Optional. "));
        variants.extend(quote! {
            #docs
            #[serde(rename = #key)]
            #variant(#ty),
        });
        allowed.extend(quote! {
            #[serde(rename = #key)]
            #variant,
        });
    }

    let docs = object.docs();
    Ok(quote! {
        #docs
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct Update {
            #[serde(rename = "update_id")]
            pub id: crate::types::UpdateId,
            #[serde(flatten)]
            pub kind: UpdateKind,
        }

        impl Update {
            /// The user whose action triggered the update, when known.
            #[must_use]
            pub fn from(&self) -> Option<&crate::User> {
                match &self.kind {
                    #users
                    _ => None,
                }
            }

            /// Users referenced by this update, including nested messages.
            pub fn mentioned_users(&self) -> impl Iterator<Item = &crate::User> {
                let users: Box<dyn Iterator<Item = &crate::User> + Send + Sync + '_> = match &self.kind {
                    #mentions
                    _ => Box::new(self.from().into_iter()),
                };
                users
            }

            /// The chat containing the update, when available.
            #[must_use]
            pub fn chat(&self) -> Option<&crate::Chat> {
                match &self.kind {
                    #chats
                    _ => None,
                }
            }
        }

        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub enum UpdateKind {
            #variants
            /// Preserve unfamiliar payloads so the rest of the batch can be read.
            #[serde(untagged)]
            Error(serde_json::Value),
        }

        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub enum AllowedUpdate {
            #allowed
        }
    })
}

// Telegram sometimes documents alternatives inside a record instead of
// declaring subtypes. Keep the listed order and match payloads only within
// the clause that describes when the field is present.
pub(super) fn documented_variants<'a>(
    object: &'a Object,
    shared: &[&str],
    scope: impl Fn(&'a Field) -> Option<(&'a str, bool)>,
) -> Result<Vec<(&'a str, Vec<Field>)>, String> {
    let owner = &object.name;
    let kind = object
        .fields
        .iter()
        .find(|f| f.name == "type")
        .ok_or_else(|| format!("missing {owner}.type"))?;
    if !kind.required || kind.kind != TypeKind::String {
        return Err(format!("{owner}.type must be a required string"));
    }
    let mut variants = quoted_tags(&kind.description, &format!("{owner}.type"))?
        .into_iter()
        .map(|tag| (tag, Vec::new()))
        .collect::<Vec<_>>();
    for field in &object.fields {
        if field.name == "type" || shared.contains(&field.name.as_str()) {
            continue;
        }
        let location = format!("{owner}.{}", field.name);
        if field.required {
            return Err(format!("{location} must be optional outside its variant"));
        }
        let (clause, required) = scope(field)
            .ok_or_else(|| format!("cannot determine applicable types for {location}"))?;
        for tag in quoted_tags(clause, &location)? {
            let (_, fields) = variants
                .iter_mut()
                .find(|(key, _)| *key == tag)
                .ok_or_else(|| format!("{location} refers to unknown {owner}.type {tag:?}"))?;
            fields.push(Field { required, ..field.clone() });
        }
    }
    Ok(variants)
}

fn quoted_tags<'a>(text: &'a str, location: &str) -> Result<Vec<&'a str>, String> {
    let mut tags = Vec::new();
    let mut names = BTreeSet::new();
    let mut quotes = text.match_indices(['"', '“', '”', '`']);
    while let Some((start, open)) = quotes.next() {
        let Some((end, close)) = quotes.next() else {
            return Err(format!("{location}: unterminated type tag"));
        };
        let tag = &text[start + open.len()..end];
        if !matches!((open, close), ("“", "”") | ("\"", "\"") | ("`", "`"))
            || !tag.starts_with(|c: char| c.is_ascii_lowercase())
            || !tag.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        {
            return Err(format!("{location}: invalid type tag {tag:?}"));
        }
        if !names.insert(tag.to_upper_camel_case()) {
            return Err(format!("{location}: duplicate type tag {tag:?}"));
        }
        tags.push(tag);
    }
    if tags.is_empty() {
        return Err(format!("{location}: expected quoted type tags"));
    }
    Ok(tags)
}

fn entity(object: &Object) -> Result<TokenStream, String> {
    for name in ["offset", "length"] {
        let field = object
            .fields
            .iter()
            .find(|f| f.name == name)
            .ok_or_else(|| format!("missing MessageEntity.{name}"))?;
        if !field.required || !matches!(field.kind, TypeKind::Integer(_)) {
            return Err(format!("MessageEntity.{name} must be a required integer"));
        }
    }
    let kinds = documented_variants(object, &["offset", "length"], |field| {
        let doc = field.description.trim_start_matches("Optional. ");
        let (tags, rest) = doc.strip_prefix("For ")?.split_once(" only,")?;
        if rest.contains(" only,") {
            return None;
        }
        // These two fields may still be omitted on their own variants.
        let required = !matches!(field.name.as_str(), "language" | "date_time_format");
        Some((tags, required))
    })?;
    let mut variants = TokenStream::new();
    let mut constructors = TokenStream::new();
    for (key, mut payload) in kinds {
        let variant = ident(&key.to_upper_camel_case())?;
        let method = ident(key)?;
        let mut fields = TokenStream::new();
        let mut params = TokenStream::new();
        let mut args = TokenStream::new();
        // Keep required arguments before optional formatting hints.
        payload.sort_by_key(|field| !field.required);
        for field in payload {
            let name = ident(&field.name)?;
            let ty = &field.kind;
            let (ty, attr) = if !field.required {
                (quote!(Option<#ty>), quote!(#[serde(skip_serializing_if = "Option::is_none")]))
            } else if matches!(ty, TypeKind::DateTime) {
                (quote!(#ty), generator::timestamp(true))
            } else {
                (quote!(#ty), quote!())
            };
            fields.extend(quote!(#attr #name: #ty,));
            params.extend(quote!(#name: #ty,));
            args.extend(quote!(#name,));
        }
        if !fields.is_empty() {
            fields = quote!({ #fields });
            args = quote!({ #args });
        }
        variants.extend(quote!(#[serde(rename = #key)] #variant #fields,));
        constructors.extend(quote! {
            #[must_use]
            pub const fn #method(#params offset: usize, length: usize) -> Self {
                Self::new(MessageEntityKind::#variant #args, offset, length)
            }
        });
    }
    let docs = object.docs();
    Ok(quote! {
        #docs
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct MessageEntity {
            #[serde(flatten)]
            pub kind: MessageEntityKind,
            /// Offset in UTF-16 code units.
            pub offset: usize,
            /// Length in UTF-16 code units.
            pub length: usize,
        }

        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "type")]
        pub enum MessageEntityKind {
            #variants
        }

        impl MessageEntity {
            #[must_use]
            pub const fn new(kind: MessageEntityKind, offset: usize, length: usize) -> Self {
                Self { kind, offset, length }
            }
            #constructors

            #[must_use]
            pub fn text_mention_id(user_id: crate::types::UserId, offset: usize, length: usize) -> Self {
                Self::text_link(user_id.url(), offset, length)
            }

            #[must_use]
            pub fn kind(mut self, kind: MessageEntityKind) -> Self {
                self.kind = kind;
                self
            }

            #[must_use]
            pub const fn offset(mut self, offset: usize) -> Self {
                self.offset = offset;
                self
            }

            #[must_use]
            pub const fn length(mut self, length: usize) -> Self {
                self.length = length;
                self
            }
        }
    })
}

// These choices occur directly as multipart parts. Core 0.13 accepts
// SerializeStruct here, while serde(flatten) would call serialize_map.
// Write each selected field directly, keeping the public enum and avoiding
// an intermediate JSON string or a second set of wire types.
pub(super) fn serialize_choice<'a>(
    name: &Ident,
    choice: TokenStream,
    arms: TokenStream,
    fields: impl Iterator<Item = &'a crate::Field>,
) -> Result<TokenStream, String> {
    let struct_name = name.to_string();
    let mut count = quote!(1);
    let mut rest = TokenStream::new();
    for field in fields {
        let key = &field.name;
        let id = field.rust_name(&struct_name)?;
        if field.required {
            count.extend(quote!(+ 1));
            rest.extend(quote!(state.serialize_field(#key, &self.#id)?;));
        } else {
            count.extend(quote!(+ usize::from(self.#id.is_some())));
            rest.extend(quote! {
                if let Some(value) = &self.#id { state.serialize_field(#key, value)?; }
            });
        }
    }
    Ok(quote! {
        impl serde::Serialize for #name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let mut state = serializer.serialize_struct(#struct_name, #count)?;
                match &self.#choice { #arms }
                #rest
                state.end()
            }
        }
    })
}

fn button(object: &Object) -> Result<TokenStream, String> {
    let name = ident(&object.name)?;
    let mut parts = TokenStream::new();
    let keyboard = object.name == "KeyboardButton";
    let kind = if keyboard { ident("ButtonRequest")? } else { ident(&format!("{name}Kind"))? };
    let text = object.fields.iter().find(|f| f.name == "text").ok_or("missing button text")?;
    let text_ty = &text.kind;
    let mut metadata = TokenStream::new();
    let mut defaults = TokenStream::new();
    let mut variants = TokenStream::new();
    let mut constructors = TokenStream::new();
    let mut setters = TokenStream::new();
    for field in &object.fields {
        let key = field.name.as_str();
        let docs = crate::generator::docs(field.description.trim_start_matches("Optional. "));
        if key == "text" {
            continue;
        }
        if matches!(key, "icon_custom_emoji_id" | "style") {
            let id = ident(key)?;
            let ty = &field.kind;
            metadata.extend(quote! {
                #docs
                #[serde(skip_serializing_if = "Option::is_none")]
                pub #id: Option<#ty>,
            });
            defaults.extend(quote!(#id: None,));
            setters.extend(quote! {
                #[must_use]
                pub fn #id(mut self, value: impl Into<#ty>) -> Self {
                    self.#id = Some(value.into());
                    self
                }
            });
            continue;
        }

        let method = ident(match key {
            "login_url" => "login",
            "callback_data" => "callback",
            "copy_text" => "copy_text_button",
            _ => key,
        })?;
        let variant = ident(&match key {
            "request_location" => "Location".into(),
            "request_contact" => "Contact".into(),
            "request_poll" => "Poll".into(),
            _ => key.to_upper_camel_case(),
        })?;
        if object.name == "InlineQueryResultsButton" {
            parts.extend(quote!(#kind::#variant(v) => state.serialize_field(#key, v)?,));
        }
        if keyboard && matches!(field.kind, TypeKind::Boolean) {
            variants.extend(quote! {
                #docs
                #[serde(rename = #key, serialize_with = "ButtonRequest::serialize_flag",
                        deserialize_with = "ButtonRequest::deserialize_flag")]
                #variant,
            });
            continue;
        }
        let (ty, generic, param, value) = if key == "pay" {
            (quote!(crate::types::True), quote!(), quote!(), quote!(crate::types::True))
        } else {
            let ty = &field.kind;
            let (bound, value) = generator::argument(field, &ident("value")?);
            let (generic, param) = match bound {
                Some(bound) => (quote!(, V: #bound), quote!(value: V)),
                None => (quote!(), quote!(value: #ty)),
            };
            (quote!(#ty), generic, param, value)
        };
        variants.extend(quote! {
            #docs
            #[serde(rename = #key)]
            #variant(#ty),
        });
        if !keyboard {
            constructors.extend(quote! {
                #[must_use]
                pub fn #method<T: Into<#text_ty> #generic>(text: T, #param) -> Self {
                    Self::new(text, #kind::#variant(#value))
                }
            });
        }
    }

    let (action, action_ty, args, init, empty) = if keyboard {
        setters.extend(quote! {
            #[must_use]
            pub fn request<T: Into<ButtonRequest>>(mut self, request: T) -> Self {
                self.request = Some(request.into());
                self
            }
        });
        (
            quote!(request),
            quote!(Option<ButtonRequest>),
            quote!(),
            quote!(request: None),
            quote!(if fields.is_empty() {
                return Ok(None);
            }),
        )
    } else {
        (quote!(kind), quote!(#kind), quote!(kind: #kind), quote!(kind), quote!())
    };
    let flags = keyboard.then(|| quote! {
        fn serialize_flag<S: serde::Serializer>(serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_bool(true)
        }
        fn deserialize_flag<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
            <crate::types::True as serde::Deserialize>::deserialize(deserializer).map(|_| ())
        }
    });
    let deserialize = format!("{kind}::deserialize_action");
    let serialize = if object.name == "InlineQueryResultsButton" {
        serialize_choice(&name, quote!(kind), parts, std::iter::once(text))?
    } else {
        quote!(#[derive(serde::Serialize)])
    };
    let docs = object.docs();
    Ok(quote! {
        #serialize
        #docs
        #[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
        pub struct #name {
            pub text: #text_ty,
            #metadata
            #[serde(flatten, deserialize_with = #deserialize)]
            pub #action: #action_ty,
        }

        #[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum #kind {
            #variants
        }

        impl #kind {
            #flags
            // A flattened enum alone accepts the first matching key even if a
            // second action is present. Decode the remaining map as one value.
            fn deserialize_action<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<#action_ty, D::Error> {
                let fields = <serde_json::Map<String, serde_json::Value> as serde::Deserialize>::deserialize(deserializer)?;
                #empty
                serde_json::from_value(serde_json::Value::Object(fields)).map_err(serde::de::Error::custom)
            }
        }

        impl #name {
            #[must_use]
            pub fn new<T: Into<#text_ty>>(text: T, #args) -> Self {
                Self { text: text.into(), #defaults #init }
            }
            #setters
            #constructors
        }
    })
}
