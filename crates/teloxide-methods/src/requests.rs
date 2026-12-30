//! Telegram API requests.

#[path = "../../teloxide-core/src/requests/has_payload.rs"]
mod has_payload;
mod json;
mod multipart;
#[path = "../../teloxide-core/src/requests/payload.rs"]
mod payload;
#[path = "../../teloxide-core/src/requests/request.rs"]
mod request;
mod requester;
mod requester_arc;
mod requester_box;
#[path = "../../teloxide-core/src/requests/requester_ext.rs"]
mod requester_ext;
mod requester_mut;
mod requester_rc;
mod requester_ref;

pub use has_payload::HasPayload;
pub use json::JsonRequest;
pub use multipart::MultipartRequest;
pub use payload::Payload;
pub use request::Request;
pub use requester::Requester;
pub use requester_ext::RequesterExt;

use crate::types::InputFile;

/// A type that is returned after making a request to Telegram.
pub type ResponseResult<T> = Result<T, crate::RequestError>;

/// An output type of [`Payload`] in [`HasPayload`].
pub type Output<T> = <<T as HasPayload>::Payload as Payload>::Output;

/// Payloads that need to be sent as `multipart/form-data` because they contain
/// files inside.
pub trait MultipartPayload: Payload {
    fn copy_files(&self, into: &mut dyn FnMut(InputFile));
    fn move_files(&mut self, into: &mut dyn FnMut(InputFile));
}
