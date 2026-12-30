use std::{
    future::IntoFuture,
    ops::{Deref, DerefMut},
};

use serde::{de::DeserializeOwned, Serialize};

use crate::{
    requests::{HasPayload, Payload, Request, ResponseResult},
    Bot, RequestError,
};

/// A Telegram request sent as JSON.
#[must_use = "Requests are lazy and do nothing unless sent"]
#[derive(Clone)]
pub struct JsonRequest<P> {
    bot: Bot,
    payload: P,
}

impl<P> JsonRequest<P> {
    pub const fn new(bot: Bot, payload: P) -> Self {
        Self { bot, payload }
    }
}

impl<P> Request for JsonRequest<P>
where
    P: Payload + Serialize + 'static,
    P::Output: DeserializeOwned,
{
    type Err = RequestError;

    #[cfg(not(feature = "nightly"))]
    type Send = Self::SendRef;
    #[cfg(feature = "nightly")]
    type Send = impl std::future::Future<Output = ResponseResult<P::Output>> + Send + 'static;

    #[cfg(not(feature = "nightly"))]
    type SendRef = futures::future::BoxFuture<'static, ResponseResult<P::Output>>;
    #[cfg(feature = "nightly")]
    type SendRef = impl std::future::Future<Output = ResponseResult<P::Output>> + Send + 'static;

    fn send(self) -> Self::Send {
        self.send_ref()
    }

    fn send_ref(&self) -> Self::SendRef {
        // The future owns the serialized bytes, so neither path clones the payload.
        let future = self.bot.execute_json(&self.payload);
        #[cfg(not(feature = "nightly"))]
        let future = Box::pin(future);
        future
    }
}

impl<P> IntoFuture for JsonRequest<P>
where
    P: Payload + Serialize + 'static,
    P::Output: DeserializeOwned,
{
    type Output = ResponseResult<P::Output>;
    type IntoFuture = <Self as Request>::Send;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}

impl<P: Payload> HasPayload for JsonRequest<P> {
    type Payload = P;

    fn payload_mut(&mut self) -> &mut P {
        &mut self.payload
    }

    fn payload_ref(&self) -> &P {
        &self.payload
    }
}

impl<P: Payload + Serialize> Deref for JsonRequest<P> {
    type Target = P;

    fn deref(&self) -> &P {
        self.payload_ref()
    }
}

impl<P: Payload + Serialize> DerefMut for JsonRequest<P> {
    fn deref_mut(&mut self) -> &mut P {
        self.payload_mut()
    }
}
