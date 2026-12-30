//! A handler can opt into one new request without changing its prelude.
use teloxide::{
    payloads,
    prelude::*,
    requests::{HasPayload, JsonRequest, MultipartRequest},
    types::{InputFile, MessageId, ParseMode},
};
use teloxide_methods::{addon, payloads as generated, setters::*, types::InputRichMessage};

#[test]
fn existing_handlers_can_mix_core_and_generated_calls() {
    let bot = Bot::new("token");
    let chat = ChatId(42);
    let api = addon(&bot);

    let original: JsonRequest<payloads::SendMessage> =
        bot.send_message(chat, "old").disable_notification(true);
    let updated: JsonRequest<teloxide_methods::payloads::SendMessage> =
        api.send_message(chat, "new").disable_notification(true);
    let rich = api
        .send_rich_message(chat, InputRichMessage::html("<b>Hello</b>"))
        .disable_notification(true);
    assert_eq!(original.payload_ref().disable_notification, Some(true));
    assert_eq!(updated.payload_ref().disable_notification, Some(true));
    assert_eq!(rich.payload_ref().disable_notification, Some(true));

    // The usual adaptor still resolves to teloxide's Requester.
    let adapted = bot.parse_mode(ParseMode::Html);
    let _request = adapted.send_message(chat, "formatted").disable_notification(false);
}

#[test]
fn generated_requests_use_the_same_client_and_transport() {
    let bot = Bot::new("token");
    let api = addon(&bot);
    let chat = ChatId(42);
    let id = MessageId(7);
    let delete: JsonRequest<generated::DeleteMessage> = api.delete_message(chat, id);
    let _photo: MultipartRequest<generated::SetChatPhoto> =
        api.set_chat_photo(chat, InputFile::memory("photo"));
    let name: JsonRequest<generated::GetMyName> = api.get_my_name().language_code("en");
    assert_eq!(delete.payload_ref().message_id.0, id.0);
    assert_eq!(name.payload_ref().language_code.as_deref(), Some("en"));
}
