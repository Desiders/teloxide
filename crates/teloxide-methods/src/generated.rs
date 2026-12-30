mod addon;
pub(crate) mod attachments;
mod bot;
#[cfg(feature = "cache_me")]
pub mod cache_me;
mod default_parse_mode;
mod default_parse_modes;
#[cfg(feature = "erased")]
pub(crate) mod erased;
pub mod payloads;
mod requester;
mod requester_arc;
mod requester_box;
mod requester_mut;
mod requester_rc;
mod requester_ref;
#[cfg(feature = "throttle")]
pub mod throttle;
#[cfg(feature = "trace_adaptor")]
mod trace;

pub use requester::Requester;
