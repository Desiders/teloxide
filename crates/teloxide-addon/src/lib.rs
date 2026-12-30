//! The teloxide framework with generated Bot API types and requests.
#![forbid(unsafe_code)]
#![cfg_attr(all(docsrs, feature = "nightly"), feature(doc_cfg))]
#![cfg(not(test))]

use teloxide_methods::prelude as api_prelude;
#[doc(inline)]
pub use teloxide_methods::*;

mod filter_ext;

#[path = "../../teloxide/src"]
mod framework {
    pub mod backoff;
    pub mod dispatching;
    pub mod error_handlers;
    pub mod prelude;
    #[cfg(feature = "ctrlc_handler")]
    pub mod repls;
    pub mod stop;
    pub mod sugar;
    pub mod update_listeners;
    pub mod utils;
}

pub use dispatching::{filter_command, filter_mention_command};
pub use dptree::{self, case as handler};
#[cfg(feature = "ctrlc_handler")]
pub use framework::repls;
pub use framework::{
    backoff, dispatching, error_handlers, prelude, stop, sugar, update_listeners, utils,
};
#[cfg(feature = "ctrlc_handler")]
pub use repls::{repl, repl_with_listener};
#[cfg(feature = "macros")]
pub use teloxide_macros as macros;

pub fn respond<T>(val: T) -> requests::ResponseResult<T> {
    Ok(val)
}
