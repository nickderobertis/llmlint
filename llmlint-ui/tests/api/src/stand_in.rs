//! A program that is what the JSON beside it (its own path, `.json` after it) says. It
//! notes each start as a line of the file with `.log` after its path.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::thread;
use std::time::Duration;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Being {
    /// What `--version` prints.
    #[serde(default)]
    version: Option<String>,
    /// What `--version` exits with.
    #[serde(default)]
    version_code: u8,
    /// How long anything else takes before it answers.
    #[serde(default)]
    delay_ms: u64,
    #[serde(default)]
    stdout: String,
    #[serde(default)]
    stderr: String,
    #[serde(default)]
    code: u8,
    /// The program that answers in its place.
    #[serde(default)]
    real: Option<PathBuf>,
}

fn main() -> ExitCode {
    let own = std::env::current_exe().expect("a program knows its path");
    let beside = |end: &str| PathBuf::from(format!("{}.{end}", own.display()));
    let being = std::fs::read(beside("json")).expect("what to be is beside the program");
    let being: Being = serde_json::from_slice(&being).expect("it is a Being");
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside("log"))
        .expect("the log is beside the program");
    let line = serde_json::json!({"pid": std::process::id(), "arguments": arguments});
    log.write_all(format!("{line}\n").as_bytes())
        .expect("the log takes a line");
    if arguments == ["--version"] {
        if let Some(version) = being.version {
            println!("{version}");
            return ExitCode::from(being.version_code);
        }
    }
    thread::sleep(Duration::from_millis(being.delay_ms));
    if let Some(real) = being.real {
        let ended = Command::new(real)
            .args(arguments)
            .status()
            .expect("the real program starts");
        return ExitCode::from(ended.code().unwrap_or(1) as u8);
    }
    // Whoever writes to it is not cut off.
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    print!("{}", being.stdout);
    eprint!("{}", being.stderr);
    ExitCode::from(being.code)
}
