use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    match llmlint_ui::cli::Cli::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("llmlint-ui: {error}");
            ExitCode::from(2)
        }
    }
}
