//! Check the public API against the snapshot independently of the generator's
//! internal representation. Formatting and declaration order are immaterial.

use std::collections::{BTreeMap, BTreeSet};

use heck::{ToSnakeCase, ToUpperCamelCase};
use serde::Deserialize;
use syn::{
    punctuated::Punctuated, Attribute, Expr, GenericArgument, ImplItem, Item, Lit, Meta,
    PathArguments, ReturnType, Token, TraitItem, Type, Visibility,
};
use teloxide_codegen::{generate_methods, generate_types, SCHEMA};

#[derive(Deserialize)]
struct Schema {
    methods: BTreeMap<String, Method>,
    types: BTreeMap<String, Object>,
}

#[derive(Deserialize)]
struct Method {
    #[serde(default)]
    fields: Vec<Field>,
    returns: Vec<String>,
}

#[derive(Deserialize)]
struct Object {
    #[serde(default)]
    fields: Vec<Field>,
    #[serde(default)]
    subtypes: Vec<String>,
}

#[derive(Deserialize)]
struct Field {
    name: String,
    required: bool,
    #[serde(default)]
    description: String,
    types: Vec<String>,
}

#[test]
fn all_schema_types_are_public_and_unions_cover_every_subtype() {
    let schema: Schema = serde_json::from_str(SCHEMA).unwrap();
    let file = syn::parse_file(&generate_types(SCHEMA).unwrap()).unwrap();
    let mut records = BTreeSet::new();
    let mut items = BTreeMap::new();
    let mut unions = BTreeMap::new();
    let media = syn::parse_file(include_str!("../../teloxide-types/src/media.rs")).unwrap();
    let files = syn::parse_file(include_str!("../../teloxide-types/src/files.rs")).unwrap();
    // MessageId has a tuple constructor for users and a separate object on the
    // wire.
    records.insert("MessageId".to_owned());
    for item in file.items.iter().chain(&media.items).chain(&files.items) {
        match item {
            Item::Struct(s) if matches!(s.vis, Visibility::Public(_)) => {
                records.insert(s.ident.to_string());
                items.insert(s.ident.to_string(), item);
            }
            Item::Struct(s) if s.ident == "ChatPermissionsRaw" => {
                items.insert(s.ident.to_string(), item);
            }
            Item::Enum(e) if matches!(e.vis, Visibility::Public(_)) => {
                unions.insert(e.ident.to_string(), e);
                items.insert(e.ident.to_string(), item);
            }
            _ => (),
        }
    }

    for (name, mut object) in schema.types {
        if object.subtypes.is_empty() {
            if matches!(name.as_str(), "KeyboardButtonPollType" | "ResponseParameters") {
                assert!(unions.contains_key(&name), "missing public enum {name}");
            } else {
                assert!(records.contains(&name), "missing public record {name}");
            }
            let mut keys = BTreeSet::new();
            wire_keys(&name, &items, &mut keys);
            if name.starts_with("PassportElementError") {
                keys.extend(["message", "source"].map(String::from));
            }
            let expected = object.fields.into_iter().map(|f| f.name).collect::<BTreeSet<_>>();
            assert_eq!(keys, expected, "wire fields in {name}");
            continue;
        }
        if name == "ChatMember" {
            assert!(records.contains(&name));
            let kinds = unions["ChatMemberKind"];
            let status = unions["ChatMemberStatus"];
            assert_eq!(serde_attr(&kinds.attrs, "tag").as_deref(), Some("status"));
            assert_eq!(kinds.variants.len(), object.subtypes.len());
            assert_eq!(status.variants.len(), object.subtypes.len());
            for kind in &kinds.variants {
                let subtype = format!("ChatMember{}", kind.ident);
                assert!(object.subtypes.contains(&subtype), "unexpected {subtype}");
                let Item::Struct(record) = items[&subtype] else { panic!("{subtype}") };
                let tag = serde_attr(&record.attrs, "rename").unwrap();
                let variant = status.variants.iter().find(|v| v.ident == kind.ident).unwrap();
                assert_eq!(variant_tag(status, variant), tag);
                assert_eq!(serde_attr(&kind.attrs, "rename").unwrap(), tag);
                let mut expected = BTreeSet::new();
                wire_keys(&subtype, &items, &mut expected);
                let mut actual = BTreeSet::from(["user".to_owned(), "status".to_owned()]);
                for field in &kind.fields {
                    wire_keys(&shape(&field.ty), &items, &mut actual);
                }
                assert_eq!(actual, expected, "{subtype}");
            }
            continue;
        }
        let kind_name =
            if name == "PassportElementError" { "PassportElementErrorKind" } else { &name };
        let union = unions.get(kind_name).unwrap_or_else(|| panic!("missing public union {name}"));
        let mut variants = union
            .variants
            .iter()
            .map(|variant| {
                if let Some(tag) = serde_attr(&union.attrs, "tag")
                    .filter(|tag| tag == "type" && serde_attr(&variant.attrs, "untagged").is_none())
                {
                    let subtype = format!("{name}{}", variant.ident);
                    let Item::Struct(record) = items[&subtype] else { panic!("{subtype}") };
                    assert_eq!(
                        serde_attr(&record.attrs, "rename").unwrap(),
                        variant_tag(union, variant)
                    );
                    let mut expected = BTreeSet::new();
                    wire_keys(&subtype, &items, &mut expected);
                    let actual = std::iter::once(tag)
                        .chain(variant.fields.iter().map(|f| f.ident.as_ref().unwrap().to_string()))
                        .collect::<BTreeSet<_>>();
                    assert_eq!(actual, expected, "{subtype}");
                    return subtype;
                }
                assert_eq!(variant.fields.len(), 1, "{name}::{}", variant.ident);
                shape(&variant.fields.iter().next().unwrap().ty)
            })
            .collect::<Vec<_>>();
        variants.sort();
        object.subtypes.sort();
        assert_eq!(variants, object.subtypes, "{name}");
    }
}

