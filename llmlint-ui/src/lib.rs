//! What llmlint and llmlint-test keep of their runs, as an API another server can mount:
//!
//! ```no_run
//! use llmlint_ui::LlmlintApi;
//!
//! # fn mount() -> Result<axum::Router, llmlint_ui::ApiError> {
//! let api = LlmlintApi::builder().build()?;
//! let app = axum::Router::new().nest("/llmlint/api", api.router());
//! # Ok(app)
//! # }
//! ```
//!
//! Every answer is the document of the command of that name, and `@llmlint/ui` draws
//! them. It links neither onevcs nor llmlint-test: links and suite runs come from those
//! programs, where they are installed, and nothing of llmlint's waits for them.

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod api;
pub mod cli;
mod conversations;
mod error;
mod links;
mod page;
mod process;
mod query;
mod refresh;
mod routes;
mod serve;
mod suites;

pub use self::api::{LlmlintApi, LlmlintApiBuilder, SessionRun};
pub use self::error::{ApiError, ErrorCode};
pub use self::links::{LinkState, Links, Versions};
pub use self::process::end_programs;
pub use self::query::{OfRepository, Removal, Removed};
pub use self::suites::{
    TestAvailability, TestDocument, TestProgram, TestQuery, TestRunRef, MIN_LLMLINT_TEST,
};
