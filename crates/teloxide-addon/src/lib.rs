//! The teloxide framework with generated Bot API types and requests.
//!
//! Use `teloxide` as the dependency name for compatibility with BotCommands.
//! The dispatcher, filters, REPL and dialogue storage all share the generated
//! [`types::Update`] and [`requests::Requester`].
#![forbid(unsafe_code)]
#![cfg_attr(all(docsrs, feature = "nightly"), feature(doc_cfg))]

// The shared framework's own unit tests target the original Bot API.
// This combination is exercised through the public API in tests/.
#[cfg(not(test))]
include!("generated.rs");
