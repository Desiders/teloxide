//! Telegram lists the fields for every passport element in a single record.
//! The type tag distinguishes several variants with identical fields.
use std::collections::BTreeSet;

use heck::ToUpperCamelCase;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{ident, NormalizedSchema, Object, TypeKind};

const DOCUMENT: &[&str] = &["data", "front_side", "selfie", "translation"];
const CARD: &[&str] = &["data", "front_side", "reverse_side", "selfie", "translation"];
const FILES: &[&str] = &["files", "translation"];
const ELEMENTS: &[(&str, &[&str])] = &[
    ("personal_details", &["data"]),
    ("passport", DOCUMENT),
    ("driver_license", CARD),
    ("identity_card", CARD),
    ("internal_passport", DOCUMENT),
    ("address", &["data"]),
    ("utility_bill", FILES),
    ("bank_statement", FILES),
    ("rental_agreement", FILES),
    ("passport_registration", FILES),
    ("temporary_registration", FILES),
    ("phone_number", &["phone_number"]),
    ("email", &["email"]),
];

pub(super) fn generate(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let field = |key: &str| {
        object
            .fields
            .iter()
            .find(|f| f.name == key)
            .ok_or_else(|| format!("missing EncryptedPassportElement.{key}"))
    };
    let tag = field("type")?;
    let hash = field("hash")?;
    if [tag, hash].iter().any(|f| !f.required || f.kind != TypeKind::String) {
        return Err("review EncryptedPassportElement type and hash".into());
    }
    let hash = super::Member::new(&object.name, hash)?.declaration;
    let docs = object.docs();
    let mut keys = BTreeSet::from(["type", "hash"]);
    let mut variants = TokenStream::new();
    let mut records = TokenStream::new();
    for &(wire, fields) in ELEMENTS {
        let variant = ident(&wire.to_upper_camel_case())?;
        let ty = format_ident!("EncryptedPassportElement{variant}");
        let mut record = Object {
            name: ty.to_string(),
            href: object.href.clone(),
            description: vec![format!("Fields of a `{wire}` passport element.")],
            ..Default::default()
        };
        for &key in fields {
            keys.insert(key);
            let mut field = field(key)?.clone();
            // These are only sent when requested by the bot.
            field.required |= !matches!(key, "selfie" | "translation");
            record.fields.push(field);
        }
        records.extend(super::record(&record, schema)?);
        // Keep the historical Rust pattern while spelling the wire tag correctly.
        let variant = if wire == "temporary_registration" {
            format_ident!("EncryptedPassportElement")
        } else {
            variant
        };
        variants.extend(quote!(#[serde(rename = #wire)] #variant(#ty),));
    }
    for field in &object.fields {
        if !keys.contains(field.name.as_str()) {
            return Err(format!(
                "classify EncryptedPassportElement.{} in types/encrypted.rs",
                field.name
            ));
        }
    }
    Ok(quote! {
        #[doc = #docs]
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct EncryptedPassportElement {
            #hash
            #[serde(flatten)]
            pub kind: EncryptedPassportElementKind,
        }
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "type")]
        #[allow(clippy::large_enum_variant)]
        pub enum EncryptedPassportElementKind { #variants }
        #records
    })
}
