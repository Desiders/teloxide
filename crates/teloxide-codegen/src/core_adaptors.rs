//! Compile core's adaptors against the generated Requester. Their queues,
//! caches and request futures are private to core. Only the forwarding
//! implementations depend on the exact set of Bot API methods.
use proc_macro2::{Ident, TokenStream};
use quote::quote;
use syn::{ImplItem, Item, TraitItem, UseTree};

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
    let text = text.replace("teloxide_core::", "teloxide_methods::");
    syn::parse_file(&text).map(|file| file.items).map_err(|e| format!("core {name}: {e}"))
}

// Keep the runtime and hand-written methods (notably CacheMe::get_me).
// The forwarding macros and their imports refer to the old signatures.
fn forwarding(
    name: &str,
    text: &str,
    imports: syn::ItemUse,
    forward: TokenStream,
) -> Result<Vec<Item>, String> {
    let mut items = source(name, text)?;
    items.retain(|item| match item {
        Item::Macro(_) => false,
        Item::Use(u) => !matches!(&u.tree, UseTree::Path(p)
            if p.ident == "url" || p.ident == "reqwest" || p.ident == "crate"),
        _ => true,
    });
    items.insert(0, Item::Use(imports));
    let requester = items
        .iter_mut()
        .find_map(|item| {
            let Item::Impl(block) = item else { return None };
            let (_, path, _) = block.trait_.as_ref()?;
            path.is_ident("Requester").then_some(block)
        })
        .ok_or_else(|| format!("core {name}: missing Requester impl"))?;
    requester.items.retain(|i| !matches!(i, ImplItem::Macro(_)));
    requester.items.push(ImplItem::Verbatim(forward));
    Ok(items)
}

const TRACE: &str = include_str!("../../teloxide-core/src/adaptors/trace.rs");

pub(super) fn trace(forward: TokenStream) -> Result<TokenStream, String> {
    let items = forwarding(
        "trace",
        TRACE,
        syn::parse_quote!(
            use crate::requests::{HasPayload, Output, Payload, Request, Requester};
        ),
        forward,
    )?;
    Ok(quote!(#(#items)*))
}

// Keep the original formatting and documentation inside the bitflags! block.
pub(crate) fn trace_settings() -> Result<String, String> {
    let (_, body) = TRACE.split_once("bitflags::bitflags! {").ok_or("core: missing trace flags")?;
    let (body, _) = body.split_once("\n}").ok_or("core: unterminated trace flags")?;
    let body = body.replace("teloxide_core::", "teloxide_methods::");
    Ok(format!("\nbitflags::bitflags! {{{body}\n}}\n"))
}

pub(super) fn erased(
    forward: TokenStream,
    dynamic: TokenStream,
    erase_impl: TokenStream,
) -> Result<TokenStream, String> {
    let mut items = forwarding(
        "erased",
        include_str!("../../teloxide-core/src/adaptors/erased.rs"),
        syn::parse_quote! {
            use crate::{
                errors::AsResponseParameters,
                payloads,
                requests::{HasPayload, Output, Payload, Request, Requester},
            };
        },
        forward,
    )?;
    for item in &mut items {
        match item {
            Item::Trait(t) if t.ident == "ErasableRequester" => {
                t.items.retain(|item| matches!(item, TraitItem::Type(_)));
                t.items.push(TraitItem::Verbatim(dynamic.clone()));
            }
            Item::Impl(i)
                if i.trait_.as_ref().is_some_and(|(_, p, _)| {
                    p.segments.last().is_some_and(|s| s.ident == "ErasableRequester")
                }) =>
            {
                i.items.retain(|item| matches!(item, ImplItem::Type(_)));
                i.items.push(ImplItem::Verbatim(erase_impl.clone()));
            }
            _ => {}
        }
    }
    Ok(quote!(#(#items)*))
}

pub(super) fn download(adaptor: Ident) -> TokenStream {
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
    let cache = forwarding(
        "cache_me",
        include_str!("../../teloxide-core/src/adaptors/cache_me.rs"),
        syn::parse_quote! {
            use crate::{payloads::GetMe, requests::{HasPayload, Request, Requester}, types::Me};
        },
        cache,
    )?;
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
            "adaptors/cache_me".into(),
            quote! {
                #(#cache)*
                #cache_download
            },
        ),
        (
            "adaptors/throttle".into(),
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
