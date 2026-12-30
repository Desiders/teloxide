//! All adaptors forward the very same signature as Requester. A payload is
//! also the concrete, object-safe argument list for an erased requester.
use proc_macro2::{Ident, TokenStream};
use quote::quote;

#[derive(Default)]
pub(super) struct Forwarding {
    cache: TokenStream,
    throttle: TokenStream,
    throttle_bounds: TokenStream,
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
        throttled: bool,
    ) {
        let call = quote!(Requester::#function(self.inner(), #(#args),*));
        self.pointer.extend(quote! {
            type #payload = B::#payload;
            #signature { Requester::#function(&**self, #(#args),*) }
        });
        let forward = quote! {
            type #payload = B::#payload;
            #signature { #call }
        };
        if function != "get_me" {
            self.cache.extend(forward.clone());
        }
        if throttled {
            self.throttle_bounds.extend(quote!(B::#payload: Clone + Send + Sync + 'static,));
            self.throttle.extend(quote! {
                type #payload = ThrottlingRequest<B::#payload>;
                #signature { self.wrap_request(#call, |p| (&p.chat_id).into()) }
            });
        } else {
            self.throttle.extend(forward.clone());
        }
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
            self.parse_mode.extend(forward);
        }
        self.trace.extend(quote! {
            type #payload = TraceRequest<B::#payload>;
            #signature { TraceRequest { inner: #call, settings: self.settings() } }
        });
        let result = quote!(ErasedRequest<'a, payloads::#payload, Self::Err>);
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

    pub fn render(self) -> Result<Vec<(String, TokenStream)>, String> {
        let Self {
            cache,
            throttle,
            throttle_bounds,
            pointer,
            parse_mode,
            clone_bounds,
            trace,
            erased,
            dynamic,
            erase_impl,
        } = self;
        let mut files = crate::core_adaptors::generate(cache, throttle, throttle_bounds)?;
        for (name, ty) in [
            ("requester_ref", quote!(&B)),
            ("requester_mut", quote!(&mut B)),
            ("requester_box", quote!(Box<B>)),
            ("requester_arc", quote!(std::sync::Arc<B>)),
            ("requester_rc", quote!(std::rc::Rc<B>)),
        ] {
            files.push((
                format!("requests/{name}"),
                quote! {
                    use crate::Requester;

                    impl<B: Requester + ?Sized> Requester for #ty {
                        type Err = B::Err;
                        #pointer
                    }
                },
            ));
        }
        let download = crate::core_adaptors::download(syn::parse_quote!(DefaultParseMode));
        files.push((
            "adaptors/default_parse_mode".into(),
            quote! {
                use crate::{adaptors::{DefaultParseMode, DefaultParseModeRequest}, Requester};

                impl<B: Requester> Requester for DefaultParseMode<B>
                where #clone_bounds
                {
                    type Err = B::Err;
                    #parse_mode
                }
                #download
            },
        ));
        files.push(("adaptors/trace".into(), crate::core_adaptors::trace(trace)?));
        files.push((
            "adaptors/erased".into(),
            crate::core_adaptors::erased(erased, dynamic, erase_impl)?,
        ));
        Ok(files)
    }
}
