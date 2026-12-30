use std::{fmt::Debug, future::IntoFuture};

use futures::{future::Inspect, FutureExt};

use super::trace::Settings;
use crate::requests::{HasPayload, Output, Payload, Request};

// Core's TraceRequest constructor is private. Use the same settings on the
// generated request, inspecting its existing future without boxing it.
#[derive(Clone)]
#[must_use = "Requests do nothing unless sent"]
pub struct TraceRequest<R> {
    inner: R,
    settings: Settings,
}

type InspectResponse<R> = fn(&Result<Output<R>, <R as Request>::Err>);

impl<R: Request> TraceRequest<R> {
    pub(crate) fn new(inner: R, settings: Settings) -> Self {
        Self { inner, settings }
    }

    fn trace(&self) -> InspectResponse<R>
    where
        R::Payload: Debug,
        Output<R>: Debug,
    {
        if self.settings.contains(Settings::TRACE_REQUESTS_VERBOSE) {
            log::trace!("Sending `{}` request: {:?}", R::Payload::NAME, self.payload_ref());
        } else if self.settings.contains(Settings::TRACE_REQUESTS) {
            log::trace!("Sending `{}` request", R::Payload::NAME);
        }

        if self.settings.contains(Settings::TRACE_RESPONSES_VERBOSE) {
            |result| log::trace!("Got response from `{}` request: {:?}", R::Payload::NAME, result)
        } else if self.settings.contains(Settings::TRACE_RESPONSES) {
            |_| log::trace!("Got response from `{}` request", R::Payload::NAME)
        } else {
            |_| {}
        }
    }
}

impl<R: HasPayload> HasPayload for TraceRequest<R> {
    type Payload = R::Payload;

    fn payload_mut(&mut self) -> &mut Self::Payload {
        self.inner.payload_mut()
    }

    fn payload_ref(&self) -> &Self::Payload {
        self.inner.payload_ref()
    }
}

impl<R: Request> Request for TraceRequest<R>
where
    R::Payload: Debug,
    Output<R>: Debug,
{
    type Err = R::Err;
    type Send = Inspect<R::Send, InspectResponse<R>>;
    type SendRef = Inspect<R::SendRef, InspectResponse<R>>;

    fn send(self) -> Self::Send {
        let inspect = self.trace();
        self.inner.send().inspect(inspect)
    }

    fn send_ref(&self) -> Self::SendRef {
        let inspect = self.trace();
        self.inner.send_ref().inspect(inspect)
    }
}

impl<R> IntoFuture for TraceRequest<R>
where
    Self: Request,
{
    type Output = Result<Output<Self>, <Self as Request>::Err>;
    type IntoFuture = <Self as Request>::Send;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}
