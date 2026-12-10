//! The `llmlint-test` binary. A placeholder: `--version` prints its name and
//! version; anything else is a usage error.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--version" || flag == "-V" => {
            println!("{}", llmlint_test::version_line());
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "llmlint-test: not implemented yet; only `llmlint-test --version` is available"
            );
            ExitCode::from(2)
        }
    }
}
