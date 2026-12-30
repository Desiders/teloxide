//! Derive the default parse mode visitor from request fields and input objects.
use std::collections::{BTreeMap, BTreeSet};

use heck::ToUpperCamelCase;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::{ident, parser::VariantKind, Field, NormalizedSchema, TypeKind};

// A mode belongs to a particular text field. For example, a poll can have
// independent modes for its question, explanation and description.
fn defaults(schema: &NormalizedSchema, fields: &[Field]) -> TokenStream {
    let field = |key: &str| fields.iter().find(|f| f.name == key);
    let mut body = TokenStream::new();
    for slot in fields.iter().filter(|f| !f.required) {
        let (key, value) = match &slot.kind {
            TypeKind::Scalar("ParseMode") => (slot.name.as_str(), quote!(mode)),
            // A flattened choice (e.g. poll option formatting) stores the
            // parse mode and the explicit entities in the same Option.
            TypeKind::Telegram(name) if slot.flatten => {
                let Some(object) = schema.types.get(name) else { continue };
                let Some(variant) =
                    object.variants.iter().find(|v| v.kind == TypeKind::Scalar("ParseMode"))
                else {
                    continue;
                };
                let VariantKind::Field(key) = &variant.discriminator else { continue };
                let ty = &slot.kind;
                let variant = format_ident!("{}", variant.name);
                (key.as_str(), quote!(#ty::#variant(mode)))
            }
            _ => continue,
        };
        let text = match key.strip_suffix("_parse_mode") {
            Some(prefix) => field(prefix),
            None => ["caption", "text", "message_text", "title"].into_iter().find_map(field),
        };
        let Some(text) = text.filter(|f| f.kind == TypeKind::String) else { continue };
        let entities = field(&format!("{}_entities", text.name))
            .or_else(|| field("entities").filter(|_| key == "parse_mode"));
        let id = ident(&text.name).expect("validated field");
        let present = if text.required {
            quote!(!self.#id.is_empty())
        } else {
            quote!(self.#id.as_ref().is_some_and(|text| !text.is_empty()))
        };
        let guard = entities.map(|f| {
            let id = ident(&f.name).expect("validated field");
            quote!(&& self.#id.is_none())
        });
        let slot = ident(&slot.name).expect("validated field");
        body.extend(quote! {
            if #present #guard {
                self.#slot.get_or_insert(#value);
            }
        });
    }
    body
}

pub(crate) fn generate(schema: &NormalizedSchema) -> (TokenStream, BTreeSet<String>) {
    // Only inspect input types. Rich messages specify their format
    // explicitly and ignore captions on the media embedded in blocks.
    let mut pending = schema
        .methods
        .iter()
        .flat_map(|m| &m.fields)
        .filter_map(|f| f.kind.reference())
        .collect::<Vec<_>>();
    let mut inputs = BTreeMap::new();
    while let Some(name) = pending.pop() {
        let Some(object) = schema.types.get(name) else { continue };
        if name == "InputRichMessage" || inputs.insert(name, object).is_some() {
            continue;
        }
        pending.extend(object.members().filter_map(TypeKind::reference));
    }

    // Propagate from records with mode fields to their containers. Keep
    // references between implementations so cyclic schemas terminate.
    let mut records = BTreeMap::new();
    for (&name, object) in &inputs {
        let body = defaults(schema, &object.fields);
        if !body.is_empty() {
            records.insert(name, body);
        }
    }
    loop {
        let before = records.len();
        for (&name, object) in &inputs {
            if object.members().filter_map(TypeKind::reference).any(|ty| records.contains_key(ty)) {
                records.entry(name).or_default();
            }
        }
        if before == records.len() {
            break;
        }
    }

    let mut payloads = BTreeSet::new();
    let mut implementations = TokenStream::new();
    let visit = |kind: &TypeKind| kind.reference().is_some_and(|ty| records.contains_key(ty));
    let children = |fields: &[Field]| {
        let mut body = TokenStream::new();
        for field in fields.iter().filter(|f| visit(&f.kind)) {
            let name = ident(&field.name).expect("validated field");
            body.extend(quote!(self.#name.apply_parse_mode(mode);));
        }
        body
    };

    for method in &schema.methods {
        let mut body = defaults(schema, &method.fields);
        body.extend(children(&method.fields));
        if body.is_empty() {
            continue;
        }
        let name = format_ident!("{}", method.name.to_upper_camel_case());
        payloads.insert(name.to_string());
        implementations.extend(quote! {
            impl ApplyParseMode for super::#name {
                fn apply_parse_mode(&mut self, mode: types::ParseMode) { #body }
            }
        });
    }
    if payloads.is_empty() {
        return (TokenStream::new(), payloads);
    }

    for (&name, defaults) in &records {
        let object = inputs[name];
        let mut body = defaults.clone();
        body.extend(children(&object.fields));
        if !object.variants.is_empty() {
            let variants = object
                .variants
                .iter()
                .filter(|v| visit(&v.kind))
                .map(|v| format_ident!("{}", v.name))
                .collect::<Vec<_>>();
            if variants.len() == 1 && object.variants.len() > 1 {
                let variant = &variants[0];
                body.extend(quote! {
                    if let Self::#variant(item) = self { item.apply_parse_mode(mode); }
                });
            } else {
                let skip = (variants.len() < object.variants.len()).then(|| quote!(_ => {}));
                body.extend(quote! {
                    match self {
                        #(Self::#variants(item) => item.apply_parse_mode(mode),)*
                        #skip
                    }
                });
            }
        }
        let ty = format_ident!("{}", name);
        implementations.extend(quote! {
            impl ApplyParseMode for types::#ty {
                fn apply_parse_mode(&mut self, mode: types::ParseMode) { #body }
            }
        });
    }
    let helpers = quote! {
        mod default_parse_modes {
            use crate::{adaptors::ApplyParseMode, types};
            impl<T: ApplyParseMode> ApplyParseMode for Option<T> {
                fn apply_parse_mode(&mut self, mode: types::ParseMode) {
                    if let Some(item) = self { item.apply_parse_mode(mode); }
                }
            }
            impl<T: ApplyParseMode> ApplyParseMode for Vec<T> {
                fn apply_parse_mode(&mut self, mode: types::ParseMode) {
                    for item in self { item.apply_parse_mode(mode); }
                }
            }
            impl<T: ApplyParseMode> ApplyParseMode for Box<T> {
                fn apply_parse_mode(&mut self, mode: types::ParseMode) {
                    (**self).apply_parse_mode(mode);
                }
            }
            #implementations
        }
    };
    (helpers, payloads)
}
