//! Telegram lists the fields for every passport element in a single record.
//! The type tag distinguishes several variants with identical fields.
use heck::ToUpperCamelCase;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{ident, NormalizedSchema, Object, TypeKind};

pub(super) fn generate(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let hash = object
        .fields
        .iter()
        .find(|f| f.name == "hash")
        .ok_or("missing EncryptedPassportElement.hash")?;
    if !hash.required || hash.kind != TypeKind::String {
        return Err("EncryptedPassportElement.hash must be a required string".into());
    }
    let elements = super::special::documented_variants(object, &["hash"], |field| {
        let (_, clause) = field.description.split_once("available ")?;
        if clause.contains("available only for ") || clause.contains("available if requested for ")
        {
            return None;
        }
        let scope = clause.split('.').next()?;
        if let Some(tags) = scope.strip_prefix("only for ") {
            Some((tags, true))
        } else {
            Some((scope.strip_prefix("if requested for ")?, false))
        }
    })?;
    let hash = super::Member::new(&object.name, hash)?.declaration;
    let docs = object.docs();
    let mut variants = TokenStream::new();
    let mut records = TokenStream::new();
    for (wire, fields) in elements {
        if fields.is_empty() {
            return Err(format!("no fields documented for EncryptedPassportElement.type {wire:?}"));
        }
        let variant = ident(&wire.to_upper_camel_case())?;
        let ty = format_ident!("EncryptedPassportElement{variant}");
        let record = Object {
            name: ty.to_string(),
            href: object.href.clone(),
            description: vec![format!("Fields of a `{wire}` passport element.")],
            fields,
            ..Default::default()
        };
        records.extend(super::record(&record, schema)?);
        // Keep the historical Rust pattern while spelling the wire tag correctly.
        let variant = if wire == "temporary_registration" {
            format_ident!("EncryptedPassportElement")
        } else {
            variant
        };
        variants.extend(quote!(#[serde(rename = #wire)] #variant(#ty),));
    }
    Ok(quote! {
        #docs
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
