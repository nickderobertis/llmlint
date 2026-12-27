//! `llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]`: see AGENTS.md.

use std::path::Path;
use std::process::ExitCode;

use llmlint_test_history_scale::{generate, OneSuite, Shape};

const SEED: u64 = 20_261_226;

/// The lint runs behind 500 suite runs.
const RUNS: usize = 10_000;

const USAGE: &str = "usage: llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]\n       \
                     llmlint-test-history-scale generate DIR LLMLINT GENERATOR one-suite SUITE_RUNS CASES CASE_RUNS\n\
                     GENERATOR is the built llmlint-history-scale; each number is a positive one\n\
                     CASE_RUNS: one suite run has every case, each other one the first and any others once";

/// The history the arguments after GENERATOR ask for.
fn shape(asked: &[&str]) -> Option<Shape> {
    let number = |text: &str| text.parse::<usize>().ok().filter(|number| *number > 0);
    match asked {
        [] => Some(Shape::ManySuites { lint_runs: RUNS }),
        [runs] => Some(Shape::ManySuites {
            lint_runs: number(runs)?,
        }),
        ["one-suite", suite_runs, cases, case_runs] => {
            OneSuite::new(number(suite_runs)?, number(cases)?, number(case_runs)?)
                .map(Shape::OneSuite)
        }
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let asked = match args.as_slice() {
        ["generate", directory, llmlint, generator, asked @ ..] => {
            shape(asked).map(|shape| (*directory, *llmlint, *generator, shape))
        }
        _ => None,
    };
    let Some((directory, llmlint, generator, shape)) = asked else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let [directory, llmlint, generator] = [directory, llmlint, generator].map(Path::new);
    match generate(directory, llmlint, generator, shape, SEED) {
        Ok(suites) => {
            println!("{suites} suite runs over {} lint runs", shape.lint_runs());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("llmlint-test-history-scale: {e}");
            ExitCode::FAILURE
        }
    }
}
