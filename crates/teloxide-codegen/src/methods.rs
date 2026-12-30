//! Generate request payloads, setters and the Requester trait.
use std::collections::BTreeSet;

use heck::{ToSnakeCase, ToUpperCamelCase};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

use crate::{generator, ident, uploads, Field, NormalizedSchema, TypeKind};

pub(crate) fn generate(schema: &NormalizedSchema) -> Result<Vec<(String, TokenStream)>, String> {
    let (visitors, formatted) = crate::parse_mode::generate(schema);
    let mut forwarding = crate::adaptors::Forwarding::default();
    let mut files = Vec::new();
    let mut exports = TokenStream::new();
    let mut setters = Vec::new();
    let mut signatures = TokenStream::new();
    let mut implementations = TokenStream::new();
    let mut addon = TokenStream::new();
    let mut names = BTreeSet::new();

    for method in &schema.methods {
        let function = ident(&method.name.to_snake_case())?;
        if !names.insert(function.to_string()) {
            return Err(format!("duplicate method: {}", method.name));
        }
        let payload = ident(&method.name.to_upper_camel_case())?;
        let setter = format_ident!("{payload}Setters");
        let wire_name = &method.wire_name;
        let output = &method.output;
        let payload_docs = generator::docs(&method.description.join("\n\n"));
        let link = format!(" [Telegram documentation]({}).", method.href);
        let method_docs = format!(" For Telegram documentation see [`{payload}`].");
        let multipart = method.fields.iter().any(|field| field.upload);
        let Parameters {
            declarations,
            setters: fields,
            params,
            generics,
            inputs,
            args,
            addon_inputs,
            addon_args,
            init,
        } = Parameters::from_fields(
            wire_name,
            &payload,
            &method.fields,
            multipart.then_some(schema),
        )?;
        let request = if multipart { quote!(MultipartRequest) } else { quote!(JsonRequest) };
        let upload = multipart.then(|| uploads::payload(&payload, &method.fields));
        let setter_docs = format!(" Setters for [`{payload}`].");
        let legacy = legacy_setters(&method.name);
        let comparisons = schema.comparisons(multipart, method.fields.iter().map(|f| &f.kind));
        let default = args.is_empty().then(|| quote!(Default,));
        let timeout = (wire_name == "getUpdates").then(|| {
            quote! {
                fn timeout_hint(&self) -> Option<std::time::Duration> {
                    self.timeout.map(|secs| std::time::Duration::from_secs(secs.into()))
                }
            }
        });
        let multipart_trait = multipart.then(|| quote!(, MultipartPayload));
        files.push((
            format!("payloads/{function}"),
            quote! {
                use crate::requests::{HasPayload, Payload #multipart_trait};

                #payload_docs
                ///
                #[doc = #link]
                #[derive(Clone, Debug, #comparisons #default serde::Serialize)]
                #[must_use = "Requests do nothing unless sent"]
                pub struct #payload { #declarations }

                impl #payload {
                    #[allow(clippy::too_many_arguments)]
                    pub fn new(#(#params),*) -> Self {
                        Self { #(#init),* }
                    }
                }

                impl Payload for #payload {
                    type Output = #output;
                    const NAME: &'static str = #wire_name;
                    #timeout
                }

                #upload

                #[doc = #setter_docs]
                #[allow(clippy::wrong_self_convention)]
                pub trait #setter: HasPayload<Payload = #payload> + Sized {
                    #fields
                    #legacy
                }
                impl<P: HasPayload<Payload = #payload>> #setter for P {}
            },
        ));
        let execute = quote!(#request::new(self.clone(), #payload::new(#(#args),*)));

        let generics = (!generics.is_empty()).then(|| quote!(<#(#generics),*>));
        let signature = quote!(fn #function #generics (&self, #(#inputs),*) -> Self::#payload);
        forwarding.push(
            &function,
            &payload,
            &signature,
            &args,
            formatted.contains(&payload.to_string()),
            crate::core_adaptors::throttled(method),
        );
        signatures.extend(quote! {
            type #payload: Request<Payload = #payload, Err = Self::Err>;
            #[doc = #method_docs]
            #signature;
        });
        implementations.extend(quote! {
            type #payload = #request<#payload>;
            #signature { #execute }
        });
        addon.extend(quote! {
            #[doc = #method_docs]
            pub fn #function #generics (self, #(#addon_inputs),*) -> #request<#payload> {
                Requester::#function(self.0, #(#addon_args),*)
            }
        });
        exports.extend(quote! {
            mod #function;
            pub use #function::{#payload, #setter};
        });

        // Core retains two historical spellings that Telegram no longer lists.
        // Reuse the canonical types and request so the wire name stays current.
        let alias = match method.name.as_str() {
            "banChatMember" => Some("kickChatMember"),
            "getChatMemberCount" => Some("getChatMembersCount"),
            _ => None,
        };
        if let Some(alias) = alias {
            let legacy = ident(&alias.to_snake_case())?;
            let legacy_payload = ident(&alias.to_upper_camel_case())?;
            let legacy_setter = format_ident!("{legacy_payload}Setters");
            exports.extend(quote! {
                pub use #function::{#payload as #legacy_payload, #setter as #legacy_setter};
            });
            let alias_docs = format!(" Alias for [`Self::{function}`].");
            let alias_signature = quote! {
                fn #legacy #generics (&self, #(#inputs),*) -> Self::#legacy_payload
            };
            forwarding.push(&legacy, &legacy_payload, &alias_signature, &args, false, false);
            signatures.extend(quote! {
                type #legacy_payload: Request<Payload = #payload, Err = Self::Err>;
                #[doc = #alias_docs]
                #alias_signature;
            });
            addon.extend(quote! {
                #[doc = #alias_docs]
                pub fn #legacy #generics (self, #(#addon_inputs),*) -> #request<#payload> {
                    self.#function(#(#args),*)
                }
            });
            implementations.extend(quote! {
                type #legacy_payload = Self::#payload;
                #alias_signature {
                    self.#function(#(#args),*)
                }
            });
        }
        setters.push(setter);
    }

    files.push((
        "payloads/mod".into(),
        quote! {
            #exports
            /// Import the setter traits without introducing their names.
            pub mod setters {
                pub use super::{#(#setters as _,)*};
            }
        },
    ));
    files.push((
        "requester".into(),
        quote! {
            use crate::{payloads::*, requests::Request};

            /// Telegram Bot API requests for the generated payloads.
            #[allow(clippy::too_many_arguments)]
            pub trait Requester {
                /// Error type returned by every request.
                type Err: std::error::Error + Send + teloxide_core::errors::AsResponseParameters;
                #signatures
            }
        },
    ));
    files.push((
        "addon".into(),
        quote! {
            use crate::{payloads::*, requests::{JsonRequest, MultipartRequest, Requester}, Addon};

            #[allow(clippy::too_many_arguments)]
            impl Addon<'_> {
                #addon
            }
        },
    ));
    files.push((
        "bot".into(),
        quote! {
            use crate::{payloads::*, requests::{JsonRequest, MultipartRequest, Requester}};

            impl Requester for teloxide_core::Bot {
                type Err = teloxide_core::RequestError;
                #implementations
            }
        },
    ));
    files.push(("attachments".into(), uploads::helpers(schema)));
    files.push(("default_parse_modes".into(), visitors));
    files.extend(forwarding.render()?);
    Ok(files)
}

