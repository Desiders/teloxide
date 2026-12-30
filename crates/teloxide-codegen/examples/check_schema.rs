//! Compare a telers snapshot with the bundled schema before updating it.

use std::{collections::BTreeMap, env, fs, path::PathBuf, process::ExitCode};

use serde::Deserialize;
use teloxide_codegen::{generate_bindings, read_bindings, SCHEMA};

type Bindings = BTreeMap<PathBuf, String>;

// Compare the raw shape before normalization reorders fields or splits methods.
#[derive(Deserialize)]
struct Snapshot {
    version: String,
    types: BTreeMap<String, Entry>,
    methods: BTreeMap<String, Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    description: Vec<String>,
    fields: Vec<Field>,
    subtypes: Vec<String>,
    subtype_of: Vec<String>,
    returns: Vec<String>,
}

#[derive(Deserialize)]
struct Field {
    name: String,
    types: Vec<String>,
    required: bool,
    #[serde(default)]
    description: String,
}

impl Field {
    fn signature(&self) -> String {
        let presence = if self.required { "required" } else { "optional" };
        format!("{presence} {}", self.types.join(" | "))
    }
}

impl Entry {
    fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }

    // Adding or deleting a field need not reorder the others.
    fn common_fields(&self, other: &Self) -> Vec<&str> {
        self.fields.iter().map(|f| f.name.as_str()).filter(|n| other.field(n).is_some()).collect()
    }
}

fn diff(old: &Snapshot, new: &Snapshot) -> String {
    let mut lines = vec![format!("{} -> {}", old.version, new.version)];
    let mut descriptions = 0;
    for (kind, old, new) in
        [("type", &old.types, &new.types), ("method", &old.methods, &new.methods)]
    {
        lines.push(format!("{}s  {} -> {}", kind, old.len(), new.len()));
        for name in old.keys().filter(|name| !new.contains_key(*name)) {
            lines.push(format!("- {kind} {name}"));
        }
        for (name, after) in new {
            let Some(before) = old.get(name) else {
                lines.push(format!("+ {kind} {name}"));
                continue;
            };
            let start = lines.len();
            for (key, a, b) in [
                ("returns", &before.returns, &after.returns),
                ("subtypes", &before.subtypes, &after.subtypes),
                ("subtype_of", &before.subtype_of, &after.subtype_of),
            ] {
                if a != b {
                    lines.push(format!("~ {name}.{key}  {a:?} -> {b:?}"));
                }
            }
            let a = before.common_fields(after);
            let b = after.common_fields(before);
            if a != b {
                lines.push(format!("~ {name} field order  {a:?} -> {b:?}"));
            }
            for a in &before.fields {
                let path = format!("{name}.{}", a.name);
                match after.field(&a.name) {
                    None => lines.push(format!("- {path}  {}", a.signature())),
                    Some(b) if a.types != b.types || a.required != b.required => {
                        lines.push(format!("~ {path}  {} -> {}", a.signature(), b.signature()));
                    }
                    Some(b) if a.description != b.description => descriptions += 1,
                    _ => {}
                }
            }
            for b in after.fields.iter().filter(|f| before.field(&f.name).is_none()) {
                lines.push(format!("+ {name}.{}  {}", b.name, b.signature()));
            }
            if lines.len() == start && before.description != after.description {
                descriptions += 1;
            }
        }
    }
    lines.push(format!("Description-only changes  {descriptions} (review for new constraints)"));
    lines.join("\n")
}

