//! A stand-in for an llmlint that lacks one capability llmlint-test reads, or
//! fails one command: it runs the real llmlint (`LLMLINT_E2E_REAL`) and takes
//! away what `LLMLINT_E2E_LACKS` names.
//!
//! - `version-fails`: `--version` exits 1.
//! - `config-fails`: `config` exits 2.
//! - `local-files`: `config --sources` without `local_files`.
//! - `fingerprint-format`: `fingerprint --format` is an unknown option.
//! - `oneharness-files`: `fingerprint --format json` without `oneharness_config_files`.
//! - `warnings`: `lint --format json` without `warnings`.
//! - `lint-garbage`: `lint` prints no report and exits 2.
//! - `fingerprint-fails`: `fingerprint` exits 2 for a reason other than `--format`.
//! - `config-names`: `config --sources` without `config_names`.
//! - `local-files-malformed`, `warnings-malformed`, `rules-malformed`: that
//!   field of `config --sources` or the lint report is a string, not a list.
//! - `local-files-null`: `config --sources`'s `local_files` is `null`.
//! - `rules-duplicate`: the lint report gives its first rule twice.
//! - `fingerprint-malformed`: `oneharness_config_files` is a string.
//! - `fingerprint-relative`: it names a oneharness config file by a relative
//!   path.
//! - `local-files-relative`: `config --sources` names its first local file by
//!   a relative path.
//! - `rules-bad-name`: the lint report's first rule has a name no llmlint
//!   config could declare.
//! - `lint-exit-3`: `lint` prints its report but exits 3, as a run cut short
//!   after writing it would.

// llmlint: ignore-file[e2e_not_mocked] this stand-in runs the real built llmlint and only takes away or breaks the one output field a journey names, because no real llmlint lacks a capability llmlint-test reads or prints a malformed report; the journeys in journeys/edges.rs that use it say the same

use std::io::Write;
use std::process::{Command, ExitCode};

use serde_json::Value;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lacks = std::env::var("LLMLINT_E2E_LACKS").unwrap_or_default();
    let first = args.first().map(String::as_str).unwrap_or("");
    let fail = |code: u8, message: &str| {
        eprintln!("{message}");
        ExitCode::from(code)
    };
    match (lacks.as_str(), first) {
        ("version-fails", "--version") => return fail(1, "llmlint: broken install"),
        ("config-fails", "config") => return fail(2, "llmlint: bad config"),
        ("fingerprint-format", "fingerprint") if args.iter().any(|a| a == "--format") => {
            return fail(2, "error: unexpected argument '--format' found");
        }
        ("fingerprint-fails", "fingerprint") => {
            return fail(2, "llmlint: unreadable harness config")
        }
        ("lint-garbage", "lint") if args.iter().any(|a| a == "--diff") => {
            return fail(2, "llmlint: the judge crashed");
        }
        _ => {}
    }
    let real = std::env::var("LLMLINT_E2E_REAL").expect("LLMLINT_E2E_REAL names the real llmlint");
    let out = Command::new(real)
        .args(&args)
        .output()
        .expect("the real llmlint runs");
    // The field to take away, and what (if anything) stands in its place.
    let malformed = || Some(Value::String("not a list".to_string()));
    let change = match (lacks.as_str(), first) {
        ("local-files", "config") => Some(("local_files", None)),
        ("config-names", "config") => Some(("config_names", None)),
        ("local-files-malformed", "config") => Some(("local_files", malformed())),
        ("local-files-null", "config") => Some(("local_files", Some(Value::Null))),
        ("oneharness-files", "fingerprint") => Some(("oneharness_config_files", None)),
        ("fingerprint-malformed", "fingerprint") => Some(("oneharness_config_files", malformed())),
        ("fingerprint-relative", "fingerprint") => Some((
            "oneharness_config_files",
            Some(Value::Array(vec![Value::String("oneharness.toml".into())])),
        )),
        ("warnings", "lint") => Some(("warnings", None)),
        ("warnings-malformed", "lint") => Some(("warnings", malformed())),
        ("rules-malformed", "lint") => Some(("rules", malformed())),
        _ => None,
    };
    let mut stdout = out.stdout.clone();
    if let Some((key, replacement)) = change {
        if let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&out.stdout) {
            map.remove(key);
            if let Some(value) = replacement {
                map.insert(key.to_string(), value);
            }
            stdout = serde_json::to_vec(&Value::Object(map)).expect("JSON");
        }
    }
    if lacks == "local-files-relative" && first == "config" {
        if let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&stdout) {
            if let Some(Value::Array(files)) = map.get_mut("local_files") {
                if let Some(Value::Object(file)) = files.first_mut() {
                    file.insert("path".into(), Value::String("llmlint.yml".into()));
                }
            }
            stdout = serde_json::to_vec(&Value::Object(map)).expect("JSON");
        }
    }
    if lacks == "rules-bad-name" && first == "lint" {
        if let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&stdout) {
            if let Some(Value::Array(rules)) = map.get_mut("rules") {
                if let Some(Value::Object(rule)) = rules.first_mut() {
                    rule.insert("name".into(), Value::String("not a rule".into()));
                }
            }
            stdout = serde_json::to_vec(&Value::Object(map)).expect("JSON");
        }
    }
    if lacks == "rules-duplicate" && first == "lint" {
        if let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&stdout) {
            if let Some(Value::Array(rules)) = map.get_mut("rules") {
                if let Some(rule) = rules.first().cloned() {
                    rules.push(rule);
                }
            }
            stdout = serde_json::to_vec(&Value::Object(map)).expect("JSON");
        }
    }
    std::io::stdout().write_all(&stdout).expect("write");
    std::io::stderr().write_all(&out.stderr).expect("write");
    if lacks == "lint-exit-3" && first == "lint" {
        return ExitCode::from(3);
    }
    ExitCode::from(out.status.code().unwrap_or(1) as u8)
}
