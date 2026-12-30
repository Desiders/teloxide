//! All adaptors forward the very same signature as Requester. A payload is
//! also the concrete, object-safe argument list for an erased requester.
use proc_macro2::{Ident, TokenStream};
use quote::quote;

#[derive(Default)]
pub(super) struct Forwarding {
    pointer: TokenStream,
    parse_mode: TokenStream,
    clone_bounds: TokenStream,
    trace: TokenStream,
    erased: TokenStream,
    dynamic: TokenStream,
    erase_impl: TokenStream,
}

impl Forwarding {
    pub fn push(
        &mut self,
        function: &Ident,
        payload: &Ident,
        signature: &TokenStream,
        args: &[Ident],
        formatted: bool,
    ) {
        let call = quote!(Requester::#function(self.inner(), #(#args),*));
        self.pointer.extend(quote! {
            type #payload = B::#payload;
            #signature { Requester::#function(&**self, #(#args),*) }
        });
        if formatted {
            self.clone_bounds.extend(quote!(B::#payload: Clone,));
            self.parse_mode.extend(quote! {
                type #payload = DefaultParseModeRequest<B::#payload>;
                #signature {
                    DefaultParseModeRequest {
                        inner: #call,
                        mode: self.parse_mode(),
                    }
                }
            });
        } else {
            self.parse_mode.extend(quote! {
                type #payload = B::#payload;
                #signature { #call }
            });
        }
        self.trace.extend(quote! {
            type #payload = TraceRequest<B::#payload>;
            #signature { TraceRequest::new(#call, self.settings()) }
        });
        let result = quote!(ErasedRequest<'a, payloads::#payload, E>);
        self.erased.extend(quote! {
            type #payload = #result;
            #signature { self.inner.#function(payloads::#payload::new(#(#args),*)) }
        });
        self.dynamic.extend(quote! {
            fn #function(&self, args: payloads::#payload) -> #result;
        });
        let arg = if args.is_empty() { quote!(_) } else { quote!(args) };
        self.erase_impl.extend(quote! {
            fn #function(&self, #arg: payloads::#payload) -> #result {
                Request::erase(Requester::#function(self, #(args.#args),*))
            }
        });
    }

    pub fn render(self) -> TokenStream {
        let Self { pointer, parse_mode, clone_bounds, trace, erased, dynamic, erase_impl } = self;
        quote! {
            mod forwarding {
                use super::*;
                use crate::adaptors::{DefaultParseMode, DefaultParseModeRequest};

                macro_rules! forward_pointer {
                    ($pointer:ty) => {
                        impl<B: Requester + ?Sized> Requester for $pointer {
                            type Err = B::Err;
                            #pointer
                        }
                    };
                }
                forward_pointer!(&B);
                forward_pointer!(&mut B);
                forward_pointer!(Box<B>);
                forward_pointer!(std::sync::Arc<B>);
                forward_pointer!(std::rc::Rc<B>);

                impl<B: Requester> Requester for DefaultParseMode<B>
                where #clone_bounds
                {
                    type Err = B::Err;
                    #parse_mode
                }

                #[cfg(feature = "trace_adaptor")]
                use crate::adaptors::{Trace, TraceRequest};
                #[cfg(feature = "trace_adaptor")]
                impl<B: Requester> Requester for Trace<B> {
                    type Err = B::Err;
                    #trace
                }

                #[cfg(feature = "erased")]
                use crate::adaptors::erased::{ErasedRequest, ErasedRequester};
                #[cfg(feature = "erased")]
                pub(crate) trait Erasable<'a, E> {
                    #dynamic
                }
                #[cfg(feature = "erased")]
                impl<'a, B: Requester<Err = E> + 'a, E> Erasable<'a, E> for B {
                    #erase_impl
                }
                #[cfg(feature = "erased")]
                impl<'a, E> Requester for ErasedRequester<'a, E>
                where E: std::error::Error + Send + teloxide_core::errors::AsResponseParameters
                {
                    type Err = E;
                    #erased
                }
            }
        }
    }
}