// Some Rust decisions (e.g. a constructor's argument order or a tag on
// MessageEntityKind) have no direct counterpart in the JSON field table.
fn file_api(source: &str) -> Result<BTreeMap<String, String>, String> {
    use quote::ToTokens;
    use syn::{ImplItem, Item, TraitItem, Visibility};

    let filter_trait = |name: &syn::Ident| name == "MessageFilterExt" || name == "UpdateFilterExt";
    let mut api = BTreeMap::new();
    // Rustfmt and prettyplease may choose different trailing commas. Normalize
    // the syntax before comparing tokens, preserving single-element tuples.
    let parsed = syn::parse_file(source).map_err(|e| e.to_string())?;
    let file = syn::parse_file(&prettyplease::unparse(&parsed)).map_err(|e| e.to_string())?;
    for item in file.items {
        let declaration = match &item {
            Item::Struct(s) => Some((&s.ident, &s.vis, &s.attrs)),
            Item::Enum(e) => Some((&e.ident, &e.vis, &e.attrs)),
            _ => None,
        };
        if let Some((name, Visibility::Public(_), attrs)) = declaration {
            for attr in attrs.iter().filter(|a| a.path().is_ident("derive")) {
                let paths = attr
                    .parse_args_with(
                        syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
                    )
                    .map_err(|e| e.to_string())?;
                for path in paths {
                    api.insert(format!("{name}: {}", path.to_token_stream()), "derive".into());
                }
            }
        }
        match item {
            Item::Struct(s) if matches!(s.vis, Visibility::Public(_)) => {
                let owner = s.ident;
                api.insert(owner.to_string(), "struct".into());
                for field in s.fields {
                    if matches!(field.vis, Visibility::Public(_)) {
                        if let Some(name) = field.ident {
                            api.insert(
                                format!("{owner}.{name}"),
                                field.ty.to_token_stream().to_string(),
                            );
                        }
                    }
                }
            }
            Item::Enum(e) if matches!(e.vis, Visibility::Public(_)) => {
                api.insert(e.ident.to_string(), "enum".into());
                for mut variant in e.variants {
                    variant.attrs.retain(|a| a.path().is_ident("serde"));
                    for field in &mut variant.fields {
                        field.attrs.retain(|a| a.path().is_ident("serde"));
                    }
                    api.insert(
                        format!("{}::{}", e.ident, variant.ident),
                        variant.to_token_stream().to_string(),
                    );
                }
            }
            Item::Impl(i) => {
                let owner = i.self_ty.to_token_stream();
                let filters = i.trait_.as_ref().is_some_and(|(_, path, _)| {
                    path.segments.last().is_some_and(|segment| filter_trait(&segment.ident))
                });
                for member in i.items {
                    match member {
                        ImplItem::Fn(f) if filters || matches!(f.vis, Visibility::Public(_)) => {
                            let mut signature = f.sig.to_token_stream();
                            // All filters have the same return type. The implementation
                            // also identifies the getter or update variant they select.
                            if filters {
                                f.block.to_tokens(&mut signature);
                            }
                            api.insert(format!("{owner}::{}", f.sig.ident), signature.to_string());
                        }
                        ImplItem::Type(t) if t.ident == "Output" => {
                            api.insert(
                                format!("{owner}::Output"),
                                t.ty.to_token_stream().to_string(),
                            );
                        }
                        _ => {}
                    }
                }
            }
            Item::Trait(t) if matches!(t.vis, Visibility::Public(_)) && !filter_trait(&t.ident) => {
                for member in t.items {
                    if let TraitItem::Fn(f) = member {
                        api.insert(
                            format!("{}::{}", t.ident, f.sig.ident),
                            f.sig.to_token_stream().to_string(),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    Ok(api)
}

fn compare_api(
    kind: &str,
    previous: &Bindings,
    candidate: &Bindings,
) -> Result<Vec<String>, String> {
    let root = if kind == "filters" { "teloxide".to_owned() } else { format!("teloxide-{kind}") };
    let declarations = |files: &Bindings, other: &Bindings| -> Result<_, String> {
        let mut api = BTreeMap::new();
        for (path, source) in files {
            if path.starts_with(&root) && other.get(path) != Some(source) {
                api.extend(file_api(source).map_err(|e| format!("{}: {e}", path.display()))?);
            }
        }
        Ok(api)
    };
    // Compare declarations across all changed files in a crate. Moving a type
    // between modules is harmless, while a deleted file can remove many APIs.
    let old = declarations(previous, candidate)?;
    let new = declarations(candidate, previous)?;
    let mut changes = Vec::new();
    for (name, before) in &old {
        match new.get(name) {
            None => changes.push(format!("- {name}")),
            Some(after) if before != after => {
                changes.push(format!("~ {name}  {before} -> {after}"))
            }
            _ => {}
        }
    }
    for name in new.keys().filter(|n| !old.contains_key(*n)) {
        changes.push(format!("+ {name}"));
    }
    Ok(changes)
}

fn check() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        return Err("Usage: check_schema <path/to/api.json>".into());
    };
    let path = PathBuf::from(path);
    let json = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let old = serde_json::from_str(SCHEMA).map_err(|e| format!("bundled schema: {e}"))?;
    let new = serde_json::from_str(&json).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{}", diff(&old, &new));

    let previous = read_bindings()?;
    let candidate = generate_bindings(&json)?;
    let mut incompatible = false;
    for kind in ["types", "methods", "filters"] {
        let changes = compare_api(kind, &previous, &candidate)?;
        println!("Generated {kind}, {} public API changes", changes.len());
        for line in changes {
            incompatible |= !line.starts_with('+');
            println!("{line}");
        }
    }
    if incompatible {
        return Err(
            "Review removed or changed Rust declarations before updating the snapshot".into()
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match check() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bindings(path: &str, source: &str) -> Bindings {
        Bindings::from([(path.into(), source.into())])
    }

    #[test]
    fn compares_rust_fields_variants_outputs_and_signatures_without_docs() {
        let old = r#"#[derive(Clone, Eq)] pub struct A { pub color: Rgb } pub enum Kind { Bold, Italic }
            impl A { pub fn parse(id: ThreadId) -> Self { todo!() } }
            impl Payload for A { type Output = Message; }"#;
        let new = old
            .replace("Clone, Eq", "Clone")
            .replace("Rgb", "i64")
            .replace("Bold,", "")
            .replace("ThreadId", "i64")
            .replace("Message;", "True;");
        let path = "teloxide-types/src/types/a.rs";
        let changed =
            compare_api("types", &bindings(path, old), &bindings(path, &new)).unwrap().join("\n");
        for name in ["A.color", "Kind::Bold", "A::parse", "A::Output", "A: Eq"] {
            assert!(changed.contains(name), "{changed}");
        }
        assert_eq!(file_api(old).unwrap(), file_api(&format!("/// New docs\n{old}")).unwrap());
    }

    #[test]
    fn compares_files_as_one_api_per_crate() {
        let mut old = bindings("teloxide-types/src/types/a.rs", "pub struct A;");
        old.extend(bindings("teloxide-types/src/types/b.rs", "pub enum B { X }"));
        old.extend(bindings("teloxide-methods/src/payloads/send.rs", "pub struct Send;"));
        let new = bindings("teloxide-types/src/types/shared.rs", "pub enum B { X } pub struct A;");
        assert!(compare_api("types", &old, &new).unwrap().is_empty());
        assert_eq!(compare_api("methods", &old, &new).unwrap(), ["- Send"]);
        assert_eq!(compare_api("methods", &new, &old).unwrap(), ["+ Send"]);
    }

    #[test]
    fn ignores_formatting_but_preserves_tuple_types() {
        let old = "pub enum A { X { id: u32 } } impl A { pub fn new(id: u32) -> Self { todo!() } }";
        let formatted = old.replace("id: u32", "id: u32,");
        assert_eq!(file_api(old).unwrap(), file_api(&formatted).unwrap());
        assert_ne!(file_api(old).unwrap(), file_api(&old.replace("u32", "(u32,)")).unwrap());
    }

    #[test]
    fn reports_dispatcher_filter_changes() {
        let path = "teloxide/src/dispatching/filter_ext.rs";
        let source = "
            pub trait UpdateFilterExt<Out> { fn filter_ping() -> Handler<Out>; }
            impl<Out> UpdateFilterExt<Out> for Update {
                fn filter_ping() -> Handler<Out> { filter(UpdateKind::Ping) }
            }
            impl<Out> MessageFilterExt<Out> for Message {
                fn filter_text() -> Handler<Out> { filter(|message: Message| message.text()) }
            }";
        let new =
            source.replace("filter_ping", "filter_pong").replace("message.text", "message.caption");
        let changes = compare_api("filters", &bindings(path, source), &bindings(path, &new))
            .unwrap()
            .join("\n");
        assert!(changes.contains("- Update::filter_ping"));
        assert!(changes.contains("+ Update::filter_pong"));
        assert!(changes.contains("~ Message::filter_text"));
    }

    fn snapshot() -> Snapshot {
        serde_json::from_value(json!({
            "version": "v1",
            "types": {"A": {"subtypes": ["B"]}, "B": {}},
            "methods": {"send": {"returns": ["A"], "fields": [
                {"name": "a", "required": true, "types": ["Integer"]},
                {"name": "b", "required": false, "types": ["String"]}
            ]}}
        }))
        .unwrap()
    }

    #[test]
    fn reports_structural_changes_and_positional_arguments() {
        let mut next = snapshot();
        next.types.remove("B");
        next.types.insert("C".into(), Entry::default());
        next.types.get_mut("A").unwrap().subtypes = vec!["C".into()];
        let method = next.methods.get_mut("send").unwrap();
        method.returns = vec!["C".into()];
        method.fields[0].required = false;
        method.fields[0].types = vec!["String".into()];
        method.fields.reverse();
        let report = diff(&snapshot(), &next);
        for expected in [
            "- type B",
            "+ type C",
            "A.subtypes",
            "send.returns",
            "send field order",
            "send.a  required Integer -> optional String",
        ] {
            assert!(report.contains(expected), "{report}");
        }
    }

    #[test]
    fn new_fields_do_not_count_as_reordering() {
        let mut next = snapshot();
        let fields = &mut next.methods.get_mut("send").unwrap().fields;
        fields[0].description = "New limit".into();
        fields[1].name = "c".into();
        let report = diff(&snapshot(), &next);
        assert!(report.contains("- send.b") && report.contains("+ send.c"));
        assert!(report.contains("Description-only changes  1"));
        assert!(!report.contains("field order"));
    }
}
