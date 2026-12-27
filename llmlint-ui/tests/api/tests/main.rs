//! llmlint-ui's API as its callers meet it: the built program and the router mounted in
//! another server, beside the built llmlint and llmlint-test asked the same questions.

// llmlint: ignore-file[e2e_not_mocked] the runs behind this suite were judged by the repository's oneharness fixture, its one external boundary (AGENTS.md); each stand-in is an install a person can have and no release can be made to be (too old, slow, failing, of a later document version), and what is under test is the real server, llmlint, llmlint-test, onevcs and oneharness

mod journeys;
mod support;
