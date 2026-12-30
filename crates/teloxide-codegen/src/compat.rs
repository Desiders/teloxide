//! Public record layouts in teloxide before generation. Telegram's schema
//! doesn't specify Rust integer widths or where teloxide nested a field.
use std::{collections::BTreeMap, fs, path::Path, sync::LazyLock};

use heck::ToLowerCamelCase;
use proc_macro2::{Delimiter, TokenTree};
use syn::{
    parse::{ParseStream, Parser},
    GenericArgument, Item, PathArguments, Token, Type, Visibility,
};

type Fields = BTreeMap<String, String>;

pub(crate) fn record(name: &str) -> Result<&'static Fields, String> {
    static RECORDS: LazyLock<Result<BTreeMap<String, Fields>, String>> = LazyLock::new(read);
    static EMPTY: Fields = Fields::new();
    let records = RECORDS.as_ref().map_err(Clone::clone)?;
    Ok(records.get(name).unwrap_or(&EMPTY))
}

fn read() -> Result<BTreeMap<String, Fields>, String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../teloxide-core/src");
    let mut records = BTreeMap::new();
    for dir in [src.join("types"), src.join("payloads")] {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let source =
                fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let file = syn::parse_file(&source).map_err(|e| format!("{}: {e}", path.display()))?;
            for item in file.items {
                let (owner, fields) = match item {
                    Item::Struct(record) if matches!(record.vis, Visibility::Public(_)) => {
                        let fields = record.fields.iter().filter_map(public_field).collect();
                        (record.ident.to_string(), fields)
                    }
                    Item::Macro(item) if item.mac.path.is_ident("impl_payload") => {
                        let owner =
                            path.file_stem().unwrap().to_string_lossy().to_lower_camel_case();
                        let fields = item
                            .mac
                            .parse_body_with(payload_fields)
                            .map_err(|e| format!("{}: {e}", path.display()))?;
                        (owner, fields)
                    }
                    _ => continue,
                };
                if records.insert(owner.clone(), fields).is_some() {
                    return Err(format!("duplicate public declaration for {owner} in core"));
                }
            }
        }
    }
    Ok(records)
}

// Core's payloads declare the same public fields inside required and
// optional blocks. Read their signatures without expanding the macros.
fn payload_fields(input: ParseStream<'_>) -> syn::Result<Fields> {
    let mut fields = Fields::new();
    while !input.is_empty() {
        if input.peek(Token![pub]) && input.peek3(Token![:]) {
            fields.extend(public_field(&syn::Field::parse_named(input)?));
        } else if let TokenTree::Group(group) = input.parse()? {
            if group.delimiter() == Delimiter::Brace {
                fields.extend(payload_fields.parse2(group.stream())?);
            }
        }
    }
    Ok(fields)
}

fn public_field(field: &syn::Field) -> Option<(String, String)> {
    if !matches!(field.vis, Visibility::Public(_)) {
        return None;
    }
    Some((field.ident.as_ref()?.to_string(), scalar_name(&field.ty).unwrap_or_default()))
}

fn scalar_name(ty: &Type) -> Option<String> {
    let Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last()?;
    if let PathArguments::AngleBracketed(args) = &segment.arguments {
        if segment.ident == "Option" || segment.ident == "Vec" {
            let GenericArgument::Type(inner) = args.args.first()? else { return None };
            return scalar_name(inner);
        }
    }
    Some(segment.ident.to_string())
}

// A few records in teloxide expose flat Telegram fields on a nested record.
pub(crate) fn field(owner: &str, name: &str) -> Result<Option<&'static str>, String> {
    if let Some(field) = record(owner)?.get(name) {
        return Ok(Some(field));
    }
    let nested = match owner {
        "Message" => "MessageCommon",
        "ChatFullInfo" => "ChatFullInfoPublicSupergroup",
        _ if owner.starts_with("Input") && owner.ends_with("MessageContent") => {
            let kind = owner.trim_start_matches("Input").trim_end_matches("MessageContent");
            return Ok(record(&format!("InputMessageContent{kind}"))?
                .get(name)
                .map(String::as_str));
        }
        _ => match owner.strip_prefix("ChatMember") {
            Some(kind) => kind,
            None => return Ok(None),
        },
    };
    Ok(record(nested)?.get(name).map(String::as_str))
}
