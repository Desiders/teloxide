use serde_json::{from_value, json};
use teloxide_types::Chat;

pub fn private_chat(id: i64) -> Chat {
    from_value(json!({"type": "private", "id": id})).unwrap()
}
