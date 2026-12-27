//! `llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]`: see AGENTS.md.

use std::path::Path;
use std::process::ExitCode;

use llmlint_test_history_scale::{generate, Shape};

const SEED: u64 = 20_261_226;

/// The lint runs behind 500 suite runs.
const RUNS: usize = 10_000;

const USAGE: &str = "usage: llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS|one-suite]\n\
                     GENERATOR is the built llmlint-history-scale; RUNS is a positive number of lint runs";

/// The history the last argument asks for.
fn shape(asked: Option<&str>) -> Option<Shape> {
    match asked {
        None => Some(Shape::ManySuites { lint_runs: RUNS }),
        Some("one-suite") => Some(Shape::ONE_SUITE),
        Some(runs) => match runs.parse() {
            Ok(lint_runs) if lint_runs > 0 => Some(Shape::ManySuites { lint_runs }),
            _ => None,
        },
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let asked = match args.as_slice() {
        ["generate", directory, llmlint, generator, last @ ..] if last.len() < 2 => {
            shape(last.first().copied()).map(|shape| (*directory, *llmlint, *generator, shape))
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