// Follow serde flattening through records and untagged enums.
fn wire_keys(name: &str, items: &BTreeMap<String, &Item>, keys: &mut BTreeSet<String>) {
    let manual: &[&str] = match name {
        "StickerFormatFlags" => &["is_animated", "is_video"],
        "StickerType" => &["sticker_type"],
        "FileMeta" => &["file_id", "file_unique_id", "file_size"],
        "ChatMigration" => &["migrate_to_chat_id", "migrate_from_chat_id"],
        "MessageId" => &["message_id"],
        "InputFile" => return,
        _ => &[],
    };
    if !manual.is_empty() {
        keys.extend(manual.iter().map(|s| s.to_string()));
        return;
    }
    match items[name] {
        Item::Struct(record) => {
            if let Some(raw) = serde_attr(&record.attrs, "into") {
                wire_keys(&raw, items, keys);
                return;
            }
            keys.extend(serde_attr(&record.attrs, "tag"));
            for field in &record.fields {
                if serde_attr(&field.attrs, "skip_serializing").is_some() {
                    continue;
                }
                if serde_attr(&field.attrs, "flatten").is_some() {
                    let ty = if segment(&field.ty).ident == "Option" {
                        inner(&field.ty)
                    } else {
                        &field.ty
                    };
                    if shape(ty) == "MaybeAnonymousUser" {
                        keys.insert("user".into());
                        keys.insert(
                            if name == "PollAnswer" { "voter_chat" } else { "actor_chat" }.into(),
                        );
                    } else if name == "BotFullInfo" && shape(ty) == "User" {
                        // Bots carry only a subset of the shared User fields.
                        keys.extend(["id", "is_bot", "first_name", "username"].map(String::from));
                    } else {
                        wire_keys(&shape(ty), items, keys);
                    }
                } else {
                    keys.insert(wire_name(field));
                }
            }
        }
        Item::Enum(kind) => {
            let internal = serde_attr(&kind.attrs, "tag");
            keys.extend(internal.clone());
            let untagged = serde_attr(&kind.attrs, "untagged").is_some();
            for variant in &kind.variants {
                if internal.is_some() && !matches!(variant.fields, syn::Fields::Unnamed(_)) {
                    keys.extend(
                        variant.fields.iter().map(|f| f.ident.as_ref().unwrap().to_string()),
                    );
                } else if untagged || internal.is_some() {
                    for field in &variant.fields {
                        wire_keys(&shape(&field.ty), items, keys);
                    }
                } else {
                    keys.extend(serde_attr(&variant.attrs, "rename"));
                }
            }
        }
        _ => unreachable!(),
    }
}

