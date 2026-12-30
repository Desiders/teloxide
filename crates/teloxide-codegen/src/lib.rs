//! Developer tools for generating bindings for the JSON schema used by telers.
#![forbid(unsafe_code)]

mod adaptors;
mod core_adaptors;
mod dispatching;
mod file;
mod generator;
mod methods;
mod parse_mode;
mod parser;
mod types;
mod unions;
mod uploads;

use parser::{Field, NormalizedSchema, Object, Schema, TypeKind};

use proc_macro2::Ident;

pub use file::{generate_bindings, read_bindings};

/// The snapshot shared by the bindings and dispatcher.
pub const SCHEMA: &str = include_str!("../schema/api.json");

/// Generate Telegram objects and unions.
pub fn generate_types(json: &str) -> Result<String, String> {
    let schema = Schema::parse(json)?.normalize()?;
    file::types(&schema).map(|files| files.into_values().collect())
}

/// Generate request payloads and the Requester implementation for
/// teloxide-core's Bot.
pub fn generate_methods(json: &str) -> Result<String, String> {
    let schema = Schema::parse(json)?.normalize()?;
    file::methods(&schema).map(|files| files.into_values().collect())
}

/// Generate the framework's dispatcher filters and allowed update kinds.
pub fn generate_dispatcher(json: &str) -> Result<String, String> {
    let schema = Schema::parse(json)?.normalize()?;
    file::render(dispatching::generate(&schema)?)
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
