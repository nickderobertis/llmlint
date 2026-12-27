//! All I/O lives here: embedded assets, config discovery + merge + include
//! resolution, target-file globbing, and the `oneharness` subprocess client.
//! The domain layer ([`crate::domain`]) stays pure.

pub mod assets;
pub mod configfs;
pub mod diff;
pub(crate) mod discovery;
pub mod env;
pub mod files;
pub mod history;
pub mod oneharness;
pub mod onevcs;
pub mod plugins;
pub(crate) mod private_files;
pub mod repository;
pub mod rule_set;
pub mod terminal;
pub mod transcripts;
