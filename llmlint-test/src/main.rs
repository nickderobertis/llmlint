//! The `llmlint-test` binary: parse the command line into the SDK's request,
//! run it, print the result. Exit 0 on success, 1 when a case failed, was
//! refused or errored (or a warning is denied, `register` refused the commit, or
//! `examples` left a case out), 2 on a usage, settings or environment error.

use std::collections::BTreeMap;
use std::process::ExitCode;

use clap::Parser;
use llmlint_test::cli::{Cli, Format};
use llmlint_test::{Error, Request, Response};

fn main() -> ExitCode {
    let (request, format) = Cli::parse().request();
    let outcome = request.execute();
    // For a person a conversation is its text, so one that cannot be had fails the
    // command.
    let (outcome, past) = match (outcome, &request, format) {
        (Ok(Response::History(answer)), Request::History(asked), Format::Human) => {
            match asked.text(&answer) {
                Ok(text) => (Ok(Response::History(answer)), text),
                Err(error) => (Err(error), String::new()),
            }
        }
        (outcome, ..) => (outcome, String::new()),
    };
    // What stdout carries: the result, or under JSON a refusal's own record.
    let rendered = match (&outcome, format) {
        (Ok(response), Format::Json) => serde_json::to_string_pretty(response).map(|j| j + "\n"),
        (Ok(response), Format::Human) => human(response, past),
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
        Ok(response) => {
            if let Response::Examples(examples) = &response {
                for case in &examples.left_out {
                    eprintln!("llmlint-test: {case}");
                }
            }
            if let Response::Report(report) = &response {
                for warning in &report.history_warnings {
                    eprintln!("llmlint-test: warning: {warning}");
                }
            }
            ExitCode::from(response.exit_code())
        }
        Err(error) => {
            eprintln!("llmlint-test: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

/// `response` for a terminal, `past` being the text of an answer about past suite runs.
fn human(response: &Response, past: String) -> serde_json::Result<String> {
    Ok(match response {
        Response::History(_) => past,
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
            out.push_str(
                "add its expectations under `expect:`, each a `rule` and one of `result`, \
                 `relevant`, `rationale` and `at`\n",
            );
            out
        }
        Response::Examples(examples) => examples.to_human(),
        Response::Schema(schema) => format!("{}\n", serde_json::to_string_pretty(schema)?),
    })
}