// Keep old source-level names without serializing removed API fields.
fn legacy_setters(method: &str) -> TokenStream {
    match method {
        "sendPoll" => quote! {
            /// Select one correct answer. For multiple answers use `correct_option_ids`.
            fn correct_option_id(self, id: u8) -> Self {
                self.correct_option_ids([id])
            }
        },
        "getBusinessAccountGifts" => quote! {
            /// Exclude both upgradable and non-upgradable limited gifts.
            fn exclude_limited(self, exclude: bool) -> Self {
                self.exclude_limited_upgradable(exclude).exclude_limited_non_upgradable(exclude)
            }
        },
        "editMessageTextInline" => quote! {
            /// Set the preview flag without losing other link preview options.
            fn disable_web_page_preview(mut self, disabled: bool) -> Self {
                self.payload_mut().link_preview_options.get_or_insert_default().is_disabled = disabled;
                self
            }
        },
        _ => quote!(),
    }
}

/// The payload constructor and Requester share the same required parameters.
/// The setters accept the same conversions on required and optional fields.
#[derive(Default)]
struct Parameters {
    declarations: TokenStream,
    setters: TokenStream,
    params: Vec<TokenStream>,
    generics: Vec<TokenStream>,
    inputs: Vec<TokenStream>,
    args: Vec<Ident>,
    addon_inputs: Vec<TokenStream>,
    addon_args: Vec<TokenStream>,
    init: Vec<TokenStream>,
}

