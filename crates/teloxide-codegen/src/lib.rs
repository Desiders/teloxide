//! Developer tools for generating bindings for the JSON schema used by telers.
#![forbid(unsafe_code)]

mod adaptors;
mod core_adaptors;
mod generator;
mod methods;
mod parse_mode;
mod parser;
mod types;
mod unions;
mod uploads;

use parser::{Field, NormalizedSchema, Object, Schema, TypeKind};

use proc_macro2::{Ident, TokenStream};

/// The snapshot shared by both emitters, also usable by downstream
/// generators.
pub const SCHEMA: &str = include_str!("../schema/api.json");

/// Generate Telegram objects and unions.
pub fn generate_types(json: &str) -> Result<String, String> {
    let schema = Schema::parse(json)?.normalize()?;
    render(types::generate(&schema)?)
}

/// Generate request payloads and the Requester implementation for
/// teloxide-core's Bot.
pub fn generate_methods(json: &str) -> Result<String, String> {
    let schema = Schema::parse(json)?.normalize()?;
    let helpers = uploads::helpers(&schema);
    let methods = methods::generate(&schema)?;
    render(quote::quote!(#helpers #methods))
}

fn ident(name: &str) -> Result<Ident, String> {
    if name.is_empty()
        || name == "_"
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(format!("invalid Bot API identifier: {name:?}"));
    }
    syn::parse_str(name)
        .or_else(|_| syn::parse_str(&format!("{name}_")))
        .map_err(|_| format!("invalid Bot API identifier: {name:?}"))
}

fn render(tokens: TokenStream) -> Result<String, String> {
    let file = syn::parse2(tokens).map_err(|err| format!("invalid generated code: {err}"))?;
    Ok(prettyplease::unparse(&file))
}
