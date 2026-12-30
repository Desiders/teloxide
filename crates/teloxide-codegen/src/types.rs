mod encrypted;
mod identity;
mod ids;
mod member;
mod message;
mod passport;
mod special;

use heck::ToSnakeCase;
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use crate::{generator, ident, unions, Field, NormalizedSchema, Object, TypeKind};

pub(crate) use member::render_flags;

pub(crate) fn generate(schema: &NormalizedSchema) -> Result<Vec<(String, TokenStream)>, String> {
    let mut output = ids::generate()?;
    for (name, object) in &schema.types {
        let tokens = match name.as_str() {
            "BotCommandScope" | "MenuButton" | "MessageOrigin" | "ReactionType" => {
                named_union(object, schema)?
            }
            "Chat" | "ChatFullInfo" => identity::generate(object, schema)?,
            "KeyboardButtonPollType" | "ResponseParameters" => choice(object)?,
            "InputFile" if object.fields.is_empty() && object.variants.is_empty() => continue,
            "MessageId" if matches!(object.fields.as_slice(), [f] if f.name == "message_id" && f.required && f.kind == TypeKind::Scalar("MessageId")) => {
                ids::identifier(name, "i32")?
            }
            "InputFile" | "MessageId" => {
                return Err(format!("review the custom {name} representation in teloxide-types"))
            }
            "EncryptedPassportElement" => encrypted::generate(object, schema)?,
            "PassportElementError" => passport::generate(object, schema)?,
            _ if name.starts_with("PassportElementError") => continue,
            "ChatMember" => member::generate(object, &schema.types)?,
            "ChatPermissions" => member::permissions(object)?,
            "Message" => message::generate(object)?,
            _ if !object.variants.is_empty() => unions::generate(object, schema)?,
            _ => match special::generate(object, &schema.types)? {
                Some(tokens) => tokens,
                None => record(object, schema)?,
            },
        };
        output.push((ident(&name.to_snake_case())?.to_string(), tokens));
    }
    Ok(output)
}

