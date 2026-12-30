//! Requester adaptors for the generated payloads.
use std::future::IntoFuture;

use crate::{
    requests::{HasPayload, Output, Request, Requester},
    types::ParseMode,
};

#[cfg(feature = "cache_me")]
pub use crate::core_adaptors::cache_me::{self, CacheMe};
#[cfg(feature = "throttle")]
pub use crate::core_adaptors::throttle::{self, Throttle};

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

#[cfg(feature = "trace_adaptor")]
pub mod trace {
    pub use super::tracing::TraceRequest;
    pub use teloxide_core::adaptors::trace::{Settings, Trace};
}
#[cfg(feature = "trace_adaptor")]
mod tracing;
#[cfg(feature = "trace_adaptor")]
pub use trace::{Trace, TraceRequest};

#[cfg(feature = "erased")]
pub mod erased {
    pub use super::ErasedRequester;
    pub use teloxide_core::adaptors::erased::ErasedRequest;
}

/// A requester whose concrete type is hidden. Core erases the resulting
/// requests and their futures, including multipart requests.
#[cfg(feature = "erased")]
pub struct ErasedRequester<'a, E> {
    pub(crate) inner: std::sync::Arc<dyn crate::forwarding::Erasable<'a, E> + 'a>,
}

#[cfg(feature = "erased")]
impl<'a, E> ErasedRequester<'a, E> {
    pub fn new<B: Requester<Err = E> + 'a>(requester: B) -> Self {
        Self { inner: std::sync::Arc::new(requester) }
    }
}

#[cfg(feature = "erased")]
impl<E> Clone for ErasedRequester<'_, E> {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone() }
    }
}

/// Adapt a generated requester without changing the configured HTTP client.
pub trait RequesterExt: Requester {
    /// Cache successful `get_me` responses across clones.
    #[cfg(feature = "cache_me")]
    #[must_use]
    fn cache_me(self) -> CacheMe<Self>
    where
        Self: Sized,
    {
        CacheMe::new(self)
    }

    /// Spawn the rate-limit worker for messages sent to chats.
    #[cfg(feature = "throttle")]
    #[must_use]
    fn throttle(self, limits: throttle::Limits) -> Throttle<Self>
    where
        Self: Sized + Clone + Send + Sync + 'static,
        Self::GetChat: Send,
    {
        Throttle::new_spawn(self, limits)
    }

    /// Log requests and responses with the selected verbosity.
    #[cfg(feature = "trace_adaptor")]
    #[must_use]
    fn trace(self, settings: trace::Settings) -> Trace<Self>
    where
        Self: Sized,
    {
        Trace::new(self, settings)
    }

    /// Erase the requester type while retaining its generated payloads.
    #[cfg(feature = "erased")]
    #[must_use]
    fn erase<'a>(self) -> ErasedRequester<'a, Self::Err>
    where
        Self: Sized + 'a,
    {
        ErasedRequester::new(self)
    }

    /// Apply a default to text and captions without overriding explicit
    /// formatting.
    #[must_use]
    fn parse_mode(self, mode: ParseMode) -> DefaultParseMode<Self>
    where
        Self: Sized,
    {
        DefaultParseMode::new(self, mode)
    }
}

impl<R: Requester> RequesterExt for R {}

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
