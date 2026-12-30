//! Teloxide names for inline message content and access to callback messages.

use crate::{CallbackQuery, MaybeInaccessibleMessage, Message, User};

pub use crate::{
    InputContactMessageContent as InputMessageContentContact,
    InputInvoiceMessageContent as InputMessageContentInvoice,
    InputLocationMessageContent as InputMessageContentLocation,
    InputTextMessageContent as InputMessageContentText,
    InputVenueMessageContent as InputMessageContentVenue,
};

impl CallbackQuery {
    /// Returns the originating message when it is still accessible.
    #[must_use]
    pub fn regular_message(&self) -> Option<&Message> {
        self.message.as_ref().and_then(MaybeInaccessibleMessage::regular_message)
    }

    /// The sender followed by users mentioned in the originating message.
    /// A user may appear more than once.
    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        std::iter::once(&self.from)
            .chain(self.regular_message().into_iter().flat_map(Message::mentioned_users))
    }
}
