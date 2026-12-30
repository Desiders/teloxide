//! Emit enums from normalized variants. Only unit variants need a tag on
//! the enum itself. Each concrete record already carries its own tag.
use proc_macro2::TokenStream;
use quote::quote;

use crate::{ident, parser::VariantKind, NormalizedSchema, Object, TypeKind};

pub(crate) fn generate(object: &Object, schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let name = ident(&object.name)?;
    let docs = object.docs();
    let mut units = TokenStream::new();
    let has_units = object.variants.iter().any(|v| matches!(v.discriminator, VariantKind::Unit(_)));
    let mut variants = TokenStream::new();
    let mut conversions = TokenStream::new();
    let mut dispatch = TokenStream::new();
    let mut media = TokenStream::new();
    let mut external = false;
    let reply = object.name == "ExternalReplyInfoKind";
    for variant in &object.variants {
        let variant_name = ident(&variant.name)?;
        let ty = &variant.kind;
        let (inner, wrap) = match ty {
            TypeKind::Boxed(inner) => (&**inner, quote!(Box::new(value))),
            _ => (ty, quote!(value)),
        };
        if let VariantKind::Unit(tag) = &variant.discriminator {
            units.extend(quote!(#[serde(rename = #tag)] #variant_name,));
            conversions.extend(quote! {
                impl From<#inner> for #name {
                    fn from(_: #inner) -> Self { Self::#variant_name }
                }
            });
            dispatch.extend(quote! {
                if value.get("type").and_then(serde_json::Value::as_str) == Some(#tag) {
                    return Ok(Self::#variant_name);
                }
            });
            continue;
        }
        if let VariantKind::Field(key) = &variant.discriminator {
            external = true;
            variants.extend(quote!(#[serde(rename = #key)]));
            if object.name == "InputRichMessageKind" {
                let method = ident(key)?;
                conversions.extend(quote! {
                    impl crate::InputRichMessage {
                        #[must_use]
                        pub fn #method(value: impl Into<#ty>) -> Self {
                            Self::new(#name::#variant_name(value.into()))
                        }
                    }
                });
            }
        } else {
            conversions.extend(quote! {
                impl From<#inner> for #name {
                    fn from(value: #inner) -> Self { Self::#variant_name(#wrap) }
                }
            });
        }
        if has_units {
            variants.extend(quote!(#[serde(untagged)]));
        }
        variants.extend(quote!(#variant_name(#ty),));
        if matches!(object.name.as_str(), "InputMedia" | "InputPaidMedia") {
            media.extend(quote!(#name::#variant_name(value) => value.media,));
        }
        let test = match &variant.discriminator {
            VariantKind::PlainText => quote!(value.is_string()),
            VariantKind::Array => quote!(value.is_array()),
            VariantKind::Tagged(tag, cache) => {
                let key = &tag.key;
                let tag = &tag.value;
                let cached = cache.as_ref().map(|file| quote!(&& value.get(#file).is_some()));
                quote!(value.get(#key).and_then(serde_json::Value::as_str) == Some(#tag) #cached)
            }
            VariantKind::Field(key) if reply => {
                dispatch.extend(quote! {
                    if let Some(value) = fields.remove(#key) {
                        return serde_json::from_value(value).map(Self::#variant_name).map_err(serde::de::Error::custom);
                    }
                });
                continue;
            }
            VariantKind::Field(_) | VariantKind::Untagged | VariantKind::Unit(_) => continue,
        };
        dispatch.extend(quote! {
            if #test {
                return serde_json::from_value(value).map(Self::#variant_name).map_err(serde::de::Error::custom);
            }
        });
    }
    if !media.is_empty() {
        conversions.extend(quote! {
            impl From<#name> for crate::InputFile {
                /// Extract the primary media file, discarding any cover or thumbnail.
                fn from(value: #name) -> Self {
                    match value { #media }
                }
            }
        });
    }
    if reply {
        // Telegram omits the media key entirely for a plain text reply.
        variants.extend(quote!(
            #[serde(untagged)]
            Empty {},
        ));
    }
    let comparisons = schema.comparisons(object.upload, object.members());
    let attr = if has_units {
        quote!(#[serde(tag = "type")])
    } else if external {
        quote!()
    } else {
        quote!(#[serde(untagged)])
    };
    let deserialize = dispatch.is_empty().then(|| quote!(serde::Deserialize,));
    let custom = (!dispatch.is_empty()).then(|| {
        let error = format!("unrecognized {name} variant");
        let read = if reply {
            quote! {
                let mut fields = <serde_json::Map<String, serde_json::Value> as serde::Deserialize>::deserialize(deserializer)?;
                if fields.is_empty() {
                    return Ok(Self::Empty {});
                }
            }
        } else {
            quote! {
                let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
            }
        };
        quote! {
            impl<'de> serde::Deserialize<'de> for #name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    #read
                    #dispatch
                    Err(serde::de::Error::custom(#error))
                }
            }
        }
    });
    Ok(quote! {
        #docs
        #[derive(Clone, Debug, #comparisons #deserialize serde::Serialize)]
        #attr
        pub enum #name { #units #variants }
        #custom
        #conversions
    })
}