fn wire_name(field: &syn::Field) -> String {
    serde_attr(&field.attrs, "rename").unwrap_or_else(|| {
        field.ident.as_ref().unwrap().to_string().trim_start_matches("r#").to_owned()
    })
}

fn variant_tag(kind: &syn::ItemEnum, variant: &syn::Variant) -> String {
    serde_attr(&variant.attrs, "rename").unwrap_or_else(|| {
        assert_eq!(serde_attr(&kind.attrs, "rename_all").as_deref(), Some("snake_case"));
        variant.ident.to_string().to_snake_case()
    })
}

#[test]
fn requester_covers_the_schema_on_every_target() {
    let schema: Schema = serde_json::from_str(SCHEMA).unwrap();
    let files = teloxide_codegen::read_bindings().unwrap();
    let mut file = syn::parse_file("").unwrap();
    for (path, body) in files {
        if path.starts_with("teloxide-methods/src/generated/payloads")
            || ["requester.rs", "bot.rs", "addon.rs"].iter().any(|name| path.ends_with(name))
        {
            file.items.extend(syn::parse_file(&body).unwrap().items);
        }
    }
    let mut records = BTreeMap::new();
    let mut payloads = BTreeMap::new();
    let mut methods = BTreeMap::new();
    let mut addon = BTreeSet::new();
    let mut requests = BTreeMap::new();
    let mut multipart = BTreeSet::new();
    for item in &file.items {
        match item {
            Item::Struct(s) if matches!(s.vis, Visibility::Public(_)) => {
                records.insert(s.ident.to_string(), s);
            }
            Item::Trait(t) if t.ident == "Requester" => {
                for member in &t.items {
                    if let TraitItem::Fn(f) = member {
                        methods.insert(f.sig.ident.to_string(), &f.sig);
                    }
                }
            }
            Item::Impl(i) if i.trait_.is_none() && shape(&i.self_ty) == "Addon" => {
                for member in &i.items {
                    if let ImplItem::Fn(f) = member {
                        if matches!(f.vis, Visibility::Public(_)) {
                            addon.insert(f.sig.ident.to_string());
                        }
                    }
                }
            }
            Item::Impl(i) => {
                let Some((_, path, _)) = &i.trait_ else { continue };
                if path.is_ident("Payload") {
                    payloads.insert(shape(&i.self_ty), i);
                } else if path.is_ident("MultipartPayload") {
                    multipart.insert(shape(&i.self_ty));
                } else if path.is_ident("Requester") {
                    for member in &i.items {
                        if let ImplItem::Type(assoc) = member {
                            if assoc.ident != "Err" {
                                requests.insert(assoc.ident.to_string(), &assoc.ty);
                            }
                        }
                    }
                }
            }
            _ => (),
        }
    }

    assert_eq!(addon, methods.keys().cloned().collect(), "Addon and Requester diverged");
    check_core_signatures(&methods);
    check_core_setters(&file);
    let uploads = upload_types(&schema.types);
    for (wire, method) in schema.methods {
        for &suffix in method.targets(&wire) {
            let name = format!("{wire}{suffix}");
            let payload = name.to_upper_camel_case();
            let signature = methods
                .remove(&name.to_snake_case())
                .unwrap_or_else(|| panic!("missing Requester function for {name}"));
            let expected = method.fields_for(&wire, suffix);
            let required = expected.values().filter(|&&required| required).count();
            assert_eq!(signature.inputs.len(), required + 1, "{payload}");

            let upload =
                method.fields.iter().any(|f| expected.contains_key(&f.name) && f.upload(&uploads));
            let ReturnType::Type(_, request) = &signature.output else { panic!("{payload}") };
            assert_eq!(shape(request), payload, "{payload}");
            let request = requests
                .remove(&payload)
                .unwrap_or_else(|| panic!("missing Bot request for {payload}"));
            let wrapper = if upload { "MultipartRequest" } else { "JsonRequest" };
            assert_eq!(segment(request).ident, wrapper, "{payload}");
            assert_eq!(shape(inner(request)), payload);

            let record = records.remove(&payload).unwrap_or_else(|| panic!("missing {payload}"));
            let fields = record
                .fields
                .iter()
                .map(|field| {
                    assert!(matches!(field.vis, Visibility::Public(_)), "{payload}");
                    let key = serde_attr(&field.attrs, "rename")
                        .unwrap_or_else(|| field.ident.as_ref().unwrap().to_string());
                    if key == "target" {
                        assert!(serde_attr(&field.attrs, "flatten").is_some());
                        assert_eq!(shape(&field.ty), "TargetMessage");
                    }
                    (key, segment(&field.ty).ident != "Option")
                })
                .collect::<BTreeMap<_, _>>();
            assert_eq!(fields, expected, "{payload}");
            assert_eq!(multipart.remove(&payload), upload, "{payload}");

            let implementation = payloads
                .remove(&payload)
                .unwrap_or_else(|| panic!("missing Payload impl for {payload}"));
            let mut method_name = None;
            let mut output = None;
            for member in &implementation.items {
                match member {
                    ImplItem::Const(c) if c.ident == "NAME" => method_name = Some(string(&c.expr)),
                    ImplItem::Type(t) if t.ident == "Output" => output = Some(shape(&t.ty)),
                    _ => (),
                }
            }
            assert_eq!(method_name.as_deref(), Some(wire.as_str()), "{payload}");
            let index = usize::from(suffix.starts_with("Inline") && method.returns.len() > 1);
            let result = match method.returns[index].as_str() {
                "Boolean" => "True",
                "Integer" => "u32",
                ty => ty,
            };
            assert_eq!(output.as_deref(), Some(result), "{payload}");
        }
    }
    // Historical aliases on Requester refer to another associated type.
    // They must not introduce their own payload or HTTP method.
    for (name, ty) in requests {
        let Type::Path(path) = ty else { panic!("unexpected request: {name}") };
        assert_eq!(path.path.segments[0].ident, "Self", "unexpected request: {name}");
        assert!(methods.remove(&name.to_snake_case()).is_some(), "missing alias: {name}");
    }
    assert!(records.is_empty(), "unexpected payload structs: {:?}", records.keys());
    assert!(methods.is_empty(), "unexpected methods: {:?}", methods.keys());
    assert!(payloads.is_empty(), "unexpected payloads: {:?}", payloads.keys());
    assert!(multipart.is_empty(), "unexpected multipart impls: {multipart:?}");
}

