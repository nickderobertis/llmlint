//! The `llmlint-test` binary: parse the command line into the SDK's request,
//! run it, print the result. Exit 0 on success, 1 when a case failed, was
//! refused or errored (or a warning is denied, or `register` refused the
//! commit), 2 on a usage, settings or environment error.

use std::collections::BTreeMap;
use std::process::ExitCode;

use clap::Parser;
use llmlint_test::cli::{Cli, Format};
use llmlint_test::{Error, Response};

fn main() -> ExitCode {
    let (request, format) = Cli::parse().request();
    let outcome = request.execute();
    // What stdout carries: the result, or under JSON a refusal's own record.
    let rendered = match (&outcome, format) {
        (Ok(response), Format::Json) => serde_json::to_string_pretty(response).map(|j| j + "\n"),
        (Ok(response), Format::Human) => human(response),
        (Err(Error::Refused(refusal)), Format::Json) => {
            serde_json::to_string_pretty(&BTreeMap::from([("refusal", refusal)])).map(|j| j + "\n")
        }
        (Err(_), _) => Ok(String::new()),
    };
    let Ok(text) = rendered.inspect_err(|e| eprintln!("llmlint-test: cannot render as JSON: {e}"))
    else {
        return ExitCode::from(2);
    };
    print!("{text}");
    match outcome {
        Ok(response) => ExitCode::from(response.exit_code()),
        Err(error) => {
            eprintln!("llmlint-test: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

fn human(response: &Response) -> serde_json::Result<String> {
    Ok(match response {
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
        Response::Schema(schema) => format!("{}\n", serde_json::to_string_pretty(schema)?),
    })
}
