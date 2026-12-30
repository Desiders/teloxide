use serde::Deserialize;

use super::{Field, RawField, Schema, TypeKind};

#[derive(Deserialize)]
pub(super) struct RawMethod {
    name: String,
    #[serde(default)]
    href: String,
    #[serde(default)]
    description: Vec<String>,
    #[serde(default)]
    pub(super) fields: Vec<RawField>,
    returns: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Method {
    pub name: String,
    pub wire_name: String,
    pub description: Vec<String>,
    pub href: String,
    pub fields: Vec<Field>,
    pub output: TypeKind,
}

impl Schema {
    pub(super) fn normalize_methods(&self) -> Result<Vec<Method>, String> {
        let mut methods = vec![];
        for (wire, raw) in &self.methods {
            if wire != &raw.name {
                return Err(format!("method key {wire} does not match {}", raw.name));
            }
            let fields = self.fields(wire, &raw.fields, true)?;
            let has = |key: &str| fields.iter().any(|f| f.name == key);
            let inline = has("inline_message_id") && has("chat_id") && has("message_id");
            for result in &raw.returns {
                self.check_reference(result, &format!("{wire}.returns"))?;
            }
            let output = match raw.returns.as_slice() {
                [ty] if ty == "Boolean" => TypeKind::Scalar("True"),
                [ty] if ty == "Integer" && wire == "getChatMemberCount" => TypeKind::Integer("u32"),
                [ty] => TypeKind::parse(ty),
                pair if inline && pair == ["Message", "Boolean"] => TypeKind::parse("Message"),
                other => return Err(format!("{wire}: unsupported result {other:?}")),
            };
            let base = Method {
                name: wire.clone(),
                wire_name: wire.clone(),
                output,
                fields,
                href: raw.href.clone(),
                description: raw.description.clone(),
            };
            for target in base.targets(inline, raw.returns.len() > 1) {
                if target.has("text") && target.has("rich_message") {
                    methods.push(target.select("", &["text"], &["rich_message"]));
                    methods.push(target.select("Rich", &["rich_message"], &["text"]));
                } else {
                    methods.push(target);
                }
            }
        }
        Ok(methods)
    }
}

impl Method {
    fn has(&self, key: &str) -> bool {
        self.fields.iter().any(|field| field.name == key)
    }

    fn select(&self, suffix: &str, required: &[&str], omit: &[&str]) -> Self {
        let mut variant = self.clone();
        variant.name.push_str(suffix);
        variant.fields.retain(|f| !omit.contains(&f.name.as_str()));
        for field in &mut variant.fields {
            field.required |= required.contains(&field.name.as_str());
        }
        variant
    }

    // One Telegram endpoint can have several mutually exclusive sets of
    // arguments. Follow Requester's sibling methods, retaining the wire name.
    fn targets(mut self, inline: bool, inline_returns_true: bool) -> Vec<Self> {
        match self.name.as_str() {
            "getGameHighScores" if inline => {
                self.fields.retain(|f| {
                    !matches!(f.name.as_str(), "chat_id" | "message_id" | "inline_message_id")
                });
                self.fields.push(Field {
                    name: "target".into(),
                    kind: TypeKind::Scalar("TargetMessage"),
                    description: "Target message in a chat or inline.".into(),
                    required: true,
                    upload: false,
                    flatten: true,
                });
                vec![self]
            }
            _ if inline => {
                let mut sibling =
                    self.select("Inline", &["inline_message_id"], &["chat_id", "message_id"]);
                if inline_returns_true {
                    sibling.output = TypeKind::Scalar("True");
                }
                vec![self.select("", &["chat_id", "message_id"], &["inline_message_id"]), sibling]
            }
            "sendGift" => vec![
                self.select("", &["user_id"], &["chat_id"]),
                self.select("Chat", &["chat_id"], &["user_id"]),
            ],
            _ if self.has("actor_chat_id") && self.has("user_id") => vec![
                self.select("", &["user_id"], &["actor_chat_id"]),
                self.select("Chat", &["actor_chat_id"], &["user_id"]),
            ],
            _ if self.has("ephemeral_message_parameters") && self.has("chat_id") => vec![
                self.select("", &["chat_id"], &[]),
                self.select("Ephemeral", &["ephemeral_message_parameters"], &["chat_id"]),
            ],
            _ => vec![self],
        }
    }
}
