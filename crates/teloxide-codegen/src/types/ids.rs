// Telegram describes these identifiers as ordinary integers and strings.
// Keep the wrappers and conversions even if a field disappears from the API.
use heck::ToSnakeCase;
use proc_macro2::TokenStream;
use quote::quote;

use crate::ident;

const IDS: &[(&str, &str)] = &[
    ("ChatId", "i64"),
    ("UserId", "u64"),
    ("StoryId", "u64"),
    ("RequestId", "i32"),
    ("ChecklistTaskId", "i32"),
    ("UpdateId", "u32"),
    ("BoostId", "String"),
    ("BusinessConnectionId", "String"),
    ("CallbackQueryId", "String"),
    ("CustomEmojiId", "String"),
    ("EffectId", "String"),
    ("FileId", "String"),
    ("FileUniqueId", "String"),
    ("GiftId", "String"),
    ("InlineQueryId", "String"),
    ("MediaGroupId", "String"),
    ("OwnedGiftId", "String"),
    ("PollId", "String"),
    ("PreCheckoutQueryId", "String"),
    ("ShippingQueryId", "String"),
    ("TelegramTransactionId", "String"),
];

pub(super) fn generate() -> Result<Vec<(String, TokenStream)>, String> {
    IDS.iter().map(|&(name, inner)| Ok((name.to_snake_case(), identifier(name, inner)?))).collect()
}

pub(super) fn identifier(name: &str, inner: &str) -> Result<TokenStream, String> {
    let name = ident(name)?;
    let inner = ident(inner)?;
    let copy = (inner != "String").then(|| quote!(Copy,));
    let wire = (name == "MessageId").then(|| {
        quote! {
            #[serde(from = "crate::ids::MessageIdObject", into = "crate::ids::MessageIdObject")]
        }
    });
    let strings = (inner == "String").then(|| {
        quote! {
            impl From<String> for #name {
                fn from(id: String) -> Self {
                    Self(id)
                }
            }

            impl From<&str> for #name {
                fn from(id: &str) -> Self {
                    Self(id.to_owned())
                }
            }
        }
    });
    Ok(quote! {
        use derive_more::Display;
        use serde::{Deserialize, Serialize};
        use teloxide_core::types as core;

        #[derive(Clone, #copy Debug, Default, Display, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        #wire
        pub struct #name(pub #inner);

        impl From<core::#name> for #name {
            fn from(id: core::#name) -> Self {
                Self(id.0)
            }
        }

        impl From<#name> for core::#name {
            fn from(id: #name) -> Self {
                Self(id.0)
            }
        }

        #strings
    })
}
