//! Command dispatch: wire the CLI to domain + io. Each command returns the
//! process exit code (a completed-but-failing lint is `1`, not an error).

pub mod check_ignores;
pub mod config;
pub mod doctor;
pub mod fingerprint;
pub mod history;
mod history_questions;
mod history_text;
pub mod ignores;
pub mod init;
pub mod lint;
pub mod lint_config;
pub mod plugins;
pub mod progress;
pub(crate) mod recording;
pub mod rules;
pub mod schema;
pub mod validate;
pub mod version_bump;
pub mod where_;

use crate::cli::{Cli, Command};
use crate::errors::Result;

pub fn dispatch(cli: Cli) -> Result<i32> {
    match cli.command {
        Some(Command::Lint(args)) => lint::run(args),
        Some(Command::LintConfig(args)) => lint_config::run(args),
        Some(Command::CheckIgnores(args)) => check_ignores::run(args),
        Some(Command::CheckVersionBump(args)) => version_bump::run(args),
        Some(Command::Validate(args)) => validate::run(args),
        Some(Command::Init(args)) => init::run(args),
        Some(Command::Config(args)) => config::run(args),
        Some(Command::Where(args)) => where_::run(args),
        Some(Command::Rules(args)) => rules::run(args),
        Some(Command::Doctor(args)) => doctor::run(args),
        Some(Command::History(args)) => history::run(args),
        Some(Command::Plugins(args)) => plugins::run(args),
        Some(Command::Schema(args)) => schema::run(args),
        Some(Command::Fingerprint(args)) => fingerprint::run(args),
        None => lint::run(cli.lint),
    }
}