// Each public field in core's impl_payload! macro supplies a method on
// the associated setter trait. Check the names even for removed wire fields
// that now need a compatibility shim.
fn check_core_setters(file: &syn::File) {
    use proc_macro2::{Delimiter, TokenStream, TokenTree};

    fn public_names(stream: TokenStream, names: &mut Vec<String>) {
        let mut tokens = stream.into_iter();
        while let Some(token) = tokens.next() {
            match token {
                TokenTree::Ident(keyword) if keyword == "pub" => {
                    let Some(TokenTree::Ident(name)) = tokens.next() else {
                        panic!("expected name after pub")
                    };
                    names.push(name.to_string());
                }
                TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                    public_names(group.stream(), names);
                }
                _ => {}
            }
        }
    }

    let mut setters = BTreeMap::new();
    for item in &file.items {
        let Item::Trait(t) = item else { continue };
        let methods = t
            .items
            .iter()
            .filter_map(|member| match member {
                TraitItem::Fn(f) => Some(f.sig.ident.to_string()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        setters.insert(t.ident.to_string(), methods);
    }

    let mut originals = BTreeMap::new();
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../teloxide-core/src/payloads");
    for path in std::fs::read_dir(dir).unwrap() {
        let path = path.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        for item in syn::parse_file(&source).unwrap().items {
            let Item::Macro(item) = item else { continue };
            if !item.mac.path.is_ident("impl_payload") {
                continue;
            }
            let mut names = vec![];
            public_names(item.mac.tokens, &mut names);
            let payload = names.remove(0);
            originals.insert(payload, names);
        }
    }

    for (name, fields) in originals {
        let payload = match name.as_str() {
            "KickChatMember" => "BanChatMember",
            "GetChatMembersCount" => "GetChatMemberCount",
            name => name,
        };
        let methods = &setters[&format!("{payload}Setters")];
        for setter in fields {
            assert!(methods.contains(&setter), "missing {payload}Setters::{setter}");
        }
    }
}

// Keep existing method calls and generic wrappers valid when Telegram
// changes which arguments it marks as required.
fn check_core_signatures(generated: &BTreeMap<String, &syn::Signature>) {
    fn arguments(signature: &syn::Signature) -> Vec<String> {
        signature
            .inputs
            .iter()
            .filter_map(|arg| {
                let syn::FnArg::Typed(arg) = arg else { return None };
                let syn::Pat::Ident(name) = arg.pat.as_ref() else {
                    panic!("expected named argument")
                };
                Some(name.ident.to_string())
            })
            .collect()
    }

    let core =
        syn::parse_file(include_str!("../../teloxide-core/src/requests/requester.rs")).unwrap();
    let requester = core
        .items
        .iter()
        .find_map(|item| match item {
            Item::Trait(t) if t.ident == "Requester" => Some(t),
            _ => None,
        })
        .unwrap();
    for member in &requester.items {
        let TraitItem::Fn(method) = member else { continue };
        let name = &method.sig.ident;
        let new =
            generated.get(&name.to_string()).unwrap_or_else(|| panic!("missing Requester::{name}"));
        assert_eq!(arguments(new), arguments(&method.sig), "Requester::{name}");
        assert_eq!(
            new.generics.params.len(),
            method.sig.generics.params.len(),
            "Requester::{name}"
        );
        let ReturnType::Type(_, old_output) = &method.sig.output else { panic!("{name}") };
        let ReturnType::Type(_, new_output) = &new.output else { panic!("{name}") };
        assert_eq!(shape(new_output), shape(old_output), "Requester::{name}");
    }
}

impl Method {
    fn targets(&self, wire: &str) -> &'static [&'static str] {
        let has = |key| self.fields.iter().any(|f| f.name == key);
        match wire {
            "getGameHighScores" => &[""],
            "editMessageText" => &["", "Inline", "Rich", "InlineRich"],
            "editEphemeralMessageText" => &["", "Rich"],
            "sendGift" | "deleteMessageReaction" | "deleteAllMessageReactions" => &["", "Chat"],
            _ if has("inline_message_id") => &["", "Inline"],
            _ if has("ephemeral_message_parameters") => &["", "Ephemeral"],
            _ => &[""],
        }
    }

    fn fields_for(&self, wire: &str, suffix: &str) -> BTreeMap<String, bool> {
        let mut fields: BTreeMap<_, _> =
            self.fields.iter().map(|f| (f.name.clone(), f.required)).collect();
        if wire == "getGameHighScores" {
            for key in ["chat_id", "message_id", "inline_message_id"] {
                assert_eq!(fields.remove(key), Some(false));
            }
            fields.insert("target".to_owned(), true);
            return fields;
        }
        let targets = self.targets(wire);
        let mut choose = |key: &str, required: bool| {
            if required {
                *fields.get_mut(key).unwrap() = true;
            } else {
                fields.remove(key);
            }
        };
        if targets.contains(&"Inline") {
            let inline = suffix.starts_with("Inline");
            choose("inline_message_id", inline);
            choose("chat_id", !inline);
            choose("message_id", !inline);
        }
        if targets.contains(&"Rich") {
            choose("rich_message", suffix.ends_with("Rich"));
            choose("text", !suffix.ends_with("Rich"));
        }
        if targets.contains(&"Chat") {
            choose("user_id", suffix != "Chat");
            choose(if wire == "sendGift" { "chat_id" } else { "actor_chat_id" }, suffix == "Chat");
        }
        if targets.contains(&"Ephemeral") {
            choose("chat_id", suffix != "Ephemeral");
            if suffix == "Ephemeral" {
                choose("ephemeral_message_parameters", true);
            }
        }
        fields
    }
}

// Compute upload reachability directly from Telegram's records and unions.
// Repeated scans avoid assumptions about declaration order and handle cycles.
fn upload_types(types: &BTreeMap<String, Object>) -> BTreeSet<&str> {
    let mut uploads = BTreeSet::from(["InputFile"]);
    loop {
        let before = uploads.len();
        for (name, object) in types {
            if object.fields.iter().any(|field| field.upload(&uploads))
                || object.subtypes.iter().any(|subtype| uploads.contains(subtype.as_str()))
            {
                uploads.insert(name.as_str());
            }
        }
        if uploads.len() == before {
            return uploads;
        }
    }
}

impl Field {
    fn upload(&self, uploads: &BTreeSet<&str>) -> bool {
        self.types.iter().any(|ty| uploads.contains(ty.trim_start_matches("Array of ")))
            || (self.types == ["String"] && self.description.contains("attach://"))
    }
}

fn serde_attr(attrs: &[Attribute], key: &str) -> Option<String> {
    for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        let options =
            attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated).unwrap();
        for option in options {
            match option {
                Meta::NameValue(n) if n.path.is_ident(key) => return Some(string(&n.value)),
                Meta::Path(p) if p.is_ident(key) => return Some(String::new()),
                _ => (),
            }
        }
    }
    None
}