impl Parameters {
    fn from_fields(
        method: &str,
        payload: &Ident,
        fields: &[Field],
        multipart: Option<&NormalizedSchema>,
    ) -> Result<Self, String> {
        let mut result = Self::default();
        for field in fields {
            let wire = field.name.as_str();
            let name = ident(wire)?;
            let rename = (name != wire).then(|| quote!(#[serde(rename = #wire)]));
            let ty = &field.kind;
            // Only direct multipart objects can hit core's empty-struct encoder.
            // Elements of arrays and nested records already go through serde_json.
            let attr = match (multipart, ty) {
                (Some(schema), TypeKind::Telegram(name))
                    if schema.types.get(name).is_some_and(|object| {
                        object.variants.is_empty()
                            && !object.upload
                            && object.fields.iter().all(|f| !f.required)
                    }) =>
                {
                    if field.required {
                        quote!(#[serde(serialize_with = "crate::serialize_multipart_object")])
                    } else {
                        quote!(#[serde(serialize_with = "crate::serialize_optional_multipart_object")])
                    }
                }
                _ => generator::method_attrs(field),
            };
            let doc = field.docs();
            let poll_period = (method, wire) == ("sendPoll", "open_period");
            let (bound, value) = if (method, wire) == ("setGameScore", "chat_id") {
                (Some(quote!(Into<crate::game_score::Target>)), quote!(#name.into().0))
            } else if poll_period {
                // Core accepted u16. The Bot API now allows durations beyond
                // that range. TryInto also accepts unsuffixed integer literals.
                let value = quote!(match #name.try_into() {
                    Ok(seconds) => seconds,
                    Err(_) => panic!("open_period must fit in u32"),
                });
                (Some(quote!(TryInto<#ty>)), value)
            } else if matches!(ty, TypeKind::Scalar("ParseMode" | "Seconds")) {
                (Some(quote!(Into<#ty>)), quote!(#name.into()))
            } else {
                generator::argument(field, &name)
            };
            let (declaration, assign) = if field.required {
                // Core originally used concrete arguments here. Keep its explicit
                // generic count while also accepting the wider Bot API types.
                let input = bound.as_ref().map_or_else(|| quote!(#ty), |b| quote!(impl #b));
                let anonymous = generator::argument_bound(ty).is_none()
                    || matches!(
                        (method, wire),
                        ("sendChatAction", "action") | ("setGameScore", "chat_id")
                    );
                let param = if let Some(bound) = bound.as_ref().filter(|_| !anonymous) {
                    let generic = format_ident!("T{}", result.generics.len());
                    result.generics.push(quote!(#generic: #bound));
                    quote!(#generic)
                } else {
                    input.clone()
                };
                // Keep concrete Requester and payload parameters so that
                // get_file("id".into()) has an unambiguous target. Only
                // addon(&bot) also accepts IDs and file sources from core.
                if bound.is_none()
                    && (matches!(ty, TypeKind::InputFile)
                        || matches!(ty, TypeKind::Scalar(id) if id.ends_with("Id")))
                {
                    result.addon_inputs.push(quote!(#name: impl Into<#ty>));
                    result.addon_args.push(quote!(#name.into()));
                } else {
                    result.addon_inputs.push(quote!(#name: #param));
                    result.addon_args.push(quote!(#name));
                }
                result.inputs.push(quote!(#name: #param));
                result.params.push(quote!(#name: #input));
                result.args.push(name.clone());
                result.init.push(if bound.is_some() {
                    quote!(#name: #value)
                } else {
                    quote!(#name)
                });
                (quote!(pub #name: #ty), value)
            } else {
                result.init.push(quote!(#name: None));
                (
                    quote!(#[serde(skip_serializing_if = "Option::is_none")] pub #name: Option<#ty>),
                    quote!(Some(#value)),
                )
            };
            result.declarations.extend(quote! {
                #doc #rename #attr #declaration,
            });
            let (setter_generic, setter_ty) = match bound {
                Some(bound) => (quote!(<T: #bound>), quote!(T)),
                None => (quote!(), quote!(#ty)),
            };
            let warning = poll_period.then(|| {
                quote! {
                    ///
                    /// # Panics
                    /// Panics if the value cannot be converted to `u32`.
                    #[track_caller]
                }
            });
            let setter_doc = format!(" Setter for [`{name}`]({payload}::{name}) field.");
            result.setters.extend(quote! {
                #[doc = #setter_doc]
                #warning
                #[must_use = "Payloads and requests do nothing unless sent"]
                fn #name #setter_generic (mut self, #name: #setter_ty) -> Self {
                    self.payload_mut().#name = #assign;
                    self
                }
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use crate::generate_methods;
    use serde_json::json;

    #[test]
    fn reports_unknown_types_and_unhandled_unions_at_the_method() {
        let schema = |types: &[&str]| {
            json!({
                "types": {},
                "methods": {
                    "setExample": {
                        "name": "setExample",
                        "href": "https://core.telegram.org/bots/api#setexample",
                        "description": [],
                        "fields": [{
                            "name": "item", "required": true, "description": "", "types": types
                        }],
                        "returns": ["Boolean"]
                    }
                }
            })
            .to_string()
        };
        let error = generate_methods(&schema(&["Missing"])).unwrap_err();
        assert!(error.contains("setExample.item: unresolved type Missing"));
        let error = generate_methods(&schema(&["Integer", "Boolean"])).unwrap_err();
        assert!(error.contains("setExample.item: unsupported argument types"));
    }
}
