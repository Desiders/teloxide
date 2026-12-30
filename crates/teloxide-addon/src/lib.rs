//! The teloxide framework with generated Bot API types and requests.
#![forbid(unsafe_code)]
#![cfg_attr(all(docsrs, feature = "nightly"), feature(doc_cfg))]

// The shared framework's own unit tests target the original Bot API.
// This combination is exercised through the public API in tests/.
#[cfg(not(test))]
include!("generated.rs");
