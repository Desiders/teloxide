//! Like telers, keep the JSON format at the edge. All emitters use the same
//! resolved field types, union variants and upload information.
mod fields;
pub(crate) mod message;
mod methods;
mod unions;

use std::collections::{BTreeMap, BTreeSet};

use heck::ToUpperCamelCase;
use serde::Deserialize;

use crate::ident;
pub(crate) use fields::TypeKind;
pub(crate) use methods::Method;
pub(crate) use unions::{Tag, Variant, VariantKind};

#[derive(Deserialize)]
pub(crate) struct Schema {
    types: BTreeMap<String, RawType>,
    #[serde(default)]
    methods: BTreeMap<String, methods::RawMethod>,
}

#[derive(Deserialize, Default)]
struct RawType {
    name: String,
    #[serde(default)]
    href: String,
    #[serde(default)]
    description: Vec<String>,
    #[serde(default)]
    fields: Vec<RawField>,
    #[serde(default)]
    subtypes: Vec<String>,
}

#[derive(Deserialize)]
struct RawField {
    name: String,
    #[serde(default)]
    description: String,
    required: bool,
    types: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct NormalizedSchema {
    pub types: BTreeMap<String, Object>,
    pub methods: Vec<Method>,
    pub partial_only: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Object {
    pub name: String,
    pub description: Vec<String>,
    pub href: String,
    pub fields: Vec<Field>,
    pub tag: Option<Tag>,
    pub variants: Vec<Variant>,
    pub upload: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub kind: TypeKind,
    pub flatten: bool,
    pub upload: bool,
}

impl Field {
    pub fn rust_name(&self, owner: &str) -> Result<proc_macro2::Ident, String> {
        if owner.starts_with("PassportElementError") && self.name == "type" {
            return Ok(proc_macro2::Ident::new_raw("type", proc_macro2::Span::call_site()));
        }
        ident(match (owner, self.name.as_str()) {
            ("Message", "pinned_message") => "pinned",
            ("Message", "message_id") => "id",
            (_, "message_thread_id") => "thread_id",
            ("File", "file_path") => "path",
            ("PassportFile", "file_date") => "date",
            ("StickerSet", "sticker_type") => "kind",
            ("StoryArea" | "ChatBackground" | "ReactionCount", "type") => {
                return Ok(proc_macro2::Ident::new_raw("type", proc_macro2::Span::call_site()));
            }
            ("Poll", "type") => "poll_type",
            _ => &self.name,
        })
    }
}

impl Schema {
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    pub fn normalize(mut self) -> Result<NormalizedSchema, String> {
        self.compose_unions()?;
        let mut types = BTreeMap::new();
        for (key, raw) in &self.types {
            if key != &raw.name {
                return Err(format!("object key {key} disagrees with {}", raw.name));
            }
            ident(key)?;
            let tag = raw.tag();
            let variants = self.variants(raw)?;
            let mut fields = self.fields(key, &raw.fields, false)?;
            // Preserve the established positional constructor.
            if key == "InlineQueryResultLocation" {
                fields.sort_by_key(|field| match field.name.as_str() {
                    "id" => 0,
                    "title" => 1,
                    _ => 2,
                });
            }
            types.insert(
                key.clone(),
                Object {
                    name: key.clone(),
                    href: raw.href.clone(),
                    description: raw.description.clone(),
                    fields,
                    tag,
                    variants,
                    upload: false,
                },
            );
        }
        let mut schema = NormalizedSchema {
            types,
            methods: self.normalize_methods()?,
            partial_only: BTreeSet::new(),
        };
        schema.split_content()?;
        schema.group_fields()?;
        schema.resolve_properties();
        Ok(schema)
    }

    fn fields(&self, owner: &str, fields: &[RawField], method: bool) -> Result<Vec<Field>, String> {
        let mut seen = BTreeSet::new();
        fields
            .iter()
            .map(|field| {
                let location = format!("{owner}.{}", field.name);
                for raw in &field.types {
                    self.check_reference(raw, &location)?;
                }
                let kind = field
                    .identify_field_type(owner, method)
                    .map_err(|err| format!("{location}: {err}"))?;
                let normalized = Field {
                    name: field.name.clone(),
                    required: field.required,
                    description: field.description.clone(),
                    kind,
                    upload: false,
                    flatten: false,
                };
                let rust_name =
                    if method { ident(&field.name)? } else { normalized.rust_name(owner)? };
                if !seen.insert(rust_name.to_string()) {
                    return Err(format!("duplicate field {location}"));
                }
                Ok(normalized)
            })
            .collect()
    }

    fn check_reference(&self, raw: &str, location: &str) -> Result<(), String> {
        let base = raw.trim_start_matches("Array of ");
        if matches!(base, "Boolean" | "String" | "Integer" | "Float")
            || self.types.contains_key(base)
        {
            Ok(())
        } else {
            Err(format!("{location}: unresolved type {raw}"))
        }
    }
}

impl Object {
    // UpdateKind, AllowedUpdate and dispatcher filters share this mapping.
    pub fn update_variants(&self) -> Result<Vec<(&Field, proc_macro2::Ident)>, String> {
        self.fields
            .iter()
            .filter(|f| f.name != "update_id")
            .map(|field| Ok((field, ident(&field.name.to_upper_camel_case())?)))
            .collect()
    }

    pub fn members(&self) -> impl Iterator<Item = &TypeKind> {
        self.fields.iter().map(|f| &f.kind).chain(self.variants.iter().map(|v| &v.kind))
    }
}

impl NormalizedSchema {
    // A type inherits its members' restrictions, even through recursive
    // references. Files need multipart transport and floats preclude Eq.
    fn resolve_properties(&mut self) {
        let mut parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        // These grouped variants contain a MaskPosition or paid media.
        let mut floats = vec!["StickerKind", "TransactionPartnerUserKind"];
        for (name, object) in &self.types {
            for member in object.members() {
                if member.is_float() {
                    floats.push(name);
                }
                if let Some(referenced) = member.reference() {
                    parents.entry(referenced).or_default().push(name);
                }
            }
        }
        fn ancestors<'a>(
            parents: &BTreeMap<&str, Vec<&'a str>>,
            mut pending: Vec<&'a str>,
        ) -> BTreeSet<String> {
            let mut seen = BTreeSet::new();
            while let Some(name) = pending.pop() {
                if seen.insert(name.to_owned()) {
                    pending.extend(parents.get(name).into_iter().flatten().copied());
                }
            }
            seen
        }
        let uploads = ancestors(&parents, vec!["InputFile"]);
        self.partial_only = ancestors(&parents, floats);
        let has_files = |kind: &TypeKind| kind.reference().is_some_and(|ty| uploads.contains(ty));
        for object in self.types.values_mut() {
            object.upload = uploads.contains(&object.name);
            for field in &mut object.fields {
                field.upload = has_files(&field.kind);
            }
            for variant in &mut object.variants {
                variant.upload = has_files(&variant.kind);
            }
        }
        for method in &mut self.methods {
            for field in &mut method.fields {
                field.upload = has_files(&field.kind);
            }
        }
    }
}
