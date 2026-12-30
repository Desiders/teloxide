//! Emit private attachment helpers in the methods crate. No upload trait or
//! request-specific code needs to be part of the public types crate.
use std::collections::BTreeSet;

use heck::ToSnakeCase;
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

use crate::{Field, NormalizedSchema, Object, TypeKind};

#[derive(Clone, Copy)]
enum Mode {
    Copy,
    Move,
}

impl Mode {
    fn function(self, name: &str) -> Ident {
        let prefix = match self {
            Self::Copy => "copy",
            Self::Move => "take",
        };
        format_ident!("{prefix}_{}", name.to_snake_case())
    }

    fn mutable(self) -> TokenStream {
        match self {
            Self::Copy => quote!(),
            Self::Move => quote!(mut),
        }
    }

    fn visit(self, kind: &TypeKind, value: TokenStream) -> TokenStream {
        match kind {
            TypeKind::InputFile => match self {
                Self::Copy => quote!(into(types::InputFile::clone(#value).into());),
                // Core serializes the payload before moving the attachments.
                // Only a placeholder remains in the discarded request.
                Self::Move => quote!(into(std::mem::replace(
                    #value,
                    types::InputFile::file_id(types::FileId::default()),
                ).into());),
            },
            TypeKind::Array(item) => {
                let inner = self.visit(item, quote!(item));
                quote!(for item in #value { #inner })
            }
            TypeKind::Boxed(inner) => self.visit(inner, value),
            TypeKind::Telegram(name) => {
                let function = self.function(name);
                quote!(attachments::#function(#value, into);)
            }
            _ => unreachable!("only file-bearing fields are traversed"),
        }
    }

    fn fields(self, fields: &[Field], base: TokenStream) -> TokenStream {
        let mutable = self.mutable();
        fields
            .iter()
            .filter(|field| field.upload)
            .map(|field| {
                let name = crate::ident(&field.name).expect("validated field");
                let value = quote!(&#mutable #base.#name);
                if field.required {
                    self.visit(&field.kind, value)
                } else {
                    let visit = self.visit(&field.kind, quote!(item));
                    quote!(if let Some(item) = #value { #visit })
                }
            })
            .collect()
    }

    fn helper(self, object: &Object) -> TokenStream {
        let ty = format_ident!("{}", object.name);
        let function = self.function(&object.name);
        let mutable = self.mutable();
        let body = if object.variants.is_empty() {
            self.fields(&object.fields, quote!(value))
        } else {
            let arms = object.variants.iter().map(|variant| {
                let name = format_ident!("{}", variant.name);
                if variant.upload {
                    let visit = self.visit(&variant.kind, quote!(item));
                    quote!(types::#ty::#name(item) => { #visit })
                } else {
                    quote!(types::#ty::#name(_) => {})
                }
            });
            quote!(match value { #(#arms)* })
        };
        quote! {
            pub(super) fn #function(value: &#mutable types::#ty, into: &mut dyn FnMut(teloxide_core::types::InputFile)) {
                #body
            }
        }
    }
}

pub(crate) fn helpers(schema: &NormalizedSchema) -> TokenStream {
    // Limit helpers to types reachable from actual requests. Cyclic types
    // reference their own helper instead of expanding recursively.
    let mut pending = schema
        .methods
        .iter()
        .flat_map(|m| &m.fields)
        .filter(|f| f.upload)
        .filter_map(|f| f.kind.reference())
        .collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    let mut functions = TokenStream::new();
    while let Some(name) = pending.pop() {
        if name == "InputFile" || !seen.insert(name) {
            continue;
        }
        let object = &schema.types[name];
        pending
            .extend(object.fields.iter().filter(|f| f.upload).filter_map(|f| f.kind.reference()));
        pending
            .extend(object.variants.iter().filter(|v| v.upload).filter_map(|v| v.kind.reference()));
        functions.extend(Mode::Copy.helper(object));
        functions.extend(Mode::Move.helper(object));
    }
    if functions.is_empty() {
        return quote!();
    }
    quote! {
        mod attachments {
            use super::{attachments, types};
            #functions
        }
    }
}

pub(crate) fn payload(payload: &Ident, fields: &[Field]) -> TokenStream {
    let copy = Mode::Copy.fields(fields, quote!(self));
    let take = Mode::Move.fields(fields, quote!(self));
    quote! {
        impl MultipartPayload for #payload {
            fn copy_files(&self, into: &mut dyn FnMut(teloxide_core::types::InputFile)) { #copy }
            fn move_files(&mut self, into: &mut dyn FnMut(teloxide_core::types::InputFile)) { #take }
        }
    }
}
