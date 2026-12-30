//! Keep the framework's filters, names and dptree implementations. The two
//! lists that depend on the Bot API must be updated together. In particular,
//! dptree intersects the selected update kinds with the handler's full set.
use std::collections::BTreeMap;

use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{punctuated::Punctuated, Expr, ExprTuple, ImplItem, Item, Token};

use crate::{ident, parser::message::split_message, NormalizedSchema};

pub(super) fn generate(schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let update = schema.types.get("Update").ok_or("missing Update")?;
    let mut filters = syn::parse_file(include_str!("../../teloxide/src/dispatching/filter_ext.rs"))
        .map_err(|e| e.to_string())?;
    let messages = invocation(&mut filters, "define_message_ext")?;
    if let Some(message) = schema.types.get("Message") {
        let parts = split_message(message)?;
        let known = projections(messages)?;
        for field in parts.events.into_iter().chain(parts.media.into_iter().map(|m| m.field)) {
            let getter = crate::parser::message::getter_name(&field.name)?;
            if !known.contains_key(&getter) {
                let filter = format_ident!("filter_{getter}");
                messages.tokens.extend(quote!((#filter, Message::#getter),));
            }
        }
    }

    // Existing projections can have names that differ from their wire keys,
    // such as filter_message_reaction_updated. Use the current schema for
    // membership so removed variants leave no stale match arms.
    let methods = invocation(&mut filters, "define_update_ext")?;
    let known = projections(methods)?;
    methods.tokens = TokenStream::new();
    let mut variants = Vec::new();
    for (field, variant) in update.update_variants()? {
        let filter = match known.get(&variant) {
            Some(original) => original.clone(),
            None => ident(&format!("filter_{}", field.name))?,
        };
        methods.tokens.extend(quote!((#filter, UpdateKind::#variant, #variant),));
        variants.push(variant);
    }

    let mut description =
        syn::parse_file(include_str!("../../teloxide/src/dispatching/handler_description.rs"))
            .map_err(|e| e.to_string())?;
    description.items.retain(|i| !matches!(i, Item::Mod(m) if m.ident == "tests"));
    let full_set = description
        .items
        .iter_mut()
        .filter_map(|i| match i {
            Item::Impl(i) => Some(i.items.iter_mut()),
            _ => None,
        })
        .flatten()
        .find_map(|i| match i {
            ImplItem::Fn(f) if f.sig.ident == "full_set" => Some(f),
            _ => None,
        })
        .ok_or("missing EventKind::full_set in teloxide")?;
    full_set.block = syn::parse_quote!({
        [#(Kind(AllowedUpdate::#variants)),*].into_iter().collect()
    });

    // Inline only the module declarations on the way to the two generated
    // modules. Every other module still resolves directly to teloxide/src.
    let mut framework = items(include_str!("../../teloxide/src/lib.rs"))?;
    let mut dispatching = items(include_str!("../../teloxide/src/dispatching.rs"))?;
    inline(&mut dispatching, "filter_ext", quote!(#filters))?;
    inline(&mut dispatching, "handler_description", quote!(#description))?;
    inline(&mut framework, "dispatching", quote!(#(#dispatching)*))?;
    Ok(quote! {
        #[path = "../../teloxide/src"]
        mod framework { #(#framework)* }
        pub use framework::*;
    })
}

fn items(source: &str) -> Result<Vec<Item>, String> {
    syn::parse_file(source).map(|file| file.items).map_err(|e| e.to_string())
}

fn inline(items: &mut [Item], name: &str, body: TokenStream) -> Result<(), String> {
    for item in items {
        if let Item::Mod(module) = item {
            if module.ident == name {
                module.semi = None;
                module.content = Some((Default::default(), vec![Item::Verbatim(body)]));
                return Ok(());
            }
        }
    }
    Err(format!("missing teloxide module {name}"))
}

fn invocation<'a>(file: &'a mut syn::File, name: &str) -> Result<&'a mut syn::Macro, String> {
    file.items
        .iter_mut()
        .find_map(|item| match item {
            Item::Macro(m) if m.mac.path.is_ident(name) => Some(&mut m.mac),
            _ => None,
        })
        .ok_or_else(|| format!("missing {name}! in teloxide"))
}

// Both macros take a list of (filter, projection, ...) tuples.
fn projections(mac: &syn::Macro) -> Result<BTreeMap<Ident, Ident>, String> {
    let entries = mac
        .parse_body_with(Punctuated::<ExprTuple, Token![,]>::parse_terminated)
        .map_err(|e| format!("invalid teloxide filter list: {e}"))?;
    entries
        .iter()
        .map(|entry| {
            let Some(Expr::Path(path)) = entry.elems.get(1) else {
                return Err("expected a filter projection".to_owned());
            };
            let Some(Expr::Path(filter)) = entry.elems.first() else {
                return Err("expected a filter name".to_owned());
            };
            let name = filter.path.get_ident().ok_or("expected a filter identifier")?;
            Ok((path.path.segments.last().unwrap().ident.clone(), name.clone()))
        })
        .collect()
}
