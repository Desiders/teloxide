//! A mixed handler can compile and still fail dptree's runtime type check.
use std::ops::ControlFlow;

use serde_json::{from_value, json, to_value};
use teloxide::{
    dispatching::dialogue::InMemStorage, prelude::*, requests::HasPayload,
    sugar::bot::BotMessagesExt,
};
use teloxide_addon as teloxide;

#[cfg(feature = "macros")]
#[tokio::test]
async fn commands_receive_the_generated_bot_profile_and_message() {
    use teloxide::{sugar::request::RequestReplyExt, utils::command::BotCommands};
    use teloxide_core::types::BotFullInfo;

    #[derive(Clone, BotCommands)]
    #[command(rename_rule = "lowercase")]
    enum Command {
        Start,
    }

    let bot = Bot::new("token");
    let handler = Update::filter_message().filter_command::<Command>().endpoint(
        |bot: Bot, msg: Message, me: BotFullInfo, _: Command| async move {
            assert!(me.supports_guest_queries);
            let reply = bot.send_message(msg.chat.id, me.username()).reply_to(msg);
            assert_eq!(
                to_value(reply.payload_ref()).unwrap(),
                json!({"chat_id": 42, "text": "TestBot", "reply_parameters": {"message_id": 7}})
            );
            respond(())
        },
    );
    let _dispatcher = Dispatcher::builder(bot.clone(), handler.clone()).build();
    let me: BotFullInfo = from_value(json!({
        "id": 1, "is_bot": true, "first_name": "Test", "username": "TestBot",
        "supports_guest_queries": true
    }))
    .unwrap();
    let update: teloxide_core::types::Update = from_value(json!({
        "update_id": 1, "message": {
            "message_id": 7, "date": 123, "chat": {"id": 42, "type": "private"},
            "text": "/start@TestBot"
        }
    }))
    .unwrap();
    let result = handler.dispatch(dptree::deps![bot, update, me]).await;
    assert!(matches!(result, ControlFlow::Break(Ok(()))));
}

#[tokio::test]
async fn callback_dialogue_and_edit_target_the_same_chat() {
    type Store = InMemStorage<()>;
    let bot = Bot::new("token");
    let storage = Store::new();
    let handler = Update::filter_callback_query()
        .enter_dialogue::<CallbackQuery, Store, ()>()
        .endpoint(|bot: Bot, query: CallbackQuery, dialogue: Dialogue<(), Store>| async move {
            assert_eq!(dialogue.chat_id(), ChatId(42));
            let edit = bot.edit_text(query.regular_message().unwrap(), "Done");
            assert_eq!(
                to_value(edit.payload_ref()).unwrap(),
                json!({"chat_id": 42, "message_id": 7, "text": "Done"})
            );
            respond(())
        });
    let _dispatcher = Dispatcher::builder(bot.clone(), handler.clone())
        .dependencies(dptree::deps![storage.clone()])
        .build();
    let update: teloxide_core::types::Update = from_value(json!({
        "update_id": 2, "callback_query": {
            "id": "q", "chat_instance": "chat", "data": "done",
            "from": {"id": 42, "first_name": "Ann", "is_bot": false},
            "message": {
                "message_id": 7, "date": 123, "chat": {"id": 42, "type": "private"},
                "text": "Ready?"
            }
        }
    }))
    .unwrap();
    let result = handler.dispatch(dptree::deps![bot, update, storage]).await;
    assert!(matches!(result, ControlFlow::Break(Ok(()))));
}
