//! The I/O of [`crate::discovery`]: the programs, and the index of their answers.

pub(crate) mod index;
pub(crate) mod program;
mod tree;

pub(crate) use self::tree::end_with_this_process;
pub use self::tree::{end_running, ProgramTree};
