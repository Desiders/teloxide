use std::{
    future::IntoFuture,
    ops::{Deref, DerefMut},
};

use serde::{de::DeserializeOwned, Serialize};

use crate::{
    requests::{HasPayload, MultipartPayload, Payload, Request, ResponseResult},
    Bot, RequestError,
};

/// A Telegram request sent as `multipart/form-data`.
#[must_use = "Requests are lazy and do nothing unless sent"]
#[derive(Clone)]
pub struct MultipartRequest<P> {
    bot: Bot,
    payload: P,
}

impl<P> MultipartRequest<P> {
    pub const fn new(bot: Bot, payload: P) -> Self {
        Self { bot, payload }
    }
}

impl<P> Request for MultipartRequest<P>
where
    P: MultipartPayload + Serialize + 'static,
    P::Output: DeserializeOwned,
{
    type Err = RequestError;

    #[cfg(not(feature = "nightly"))]
    type Send = futures::future::BoxFuture<'static, ResponseResult<P::Output>>;
    #[cfg(feature = "nightly")]
    type Send = impl std::future::Future<Output = ResponseResult<P::Output>> + Send + 'static;

    #[cfg(not(feature = "nightly"))]
    type SendRef = Self::Send;
    #[cfg(feature = "nightly")]
    type SendRef = impl std::future::Future<Output = ResponseResult<P::Output>> + Send + 'static;

    fn send(mut self) -> Self::Send {
        // Moving the files lets a uniquely owned reader stream without a replay buffer.
        let future = self.bot.execute_multipart(&mut self.payload);
        #[cfg(not(feature = "nightly"))]
        let future = Box::pin(future);
        future
    }

    fn send_ref(&self) -> Self::SendRef {
        let future = self.bot.execute_multipart_ref(&self.payload);
        #[cfg(not(feature = "nightly"))]
        let future = Box::pin(future);
        future
    }
}

impl<P> IntoFuture for MultipartRequest<P>
where
    P: MultipartPayload + Serialize + 'static,
    P::Output: DeserializeOwned,
{
    type Output = ResponseResult<P::Output>;
    type IntoFuture = <Self as Request>::Send;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}

impl<P: Payload> HasPayload for MultipartRequest<P> {
    type Payload = P;

    fn payload_mut(&mut self) -> &mut P {
        &mut self.payload
    }

    fn payload_ref(&self) -> &P {
        &self.payload
    }
}

impl<P> Deref for MultipartRequest<P>
where
    P: MultipartPayload + 'static,
    P::Output: DeserializeOwned,
{
    type Target = P;

    fn deref(&self) -> &P {
        self.payload_ref()
    }
}

impl<P> DerefMut for MultipartRequest<P>
where
    P: MultipartPayload + 'static,
    P::Output: DeserializeOwned,
{
    fn deref_mut(&mut self) -> &mut P {
        self.payload_mut()
    }
}