fn string(expr: &Expr) -> String {
    let Expr::Lit(literal) = expr else { panic!("expected literal") };
    let Lit::Str(value) = &literal.lit else { panic!("expected string") };
    value.value()
}

fn segment(ty: &Type) -> &syn::PathSegment {
    let Type::Path(path) = ty else { panic!("expected named type") };
    path.path.segments.last().unwrap()
}

fn inner(ty: &Type) -> &Type {
    let PathArguments::AngleBracketed(args) = &segment(ty).arguments else {
        panic!("expected generic")
    };
    let GenericArgument::Type(item) = &args.args[0] else { panic!("expected type argument") };
    item
}

fn is_named(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == name))
}

fn shape(ty: &Type) -> String {
    match segment(ty).ident.to_string().as_str() {
        "Vec" => format!("Array of {}", shape(inner(ty))),
        "Box" => shape(inner(ty)),
        name => name.to_owned(),
    }
}

#[test]
fn throttling_matches_core_and_covers_new_message_sends() {
    use serde_json::{json, Value};

    let mut schema: Value = serde_json::from_str(SCHEMA).unwrap();
    schema["methods"]["sendExample"] = json!({
        "name":"sendExample", "returns":["Message"],
        "fields":[{"name":"chat_id","types":["Integer","String"],"required":true}]
    });
    let methods = generate_methods(&schema.to_string()).unwrap();
    let mut wrapped = BTreeSet::new();
    for item in syn::parse_file(&methods).unwrap().items {
        let Item::Impl(i) = item else { continue };
        if !is_named(&i.self_ty, "Throttle") {
            continue;
        }
        for member in i.items {
            if let ImplItem::Type(t) = member {
                if shape(&t.ty) == "ThrottlingRequest" {
                    wrapped.insert(t.ident.to_string().to_snake_case());
                }
            }
        }
    }

    let core = include_str!("../../teloxide-core/src/adaptors/throttle/requester_impl.rs")
        .split_whitespace()
        .collect::<String>();
    for (hooks, expected) in [("f,fty", true), ("fid,ftyid", false)] {
        let (before, _) = core.split_once(&format!("=>{hooks}}}")).unwrap();
        let (_, list) = before.rsplit_once("requester_forward!{").unwrap();
        for name in list.split(',').filter(|name| !name.is_empty()) {
            assert_eq!(wrapped.contains(name), expected, "throttle policy for {name}");
        }
    }
    for name in [
        "send_live_photo",
        "send_rich_message",
        "send_widget",
        "send_shared_widget",
        "send_example",
    ] {
        assert!(wrapped.contains(name), "missing throttle for {name}");
    }
    for name in [
        "send_chat_action",
        "send_message_draft",
        "send_message_ephemeral",
        "edit_message_text",
        "get_me",
    ] {
        assert!(!wrapped.contains(name), "unexpected throttle for {name}");
    }
}
