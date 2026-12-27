//! llmlint — an LLM-as-judge linter for code-quality checks that deterministic
//! linters can't express.
//!
//! Architecture (see `AGENTS.md`): [`domain`] is pure logic (config model +
//! validation, template rendering, schema generation, judge planning, vote
//! aggregation, reporting); [`io`] owns all I/O (config discovery + includes,
//! file globbing, the `oneharness` subprocess); [`history`] declares the documents
//! rules, runs and rule history are written in; [`discovery`] asks registered
//! programs for documents; [`commands`] wires them to the
//! [`cli`].

pub mod cli;
pub mod commands;
pub mod discovery;
pub mod domain;
pub mod errors;
pub mod history;
pub mod io;
