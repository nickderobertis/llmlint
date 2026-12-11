//! The `llmlint-test` binary: parse the command line into the SDK's request,
//! run it, print the result. Exit 0 on success, 1 when a case failed, was
//! refused or errored (or a warning is denied, or `register` refused the
//! commit), 2 on a usage, settings or environment error.

use std::process::ExitCode;

use clap::Parser;
use llmlint_test::cli::{Cli, Format};
use llmlint_test::Response;

fn main() -> ExitCode {
    let (request, format) = Cli::parse().request();
    match request.execute() {
        Ok(response) => {
            match format {
                Format::Json => println!(
                    "{}",
                    serde_json::to_string_pretty(&response).expect("a response is JSON")
                ),
                Format::Human => print!("{}", human(&response)),
            }
            ExitCode::from(response.exit_code())
        }
        Err(error) => {
            if format == Format::Json {
                if let llmlint_test::Error::Refused(refusal) = &error {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({ "refusal": refusal }))
                            .expect("JSON")
                    );
                }
            }
            eprintln!("llmlint-test: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

fn human(response: &Response) -> String {
    match response {
        Response::Report(report) => report.to_human(),
        Response::Registered(registered) => {
            let mut out = format!(
                "registered case {:?} for commit {} in {}\n",
                &*registered.case.name, registered.case.commit, registered.file
            );
            if !registered.selected {
                out.push_str(
                    "warning: the settings' `cases` globs do not select that file; add it to \
                     `cases` so check and run find the case\n",
                );
            }
            out.push_str("add its expectations under `expect:`\n");
            out
        }
        Response::Schema(schema) => format!(
            "{}\n",
            serde_json::to_string_pretty(schema).expect("a schema is JSON")
        ),
    }
}
