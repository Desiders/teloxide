//! Compile core's adaptors against the generated Requester. Their queues,
//! caches and request futures are private to core. Only the forwarding
//! implementations depend on the exact set of Bot API methods.
use proc_macro2::{Ident, TokenStream};
use quote::quote;
use syn::{ImplItem, Item, UseTree};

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

// Keep core's get_me implementation and futures. Only the forwarding
// macro and its imports depend on the original Requester signatures.
fn cache_me(forward: TokenStream) -> Result<Vec<Item>, String> {
    let mut items =
        source("cache_me", include_str!("../../teloxide-core/src/adaptors/cache_me.rs"))?;
    items.retain(|item| match item {
        Item::Macro(_) => false,
        Item::Use(u) => !matches!(&u.tree, UseTree::Path(p) if p.ident == "url"),
        _ => true,
    });
    let requester = items
        .iter_mut()
        .find_map(|item| {
            let Item::Impl(block) = item else { return None };
            let (_, path, _) = block.trait_.as_ref()?;
            path.is_ident("Requester").then_some(block)
        })
        .ok_or("core: missing Requester impl for CacheMe")?;
    requester.items.retain(|i| !matches!(i, ImplItem::Macro(_)));
    requester.items.push(ImplItem::Verbatim(forward));
    Ok(items)
}

fn download(adaptor: Ident) -> TokenStream {
    quote! {
        impl<B: crate::net::Download> crate::net::Download for #adaptor<B> {
            type Err<'dst> = B::Err<'dst>;
            type Fut<'dst> = B::Fut<'dst>;
            type StreamErr = B::StreamErr;
            type Stream = B::Stream;

            fn download_file<'dst>(
                &self,
                path: &'dst str,
                destination: &'dst mut (dyn tokio::io::AsyncWrite + Unpin + std::marker::Send),
            ) -> Self::Fut<'dst> {
                self.inner().download_file(path, destination)
            }

            fn download_file_stream(&self, path: &str) -> Self::Stream {
                self.inner().download_file_stream(path)
            }
        }
    }
}

pub(super) fn generate(
    cache: TokenStream,
    throttle: TokenStream,
    bounds: TokenStream,
) -> Result<Vec<(String, TokenStream)>, String> {
    let cache = cache_me(cache)?;
    let cache_download = download(syn::parse_quote!(CacheMe));
    let throttle_download = download(syn::parse_quote!(Throttle));
    // Keep the worker, request, settings and lock as ordinary Rust modules.
    // Replace the single module which lists core's methods and Clone bounds.
    let mut root =
        source("throttle", include_str!("../../teloxide-core/src/adaptors/throttle.rs"))?;
    let index = root
        .iter()
        .position(|i| matches!(i, Item::Mod(m) if m.ident == "requester_impl"))
        .ok_or("core: missing throttle::requester_impl")?;
    root.remove(index);

    for item in &mut root {
        if let Item::Mod(module) = item {
            let path = format!("../../../teloxide-core/src/adaptors/throttle/{}.rs", module.ident);
            module.attrs.push(syn::parse_quote!(#[path = #path]));
        }
    }

    Ok(vec![
        (
            "cache_me".into(),
            quote! {
                #(#cache)*
                #cache_download
            },
        ),
        (
            "throttle".into(),
            quote! {
                #(#root)*
                use std::sync::Arc;
                use crate::requests::HasPayload;

                impl<B> Throttle<B> {
                    fn wrap_request<R: HasPayload>(
                        &self,
                        request: R,
                        chat_id: fn(&R::Payload) -> ChatIdHash,
                    ) -> ThrottlingRequest<R> {
                        ThrottlingRequest {
                            request: Arc::new(request),
                            chat_id,
                            worker: self.queue.clone(),
                        }
                    }
                }
                impl<B: Requester> Requester for Throttle<B>
                where #bounds
                {
                    type Err = B::Err;
                    #throttle
                }
                #throttle_download
            },
        ),
    ])
}
