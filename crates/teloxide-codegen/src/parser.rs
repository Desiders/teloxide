//! Normalize the Bot API schema before generating Rust.
mod fields;
mod integer;
pub(crate) mod message;
mod methods;
mod unions;

use std::collections::{BTreeMap, BTreeSet};

use heck::ToUpperCamelCase;
use serde::Deserialize;

use crate::ident;
pub(crate) use fields::{TypeKind, INTEGER_IDS, STRING_IDS};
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
    pub media_fallbacks: BTreeMap<String, String>,
    pub contains_files: BTreeSet<String>,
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
    // Some fields share a type with media sends but only accept files by ID.
    fn allows_uploads(&self) -> bool {
        !self.description.to_ascii_lowercase().contains("only previously uploaded files")
    }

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
            media_fallbacks: types.get("Message").map(message::fallbacks).unwrap_or_default(),
            types,
            methods: self.normalize_methods()?,
            contains_files: BTreeSet::new(),
            partial_only: BTreeSet::new(),
        };
        schema.split_content()?;
        schema.group_fields()?;
        schema.box_recursive_members();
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
    // A Vec or an existing Box already breaks a layout cycle. Traverse only
    // inline references, boxing the member that leads back to an ancestor.
    fn box_recursive_members(&mut self) {
        enum State {
            Visiting,
            Done,
        }

        fn visit<'a>(
            object: &'a Object,
            types: &'a BTreeMap<String, Object>,
            states: &mut BTreeMap<&'a str, State>,
            recursive: &mut Vec<(String, usize)>,
        ) {
            states.insert(&object.name, State::Visiting);
            for (index, kind) in object.members().enumerate() {
                let TypeKind::Telegram(name) = kind else { continue };
                match states.get(name.as_str()) {
                    Some(State::Visiting) => recursive.push((object.name.clone(), index)),
                    Some(State::Done) => {}
                    None => {
                        if let Some(next) = types.get(name) {
                            visit(next, types, states, recursive);
                        }
                    }
                }
            }
            states.insert(&object.name, State::Done);
        }

        let mut states = BTreeMap::new();
        let mut recursive = Vec::new();
        for object in self.types.values() {
            if !states.contains_key(object.name.as_str()) {
                visit(object, &self.types, &mut states, &mut recursive);
            }
        }
        for (name, index) in recursive {
            let object = self.types.get_mut(&name).unwrap();
            let kind = if index < object.fields.len() {
                &mut object.fields[index].kind
            } else {
                &mut object.variants[index - object.fields.len()].kind
            };
            *kind = TypeKind::Boxed(Box::new(kind.clone()));
        }
    }

    // Derives depend on every member, including files used by ID. Multipart
    // requests only follow references where Telegram accepts a new upload.
    fn resolve_properties(&mut self) {
        let mut parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut upload_parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        // These grouped variants contain a MaskPosition or paid media.
        let mut floats = vec!["StickerKind", "TransactionPartnerUserKind"];
        for (name, object) in &self.types {
            let fields = object.fields.iter().map(|f| (&f.kind, f.allows_uploads()));
            let variants = object.variants.iter().map(|v| (&v.kind, true));
            for (member, allows_uploads) in fields.chain(variants) {
                if member.is_float() {
                    floats.push(name);
                }
                if let Some(referenced) = member.reference() {
                    parents.entry(referenced).or_default().push(name);
                    if allows_uploads {
                        upload_parents.entry(referenced).or_default().push(name);
                    }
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
        self.contains_files = ancestors(&parents, vec!["InputFile"]);
        self.partial_only = ancestors(&parents, floats);
        let uploads = ancestors(&upload_parents, vec!["InputFile"]);
        let can_upload = |kind: &TypeKind| kind.reference().is_some_and(|ty| uploads.contains(ty));
        let resolve_field = |field: &mut Field| {
            field.upload = can_upload(&field.kind) && field.allows_uploads();
        };
        for object in self.types.values_mut() {
            object.upload = uploads.contains(&object.name);
            object.fields.iter_mut().for_each(resolve_field);
            for variant in &mut object.variants {
                variant.upload = can_upload(&variant.kind);
            }
        }
        for method in &mut self.methods {
            method.fields.iter_mut().for_each(resolve_field);
        }
    }
}