// Telegram describes these choices as objects with optional fields.
// Preserve the variants callers already match on in teloxide.
fn choice(object: &Object) -> Result<TokenStream, String> {
    use heck::ToUpperCamelCase;

    let docs = object.docs();
    if object.name == "KeyboardButtonPollType" {
        if !matches!(object.fields.as_slice(), [f] if f.name == "type" && !f.required && f.kind == TypeKind::String)
        {
            return Err("unsupported KeyboardButtonPollType fields".into());
        }
        return Ok(quote! {
            #docs
            #[derive(Clone, Debug, Default, Eq, Hash, PartialEq, serde::Serialize)]
            #[serde(tag = "type", rename_all = "snake_case")]
            pub enum KeyboardButtonPollType {
                Quiz,
                Regular,
                #[default]
                #[serde(rename = "")]
                Any,
            }
        });
    }

    let mut variants = TokenStream::new();
    for field in &object.fields {
        let key = &field.name;
        if field.required {
            return Err(format!("ResponseParameters.{key} must be optional"));
        }
        let variant = ident(&key.to_upper_camel_case())?;
        let ty = &field.kind;
        let doc = field.docs();
        variants.extend(quote!(#doc #[serde(rename = #key)] #variant(#ty),));
    }
    Ok(quote! {
        #docs
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub enum ResponseParameters { #variants }
    })
}

fn record(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let owner = object.name.as_str();
    let name = ident(owner)?;
    let description = object.docs();
    let link = format!(" [The official docs]({}).", object.href);
    let tag_attr = object.tag.as_ref().map(|tag| {
        let key = &tag.key;
        let value = &tag.value;
        quote!(#[serde(tag = #key, rename = #value)])
    });
    let mut fields = TokenStream::new();
    let mut members = Vec::new();
    let mut extra = TokenStream::new();
    let mut args = Vec::new();
    let mut generics = Vec::new();
    let mut const_constructor = true;
    let mut initializers = Vec::new();
    let mut setters = TokenStream::new();
    let file = object.fields.iter().any(|f| f.name == "file_size")
        && object.fields.iter().any(|f| f.name == "file_unique_id");
    if file {
        let key = if owner == "File" { quote!(meta) } else { quote!(file) };
        fields.extend(quote!(#[serde(flatten)] pub #key: crate::FileMeta,));
        members.push(key);
    }
    let choice_attr = matches!(owner, "PollMedia" | "InputRichMessage")
        .then(|| quote!(#[serde(deny_unknown_fields)]));
    for field in &object.fields {
        let key = field.name.as_str();
        if object.tag.as_ref().is_some_and(|tag| tag.key == key)
            || (file && matches!(key, "file_id" | "file_unique_id" | "file_size"))
        {
            continue;
        }
        if (owner, key) == ("InaccessibleMessage", "date") {
            fields.extend(quote!(date: crate::wire::Zero,));
            initializers.push(quote!(date: crate::wire::Zero));
            continue;
        }
        let member = Member::new(owner, field)?;
        fields.extend(member.declaration);
        let id = &member.id;
        members.push(quote!(#id));
        if field.kind == TypeKind::Scalar("True") {
            initializers.push(quote!(#id: crate::types::True));
            continue;
        }
        let ty = &field.kind;
        let (bound, value) = match (owner, key) {
            // These concrete parameters give callers' `.into()` a target type.
            ("ReplyParameters", "quote" | "chat_id") => (None, quote!(#id)),
            ("ForceReply", "input_field_placeholder") => {
                (Some(quote!(Into<Option<String>>)), quote!(#id.into()))
            }
            _ => generator::argument(field, id),
        };
        if field.required {
            if let Some(bound) = &bound {
                const_constructor = false;
                let param = quote::format_ident!("T{}", generics.len());
                generics.push(quote!(#param: #bound));
                args.push(quote!(#id: #param));
                initializers.push(quote!(#id: #value));
            } else {
                args.push(quote!(#id: #ty));
                initializers.push(if member.optional {
                    quote!(#id: Some(#id))
                } else {
                    quote!(#id)
                });
            }
            if !(key == "media"
                && (owner.starts_with("InputMedia") || owner.starts_with("InputPaidMedia"))
                || matches!(
                    owner,
                    "BotCommand" | "LabeledPrice" | "ShippingOption" | "MaskPosition" | "LoginUrl"
                )
                || owner.starts_with("PassportElementError")
                || owner.starts_with("InlineQueryResult")
                || owner.ends_with("MessageContent"))
            {
                continue;
            }
        } else {
            let default = match &field.kind {
                _ if (owner, key) == ("KeyboardButtonRequestUsers", "max_quantity") => quote!(1),
                _ if member.optional => quote!(None),
                TypeKind::Scalar("MessageId") => quote!(crate::types::MessageId::default()),
                TypeKind::Boolean => quote!(false),
                TypeKind::String => quote!(String::new()),
                TypeKind::Array(_) => quote!(Vec::new()),
                TypeKind::Telegram(name) if name == "OrderInfo" => {
                    const_constructor = false;
                    quote!(crate::types::OrderInfo::default())
                }
                _ => return Err(format!("{owner}.{key}: no default value")),
            };
            initializers.push(quote!(#id: #default));
        }

        let switch = match (owner, key) {
            (
                "KeyboardButtonRequestUsers",
                "request_name" | "request_username" | "request_photo",
            )
            | ("ForceReply" | "ReplyKeyboardRemove", "selective") => Some(key),
            ("ReplyKeyboardMarkup", "is_persistent") => Some("persistent"),
            (
                "KeyboardButtonRequestChat",
                "request_title" | "request_username" | "request_photo",
            )
            | ("ReplyKeyboardMarkup", "resize_keyboard" | "one_time_keyboard" | "selective")
            | ("ReplyParameters", "allow_sending_without_reply") => Some(key),
            (_, "has_spoiler")
                if owner.starts_with("InputMedia") || owner.starts_with("InputPaidMedia") =>
            {
                Some("spoiler")
            }
            _ => None,
        };
        let (method, params, value) = match switch {
            Some(method) => (ident(method)?, quote!((mut self)), quote!(true)),
            None => {
                let params = match bound {
                    Some(bound) => quote!(<T: #bound>(mut self, #id: T)),
                    None => quote!((mut self, #id: #ty)),
                };
                (id.clone(), params, value)
            }
        };
        let const_setter = (owner != "UniqueGiftInfo"
            && matches!(
                &field.kind,
                TypeKind::Integer(_)
                    | TypeKind::Boolean
                    | TypeKind::Float
                    | TypeKind::Scalar("MaskPoint" | "LivePeriod" | "Seconds" | "ParseMode")
            ))
        .then(|| quote!(const));
        let validate = ((owner, key) == ("KeyboardButtonRequestUsers", "max_quantity"))
            .then(|| quote!(assert!(max_quantity >= 1 && max_quantity <= 10);));
        let assigned =
            if member.optional && (owner, key) != ("ForceReply", "input_field_placeholder") {
                quote!(Some(#value))
            } else {
                value
            };
        let refresh = match (owner, key) {
            ("Poll", "correct_option_ids") => {
                quote!(self.correct_option_id = crate::wire::single_answer(self.correct_option_ids.as_deref());)
            }
            ("UniqueGiftInfo", "last_resale_amount" | "last_resale_currency") => {
                quote!(self.last_resale_star_count = crate::wire::star_count(self.last_resale_currency.as_deref(), self.last_resale_amount);)
            }
            _ => quote!(),
        };
        let doc = switch.map(|_| {
            let text = format!(" Sets `{id}` to `true`.");
            quote!(#[doc = #text])
        });
        setters.extend(quote! {
            #doc
            #[must_use]
            pub #const_setter fn #method #params -> Self {
                #validate
                self.#id = #assigned;
                #refresh
                self
            }
        });
    }

    // Older updates contain a single answer or an amount in Stars. Preserve
    // field access for readers while serializing only today's wire fields.
    let legacy = match owner {
        "Poll" => Some((
            quote!(correct_option_id),
            quote!(u8),
            quote! {
                let correct_option_ids = correct_option_ids.or_else(|| correct_option_id.map(|id| vec![id]));
                let correct_option_id = crate::wire::single_answer(correct_option_ids.as_deref());
            },
        )),
        "UniqueGiftInfo" => Some((
            quote!(last_resale_star_count),
            quote!(u32),
            quote! {
                let (last_resale_currency, last_resale_amount) = match
                    (last_resale_currency, last_resale_amount, last_resale_star_count) {
                    (None, None, Some(stars)) => (Some("XTR".to_owned()), Some(i64::from(stars))),
                    (currency, amount, _) => (currency, amount),
                };
                let last_resale_star_count = crate::wire::star_count(last_resale_currency.as_deref(), last_resale_amount);
            },
        )),
        _ => None,
    };

    // serde(tag) on a struct only writes the tag. Validate it when the
    // concrete type occurs directly, e.g. InputRichBlockPhoto.photo, too.
    let deserialize = if let Some(crate::parser::Tag { key, value }) = &object.tag {
        extra.extend(quote! {
            impl<'de> serde::Deserialize<'de> for #name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    #[derive(serde::Deserialize)]
                    enum Tag {
                        #[serde(rename = #value)]
                        Expected,
                    }
                    #[derive(serde::Deserialize)]
                    struct Wire {
                        #[serde(rename = #key)]
                        _tag: Tag,
                        #fields
                    }
                    let Wire { #(#members,)* .. } = Wire::deserialize(deserializer)?;
                    Ok(Self { #(#members,)* })
                }
            }
        });
        quote!()
    } else if let Some((id, ty, convert)) = legacy {
        extra.extend(quote! {
            impl<'de> serde::Deserialize<'de> for #name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    #[derive(serde::Deserialize)]
                    struct Wire {
                        #fields
                        #id: Option<#ty>,
                    }
                    let Wire { #(#members,)* #id } = Wire::deserialize(deserializer)?;
                    #convert
                    Ok(Self { #(#members,)* #id })
                }
            }
        });
        fields.extend(quote! {
            /// Compatibility view of the current fields, for reading older updates.
            #[serde(skip_serializing)]
            pub #id: Option<#ty>,
        });
        initializers.push(quote!(#id: None));
        quote!()
    } else {
        quote!(serde::Deserialize,)
    };

    let serialize = if owner == "InputRichMessage" {
        let kind = &schema.types["InputRichMessageKind"];
        let mut arms = TokenStream::new();
        for variant in &kind.variants {
            let crate::parser::VariantKind::Field(key) = &variant.discriminator else {
                return Err(format!("{owner} content needs a field name"));
            };
            let variant = ident(&variant.name)?;
            arms.extend(
                quote!(crate::InputRichMessageKind::#variant(v) => state.serialize_field(#key, v)?,),
            );
        }
        let fields = object.fields.iter().filter(|f| !f.flatten);
        extra.extend(special::serialize_choice(&name, quote!(content), arms, fields)?);
        quote!()
    } else {
        quote!(serde::Serialize,)
    };
    let comparisons = schema.comparisons(object.upload, object.members());
    let copy = matches!(
        owner,
        "PaidMediaPreview" | "AcceptedGiftTypes" | "ReplyKeyboardRemove" | "MaskPosition"
    )
    .then(|| quote!(Copy,));
    let default = (!file && args.is_empty())
        || matches!(owner, "ReplyKeyboardMarkup" | "InlineKeyboardMarkup");
    let default_derive = default.then(|| quote!(Default,));
    let const_constructor = const_constructor.then(|| quote!(const));
    let generics = (!generics.is_empty()).then(|| quote!(<#(#generics),*>));
    let constructor = (!file
        && !matches!(owner, "ReplyParameters" | "ReplyKeyboardMarkup" | "InlineKeyboardMarkup"))
    .then(|| {
        quote! {
            #[must_use]
            #[allow(clippy::too_many_arguments)]
            pub #const_constructor fn new #generics(#(#args),*) -> Self {
                Self { #(#initializers,)* }
            }
        }
    });
    Ok(quote! {
        #extra
        #description
        ///
        #[doc = #link]
        #[derive(Clone, Debug, #comparisons #default_derive #copy #deserialize #serialize)]
        #tag_attr
        #choice_attr
        pub struct #name { #fields }
        impl #name {
            #constructor
            #setters
        }
    })
}

struct Member {
    id: Ident,
    declaration: TokenStream,
    optional: bool,
}

impl Member {
    fn new(owner: &str, field: &Field) -> Result<Self, String> {
        Self::with_visibility(owner, field, quote!(pub))
    }

    fn with_visibility(
        owner: &str,
        field: &Field,
        visibility: TokenStream,
    ) -> Result<Self, String> {
        let key = field.name.as_str();
        let id = field.rust_name(owner)?;
        let rename = (id != key).then(|| quote!(#[serde(rename = #key)]));
        let doc = field.docs();
        let ty = &field.kind;
        let attrs = match ty {
            TypeKind::Scalar("MessageId") if field.required || owner == "ReplyParameters" => {
                quote!(#[serde(with = "serde_with::As::<crate::wire::Id>")])
            }
            TypeKind::Scalar("MessageId") => {
                quote!(#[serde(with = "serde_with::As::<Option<crate::wire::Id>>")])
            }
            TypeKind::Array(inner) if **inner == TypeKind::Scalar("MessageId") => {
                quote!(#[serde(with = "serde_with::As::<Vec<crate::wire::Id>>")])
            }
            TypeKind::InputFile if field.required => {
                quote!(#[serde(deserialize_with = "serde_with::As::<crate::wire::RemoteFile>::deserialize")])
            }
            TypeKind::InputFile => {
                quote!(#[serde(deserialize_with = "serde_with::As::<Option<crate::wire::RemoteFile>>::deserialize")])
            }
            TypeKind::Mime if field.required => {
                quote!(#[serde(with = "serde_with::As::<serde_with::DisplayFromStr>")])
            }
            TypeKind::Mime => {
                quote!(#[serde(with = "serde_with::As::<Option<serde_with::DisplayFromStr>>")])
            }
            TypeKind::WebhookUrl => {
                quote!(#[serde(with = "serde_with::As::<serde_with::NoneAsEmptyString>")])
            }
            TypeKind::Scalar("StickerType") => quote!(#[serde(flatten)]),
            TypeKind::DateTime => generator::timestamp(field.required),
            _ if field.flatten && owner == "PollAnswer" => {
                quote!(#[serde(flatten,with = "crate::wire::voter")])
            }
            _ if field.flatten && owner == "MessageReactionUpdated" => {
                quote!(#[serde(flatten,with = "crate::wire::actor")])
            }
            _ if field.flatten => quote!(#[serde(flatten)]),
            // Required now, absent from historical updates.
            _ if field.required
                && owner.starts_with("ChatMember")
                && matches!(
                    key,
                    "can_send_welcome_messages"
                        | "can_react_to_messages"
                        | "can_edit_tag"
                        | "can_post_stories"
                        | "can_edit_stories"
                        | "can_delete_stories"
                ) =>
            {
                quote!(#[serde(default)])
            }
            _ if matches!(
                (owner, key),
                ("AcceptedGiftTypes", "gifts_from_channels")
                    | ("ChatAdministratorRights", "can_send_welcome_messages")
                    | ("Poll", "members_only" | "allows_revoting")
                    | ("PollOption", "persistent_id")
                    | ("PollAnswer", "option_persistent_ids")
            ) =>
            {
                quote!(#[serde(default)])
            }
            _ => quote!(),
        };
        let default_bool = !field.required
            && *ty == TypeKind::Boolean
            && (matches!(
                owner,
                "Message"
                    | "User"
                    | "PublicChatSupergroup"
                    | "BusinessBotRights"
                    | "SwitchInlineQueryChosenChat"
                    | "LinkPreviewOptions"
                    | "ForceReply"
                    | "ReplyKeyboardRemove"
                    | "ChatFullInfo"
                    | "ChatFullInfoPrivate"
                    | "ChatFullInfoPublicChannel"
                    | "ChatFullInfoPublicSupergroup"
                    | "ChatMemberUpdated"
                    | "ChatMemberAdministrator"
                    | "Sticker"
                    | "ReplyKeyboardMarkup"
                    | "BackgroundTypePattern"
                    | "BackgroundTypeWallpaper"
                    | "ChatBoostSourceGiveaway"
                    | "Checklist"
                    | "InputChecklist"
                    | "ExternalReplyInfo"
                    | "GiftInfo"
                    | "Giveaway"
                    | "GiveawayCompleted"
                    | "GiveawayWinners"
                    | "OwnedGiftRegular"
                    | "OwnedGiftUnique"
                    | "SuccessfulPayment"
                    | "TextQuote"
            ) || (owner == "ChatAdministratorRights" && key == "can_manage_direct_messages")
                || (owner == "KeyboardButtonRequestUsers" && key.starts_with("request_"))
                || (owner == "KeyboardButtonRequestChat"
                    && (key.starts_with("request_") || key == "bot_is_member"))
                || (owner.starts_with("InlineQueryResult") && key == "show_caption_above_media")
                || (matches!(key, "has_spoiler" | "show_caption_above_media")
                    && (owner.starts_with("InputMedia") || owner.starts_with("InputPaidMedia"))));
        let default_field = match (owner, key) {
            ("File", "file_path") | ("ReplyKeyboardMarkup", "input_field_placeholder") => {
                Some("String::is_empty")
            }
            ("InputSticker", "keywords") | ("TextQuote", "entities") => Some("Vec::is_empty"),
            _ => None,
        };
        let order_info =
            matches!((owner, key), ("SuccessfulPayment" | "PreCheckoutQuery", "order_info"));
        let reply_id = (owner, key) == ("ReplyParameters", "message_id");
        let quantity = (owner, key) == ("KeyboardButtonRequestUsers", "max_quantity");
        // The current constructors require these fields, but older updates may
        // lack the original gift ID or distinguish missing rights from a denial.
        let legacy_optional = matches!(
            (owner, key),
            (
                "ChatAdministratorRights",
                "can_post_stories" | "can_edit_stories" | "can_delete_stories"
            ) | ("UniqueGift", "gift_id")
        );
        let optional = legacy_optional
            || (!field.required
                && !default_bool
                && default_field.is_none()
                && !order_info
                && !quantity
                && !reply_id);
        let decl = if reply_id {
            quote!(#[serde(default, skip_serializing_if = "crate::wire::absent_message_id")] #visibility #id: #ty,)
        } else if quantity {
            quote!(#[serde(default = "crate::wire::one", skip_serializing_if = "crate::wire::is_one")] #visibility #id: #ty,)
        } else if default_bool {
            quote!(#[serde(default, skip_serializing_if = "std::ops::Not::not")] #visibility #id: bool,)
        } else if let Some(empty) = default_field {
            quote!(#[serde(default, skip_serializing_if = #empty)] #visibility #id: #ty,)
        } else if order_info {
            quote!(#[serde(default)] #visibility #id: #ty,)
        } else if optional {
            quote!(#[serde(default, skip_serializing_if = "Option::is_none")] #visibility #id: Option<#ty>,)
        } else {
            quote!(#visibility #id: #ty,)
        };
        let declaration = quote!(#doc #rename #attrs #decl);
        Ok(Self { id, optional, declaration })
    }
}

// Teloxide exposes small tagged objects as named enum fields. Keep the
// individual records usable too, including a lossless From conversion.
fn named_union(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let name = ident(&object.name)?;
    let docs = object.docs();
    let mut variants = TokenStream::new();
    let mut conversions = TokenStream::new();
    for variant in &object.variants {
        let Some(record) = variant.kind.reference().and_then(|n| schema.types.get(n)) else {
            return Err(format!("{name}: expected a named subtype"));
        };
        let tag = record
            .tag
            .as_ref()
            .filter(|t| t.key == "type")
            .ok_or_else(|| format!("{name}: missing type for {}", record.name))?;
        let wire = &tag.value;
        let ty = ident(&record.name)?;
        let variant = ident(&variant.name)?;
        let mut fields = TokenStream::new();
        let mut names = Vec::new();
        for field in record.fields.iter().filter(|field| field.name != tag.key) {
            let member = Member::with_visibility(&record.name, field, quote!())?;
            fields.extend(member.declaration);
            names.push(member.id);
        }
        let body = (!names.is_empty()).then(|| quote!({ #fields }));
        let init = (!names.is_empty()).then(|| quote!({ #(#names),* }));
        variants.extend(quote!(#[serde(rename = #wire)] #variant #body,));
        conversions.extend(quote! {
            impl From<crate::#ty> for #name {
                fn from(value: crate::#ty) -> Self {
                    let crate::#ty { #(#names),* } = value;
                    Self::#variant #init
                }
            }
        });
    }
    let comparisons = schema.comparisons(object.upload, object.members());
    let definition = quote! {
            #docs
            #[derive(Clone, Debug, #comparisons serde::Serialize, serde::Deserialize)]
            #[serde(tag = "type")]
            pub enum #name { #variants }
    };
    Ok(quote!(#definition #conversions))
}
