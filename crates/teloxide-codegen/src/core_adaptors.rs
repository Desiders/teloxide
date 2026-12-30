//! Compile core's adaptors against the generated Requester. Their queues,
//! caches and request futures are private to core. Only the forwarding
//! implementations depend on the exact set of Bot API methods.
use proc_macro2::TokenStream;
use quote::quote;
use syn::Item;

use crate::{parser::Method, TypeKind};

pub(super) fn throttled(method: &Method) -> bool {
    ["send", "forward", "copy"].iter().any(|prefix| method.wire_name.starts_with(prefix))
        && matches!(method.output.reference(), Some("Message" | "MessageId"))
        && method.fields.iter().any(|f| {
            f.name == "chat_id"
                && f.required
                && matches!(f.kind, TypeKind::Scalar("ChatId" | "Recipient"))
        })
}

fn source(name: &str, text: &str) -> Result<Vec<Item>, String> {
    syn::parse_file(text).map(|file| file.items).map_err(|e| format!("core {name}: {e}"))
}

fn core_macro(source_file: &str, name: &str) -> Result<syn::ItemMacro, String> {
    source(name, source_file)?
        .into_iter()
        .find_map(|item| match item {
            Item::Macro(m) if m.ident.as_ref().is_some_and(|id| id == name) => Some(m),
            _ => None,
        })
        .ok_or_else(|| format!("core: missing {name} macro"))
}

pub(super) fn generate(
    cache: TokenStream,
    throttle: TokenStream,
    bounds: TokenStream,
) -> Result<TokenStream, String> {
    let download =
        core_macro(include_str!("../../teloxide-core/src/local_macros.rs"), "download_forward")?;
    // The core hook constructs ThrottlingRequest, including the late-bound
    // chat lookup. Keep working with the final payload after all setters.
    let wrap = core_macro(
        include_str!("../../teloxide-core/src/adaptors/throttle/requester_impl.rs"),
        "f",
    )?;
    // Keep the worker, request, settings and lock as ordinary Rust modules.
    // Replace the single module which lists core's methods and Clone bounds.
    let mut root =
        source("throttle", include_str!("../../teloxide-core/src/adaptors/throttle.rs"))?;
    let index = root
        .iter()
        .position(|i| matches!(i, Item::Mod(m) if m.ident == "requester_impl"))
        .ok_or("core: missing throttle::requester_impl")?;
    root.remove(index);

    Ok(quote! {
        #[cfg(any(feature = "cache_me", feature = "throttle"))]
        #[path = "../../teloxide-core/src/adaptors"]
        mod core_adaptors {
            #download

            #[cfg(feature = "cache_me")]
            #[allow(unused_imports)]
            pub mod cache_me {
                use crate::{types, game_score};
                // CacheMe implements get_me itself. Use its forwarding hooks
                // for the rest of the generated API, including new methods.
                macro_rules! requester_forward {
                    ($($method:ident),* $(,)? => $body:ident, $ty:ident) => {
                        #cache
                    };
                }
                include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../teloxide-core/src/adaptors/cache_me.rs"));
            }

            #[cfg(feature = "throttle")]
            pub mod throttle {
                #(#root)*
                use std::sync::Arc;
                use crate::{types, game_score, requests::HasPayload};
                #wrap
                impl<B: Requester> Requester for Throttle<B>
                where #bounds
                {
                    type Err = B::Err;
                    #throttle
                }
                download_forward! { B Throttle<B> { this => this.inner() } }
            }
        }
    })
}
