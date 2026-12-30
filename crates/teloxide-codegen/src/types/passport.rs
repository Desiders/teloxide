//! Telegram repeats message and source on each error. Keep these fields on
//! the outer record and restrict the element type for each error source.
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{ident, NormalizedSchema, Object, TypeKind};

pub(super) fn generate(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let mut variants = TokenStream::new();
    let mut records = TokenStream::new();
    for variant in &object.variants {
        let name = variant.kind.reference().ok_or("expected a Passport error record")?;
        let original = &schema.types[name];
        let source = original
            .tag
            .as_ref()
            .filter(|tag| tag.key == "source")
            .ok_or_else(|| format!("{name} has no source tag"))?;
        let wire = &source.value;
        let kind = ident(&variant.name)?;
        let ty = ident(name)?;
        let element = format_ident!("{ty}Type");
        let choices = match wire.as_str() {
            "data" => quote!(
                PersonalDetails,
                Passport,
                DriverLicense,
                IdentityCard,
                InternalPassport,
                Address
            ),
            "front_side" | "selfie" => {
                quote!(Passport, DriverLicense, IdentityCard, InternalPassport)
            }
            "reverse_side" => quote!(DriverLicense, IdentityCard),
            "file" | "files" => quote!(
                UtilityBill,
                BankStatement,
                RentalAgreement,
                PassportRegistration,
                TemporaryRegistration
            ),
            "translation_file" | "translation_files" => quote!(
                Passport,
                DriverLicense,
                IdentityCard,
                InternalPassport,
                UtilityBill,
                BankStatement,
                RentalAgreement,
                PassportRegistration,
                TemporaryRegistration
            ),
            "unspecified" => quote!(
                DataField,
                FrontSide,
                ReverseSide,
                Selfie,
                File,
                Files,
                TranslationFile,
                TranslationFiles,
                Unspecified
            ),
            _ => {
                return Err(format!("unknown passport source {wire}, review allowed element types"))
            }
        };
        let mut fields = original.fields.clone();
        fields.retain(|field| !matches!(field.name.as_str(), "message" | "source"));
        let field = fields
            .iter_mut()
            .find(|f| f.name == "type")
            .ok_or_else(|| format!("{name} has no type"))?;
        field.kind = TypeKind::Telegram(element.to_string());
        let record = super::record(
            &Object {
                name: name.into(),
                fields,
                description: original.description.clone(),
                href: original.href.clone(),
                ..Default::default()
            },
            schema,
        )?;
        variants.extend(quote!(#[serde(rename = #wire)] #kind(#ty),));
        records.extend(quote! {
            #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
            #[serde(rename_all = "snake_case")]
            pub enum #element { #choices }
            #record
        });
    }
    Ok(quote! {
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct PassportElementError {
            pub message: String,
            #[serde(flatten)]
            pub kind: PassportElementErrorKind,
        }
        impl PassportElementError {
            pub fn new(message: impl Into<String>, kind: PassportElementErrorKind) -> Self {
                Self { message: message.into(), kind }
            }
            #[must_use]
            pub fn message(self, message: impl Into<String>) -> Self {
                Self { message: message.into(), ..self }
            }
            #[must_use]
            pub fn kind(self, kind: PassportElementErrorKind) -> Self {
                Self { kind, ..self }
            }
        }
        #[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "source")]
        pub enum PassportElementErrorKind { #variants }
        #records
    })
}
