use serde_json::json;
use teloxide_codegen::generate_types;

#[test]
fn optional_chat_fields_follow_their_declared_chat_kinds() {
    let field = |name: &str, description: &str| json!({"name": name, "types": ["String"], "required": false, "description": description});
    let tag = json!({"name":"type", "types":["String"], "required":true});
    let schema = json!({"types":{
        "Chat":{"name":"Chat","fields":[tag, field("badge","Optional. For groups, a badge")]},
        "ChatFullInfo":{"name":"ChatFullInfo","fields":[
            tag,
            field("title",""),
            field("username",""),
            field("alias","Optional. For private chats, the name of the user's channel"),
            field("notice","Optional. For supergroups, a notice"),
            field("rule","Optional. Rule, for groups and supergroups"),
            field("badge","Optional. Badge; for private chats, supergroups and channels"),
            field("topic","Optional. For groups, supergroups and channel chats, the topic"),
            field("reference","Optional. A link to a channel"),
        ]}
    }});
    let generated = generate_types(&schema.to_string()).unwrap();
    let file = syn::parse_file(&generated).unwrap();
    let owners = |key: &str| {
        file.items
            .iter()
            .filter_map(|item| {
                let syn::Item::Struct(record) = item else { return None };
                record
                    .fields
                    .iter()
                    .any(|f| f.ident.as_ref().is_some_and(|id| id == key))
                    .then(|| record.ident.to_string())
            })
            .collect::<Vec<_>>()
    };
    let private = "ChatFullInfoPrivate";
    let channel = "ChatFullInfoPublicChannel";
    let group = "ChatFullInfoPublicGroup";
    let supergroup = "ChatFullInfoPublicSupergroup";
    assert_eq!(owners("title"), ["ChatFullInfoPublic"]);
    assert_eq!(owners("username"), [private, channel, supergroup]);
    assert_eq!(owners("alias"), [private]);
    assert_eq!(owners("notice"), [supergroup]);
    assert_eq!(owners("rule"), [group, supergroup]);
    assert_eq!(owners("badge"), ["ChatPublic", private, channel, supergroup]);
    assert_eq!(owners("topic"), ["ChatFullInfoPublic"]);
    assert_eq!(owners("reference"), ["ChatFullInfo"]);
}
