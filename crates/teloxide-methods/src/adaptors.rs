//! Requester adaptors for the generated payloads.
use std::future::IntoFuture;

use crate::{
    requests::{HasPayload, Output, Request},
    types::ParseMode,
};

mod default_parse_mode;
mod default_parse_modes;

#[cfg(feature = "cache_me")]
pub mod cache_me;
#[cfg(feature = "cache_me")]
pub use cache_me::CacheMe;
#[cfg(feature = "erased")]
pub mod erased;
#[cfg(feature = "erased")]
pub use erased::ErasedRequester;
#[cfg(feature = "throttle")]
pub mod throttle;
#[cfg(feature = "throttle")]
pub use throttle::Throttle;
#[cfg(feature = "trace_adaptor")]
pub mod trace;
#[cfg(feature = "trace_adaptor")]
pub use trace::{Trace, TraceRequest};

/// Requester that fills in missing modes when a message is sent.
///
/// The constructor and getter use the same [`ParseMode`] as the payloads.
#[derive(Clone, Debug)]
pub struct DefaultParseMode<B> {
    bot: B,
    mode: ParseMode,
}

impl<B> DefaultParseMode<B> {
    pub fn new(bot: B, mode: ParseMode) -> Self {
        Self { bot, mode }
    }

    pub fn inner(&self) -> &B {
        &self.bot
    }

    pub fn into_inner(self) -> B {
        self.bot
    }

    pub fn parse_mode(&self) -> ParseMode {
        self.mode
    }
}

pub use crate::requests::RequesterExt;

// The private visitor in core only recognizes its own payloads.
pub(crate) trait ApplyParseMode {
    fn apply_parse_mode(&mut self, mode: ParseMode);
}

/// Apply the default when sending, after all setters have run.
#[derive(Clone, Debug)]
#[must_use = "Requests do nothing unless sent"]
pub struct DefaultParseModeRequest<R> {
    pub(crate) inner: R,
    pub(crate) mode: ParseMode,
}

impl<R: HasPayload> HasPayload for DefaultParseModeRequest<R> {
    type Payload = R::Payload;

    fn payload_ref(&self) -> &Self::Payload {
        self.inner.payload_ref()
    }

    fn payload_mut(&mut self) -> &mut Self::Payload {
        self.inner.payload_mut()
    }
}

impl<R> Request for DefaultParseModeRequest<R>
where
    R: Request + Clone,
    R::Payload: ApplyParseMode,
{
    type Err = R::Err;
    type Send = R::Send;
    type SendRef = R::Send;

    fn send(mut self) -> Self::Send {
        self.inner.payload_mut().apply_parse_mode(self.mode);
        self.inner.send()
    }

    fn send_ref(&self) -> Self::SendRef {
        self.clone().send()
    }
}

impl<R> IntoFuture for DefaultParseModeRequest<R>
where
    Self: Request,
{
    type Output = Result<Output<Self>, <Self as Request>::Err>;
    type IntoFuture = <Self as Request>::Send;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}
