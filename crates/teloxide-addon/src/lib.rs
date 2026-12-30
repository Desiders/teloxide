//! The teloxide framework with generated Bot API types and requests.
//!
//! Use `teloxide` as the dependency name for compatibility with BotCommands.
//! The dispatcher, filters, REPL and dialogue storage all share the generated
//! [`types::Update`] and [`requests::Requester`].
#![forbid(unsafe_code)]
#![cfg_attr(all(docsrs, feature = "nightly"), feature(doc_cfg))]

// The framework's unit tests construct exhaustive literals for the original
// Bot API and run in teloxide. Test this combination from tests/ instead,
// including when Cargo forces a second test harness with --all-targets.
#[cfg(not(test))]
// The shared root also sets a crate-only rustdoc logo and favicon.
#[allow(invalid_doc_attributes)]
#[path = "../../teloxide/src/lib.rs"]
mod framework;

#[cfg(not(test))]
pub use framework::*;
