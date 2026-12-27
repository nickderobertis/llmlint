//! `llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]`: see AGENTS.md.

use std::path::Path;
use std::process::ExitCode;

const SEED: u64 = 20_261_226;

/// The lint runs behind 500 suite runs.
const RUNS: usize = 10_000;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (directory, llmlint, generator, runs) = match args.as_slice() {
        ["generate", directory, llmlint, generator] => {
            (*directory, *llmlint, *generator, Some(RUNS))
        }
        ["generate", directory, llmlint, generator, runs] => {
            (*directory, *llmlint, *generator, runs.parse().ok())
        }
        _ => ("", "", "", None),
    };
    let Some(runs) = runs.filter(|runs| *runs > 0) else {
        eprintln!(
            "usage: llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]\n\
             GENERATOR is the built llmlint-history-scale; RUNS is a positive number of lint runs"
        );
        return ExitCode::from(2);
    };
    let [directory, llmlint, generator] = [directory, llmlint, generator].map(Path::new);
    match llmlint_test_history_scale::generate(directory, llmlint, generator, runs, SEED) {
        Ok(suites) => {
            println!("{suites} suite runs over {runs} lint runs");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("llmlint-test-history-scale: {e}");
            ExitCode::FAILURE
        }
    }
}
