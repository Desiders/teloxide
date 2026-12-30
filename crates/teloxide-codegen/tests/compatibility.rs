//! Derive the compatibility baseline from the old types, including methods
//! unrelated to the wire schema. The runtime suites also compile example calls
//! against both APIs and compare serialized values.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use quote::ToTokens;
use syn::{ImplItem, Item, Type, UseTree, Visibility};

#[derive(Default)]
struct Api {
    methods: BTreeMap<String, BTreeSet<(String, usize, bool, String)>>,
    fields: BTreeMap<(String, String), String>,
    aliases: BTreeMap<String, String>,
    deref: BTreeMap<String, String>,
}

// Paths differ between a hand-written module with imports and its generated
// counterpart. Retain the container, scalar width, references and lifetimes.
fn shape(ty: &impl ToTokens) -> String {
    let mut rendered = ty.to_token_stream().to_string();
    for prefix in ["crate", "types", "reqwest", "url", "chrono", "std", "net", "mime"] {
        rendered = rendered.replace(&format!("{prefix} :: "), "");
    }
    rendered
}

fn name(ty: &Type) -> Option<String> {
    let Type::Path(path) = ty else { return None };
    Some(path.path.segments.last()?.ident.to_string())
}

impl Api {
    fn read_directory(&mut self, dir: &str) {
        for path in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)).unwrap() {
            let path = path.unwrap().path();
            if path.extension().is_some_and(|s| s == "rs") {
                let contents = fs::read_to_string(&path).unwrap();
                let file = syn::parse_file(&contents).unwrap();
                self.read(&file.items);
                for item in &file.items {
                    let Item::Mod(module) = item else { continue };
                    let Some(attr) = module.attrs.iter().find(|a| a.path().is_ident("path")) else {
                        continue;
                    };
                    let path_attr = attr.meta.require_name_value().unwrap();
                    let syn::Expr::Lit(value) = &path_attr.value else { continue };
                    let syn::Lit::Str(relative) = &value.lit else { continue };
                    let source = fs::read_to_string(path.with_file_name(relative.value())).unwrap();
                    self.read(&syn::parse_file(&source).unwrap().items);
                }
            }
        }
    }

    fn exports(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(p) => self.exports(&p.tree),
            UseTree::Group(g) => g.items.iter().for_each(|item| self.exports(item)),
            UseTree::Rename(r) => {
                self.aliases.insert(r.rename.to_string(), r.ident.to_string());
            }
            _ => {}
        }
    }

    fn read(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Struct(s) if matches!(s.vis, Visibility::Public(_)) => {
                    for field in &s.fields {
                        if !matches!(field.vis, Visibility::Public(_)) {
                            continue;
                        }
                        let Some(id) = &field.ident else { continue };
                        self.fields.insert((s.ident.to_string(), id.to_string()), shape(&field.ty));
                    }
                }
                Item::Impl(i) => {
                    let Some(owner) = name(&i.self_ty) else { continue };
                    if let Some((_, path, _)) = &i.trait_ {
                        if path.segments.last().unwrap().ident == "Deref" {
                            for member in &i.items {
                                if let ImplItem::Type(target) = member {
                                    if let Some(target) = name(&target.ty) {
                                        self.deref.insert(owner.clone(), target);
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    for member in &i.items {
                        if let ImplItem::Fn(method) = member {
                            if !matches!(method.vis, Visibility::Public(_)) {
                                continue;
                            }
                            let sig = &method.sig;
                            self.methods.entry(owner.clone()).or_default().insert((
                                sig.ident.to_string(),
                                sig.inputs.len(),
                                sig.receiver().is_some(),
                                shape(&sig.output),
                            ));
                        }
                    }
                }
                Item::Type(t) if matches!(t.vis, Visibility::Public(_)) => {
                    if let Some(target) = name(&t.ty) {
                        self.aliases.insert(t.ident.to_string(), target);
                    }
                }
                Item::Use(u) if matches!(u.vis, Visibility::Public(_)) => self.exports(&u.tree),
                Item::Mod(m) if m.ident != "tests" => {
                    if let Some((_, items)) = &m.content {
                        self.read(items);
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn legacy_fields_and_type_methods_keep_their_shapes() {
    let mut core = Api::default();
    core.read_directory("../teloxide-core/src/types");
    let mut generated = Api::default();
    generated.read_directory("../teloxide-types/src");
    generated.read_directory("../teloxide-types/src/types");
    let mut missing = Vec::new();
    for ((owner, field), old) in &core.fields {
        let actual_owner = generated.aliases.get(owner).unwrap_or(owner);
        let Some(new) = generated.fields.get(&(actual_owner.clone(), field.clone())) else {
            missing.push(format!("missing {owner}.{field}"));
            continue;
        };
        let expected = match (owner.as_str(), field.as_str()) {
            // Files may have no reported length, or exceed u32::MAX.
            ("FileMeta", "size") => "Option < u64 >",
            // Telegram includes selfies only when requested.
            (
                "EncryptedPassportElementDriverLicense"
                | "EncryptedPassportElementIdentityCard"
                | "EncryptedPassportElementInternalPassport"
                | "EncryptedPassportElementPassport",
                "selfie",
            ) => "Option < PassportFile >",
            _ => generated.aliases.get(old).unwrap_or(old),
        };
        if new != expected {
            missing.push(format!("{owner}.{field}: expected {expected}, found {new}"));
        }
    }
    for (owner, signatures) in &core.methods {
        for signature in signatures {
            let mut ty = generated.aliases.get(owner).unwrap_or(owner);
            loop {
                if generated.methods.get(ty).is_some_and(|methods| methods.contains(signature)) {
                    break;
                }
                if let Some(target) = generated.deref.get(ty).filter(|_| signature.2) {
                    ty = target;
                } else {
                    missing.push(format!(
                        "{owner}::{} ({} arguments including receiver) {}",
                        signature.0, signature.1, signature.3
                    ));
                    break;
                }
            }
        }
    }
    assert!(missing.is_empty(), "Missing or incompatible declarations:\n{}", missing.join("\n"));
}
