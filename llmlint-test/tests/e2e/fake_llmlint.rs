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
//! - `violations-malformed`: the lint report's first rule's `violations` is a
//!   string, not a list.
//! - `lint-exit-3`: `lint` prints its report but exits 3, as a run cut short
//!   after writing it would.
//! - `config-garbage`: `config --sources` prints no JSON and exits 0.
//! - `rules-all`: `rules --all` is an unknown option.
//! - `rules`: `rules` is an unknown command.
//! - `rules-all-malformed`: `rules --all`'s `rules` is a string, not a list.
//! - `rules-all-duplicate`: it gives its first rule twice.
//! - `config-rules-duplicate`: `config --sources` declares its first rule
//!   twice.
//! - `record-lint-args`: nothing is taken away; each `lint --diff` call's
//!   arguments are appended to `LLMLINT_E2E_ARGLOG`, one JSON array a line, so
//!   a journey reads the rule selection llmlint-test passed.
//!
//! An unset or unknown mode is a broken journey: the stand-in exits 99 rather
//! than pass the real llmlint's output through as if it were the broken one.

// llmlint: ignore-file[e2e_not_mocked] this stand-in runs the real built llmlint and only takes away or breaks the one output field a journey names, because no real llmlint lacks a capability llmlint-test reads or prints a malformed report; the journeys in journeys/edges.rs that use it say the same

use std::io::Write;
use std::process::{Command, ExitCode};

use serde_json::Value;

/// Every mode the header lists.
const MODES: &[&str] = &[
    "version-fails",
    "config-fails",
    "local-files",
    "fingerprint-format",
    "oneharness-files",
    "warnings",
    "lint-garbage",
    "fingerprint-fails",
    "config-names",
    "local-files-malformed",
    "warnings-malformed",
    "rules-malformed",
    "local-files-null",
    "rules-duplicate",
    "fingerprint-malformed",
    "fingerprint-relative",
    "local-files-relative",
    "rules-bad-name",
    "lint-exit-3",
    "config-garbage",
    "config-rules-duplicate",
    "record-lint-args",
    "rules",
    "violations-malformed",
    "rules-all",
    "rules-all-malformed",
    "rules-all-duplicate",
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lacks = match std::env::var("LLMLINT_E2E_LACKS") {
        Ok(mode) if MODES.contains(&mode.as_str()) => mode,
        other => {
            eprintln!("fake-llmlint: LLMLINT_E2E_LACKS is {other:?}, not one of {MODES:?}");
            return ExitCode::from(99);
        }
    };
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
        ("rules", "rules") => {
            return fail(2, "error: unrecognized subcommand 'rules'");
        }
        ("rules-all", "rules") => {
            return fail(2, "error: unexpected argument '--all' found");
        }
        ("lint-garbage", "lint") if args.iter().any(|a| a == "--diff") => {
            return fail(2, "llmlint: the judge crashed");
        }
        ("config-garbage", "config") if args.iter().any(|a| a == "--sources") => {
            println!("this is not json");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if lacks == "record-lint-args" && first == "lint" && args.iter().any(|a| a == "--diff") {
        let log = std::env::var("LLMLINT_E2E_ARGLOG").expect("LLMLINT_E2E_ARGLOG names the log");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .expect("open the argument log");
        writeln!(file, "{}", Value::from(args.clone())).expect("append to the argument log");
    }
    let real = std::env::var("LLMLINT_E2E_REAL").expect("LLMLINT_E2E_REAL names the real llmlint");
    let out = Command::new(real)
        .args(&args)
        .output()
        .expect("the real llmlint runs");
    // Only a call that prints the report a journey breaks is edited: a lint
    // run, `config --sources`, `fingerprint --format`, `rules --all`. Others (`lint --help`,
    // say) pass through as the real llmlint printed them.
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let reports = match first {
        "lint" => has("--diff"),
        "config" => has("--sources"),
        "fingerprint" => has("--format"),
        "rules" => has("--all"),
        _ => false,
    };
    let first = if reports { first } else { "" };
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
        ("rules-malformed", "lint") | ("rules-all-malformed", "rules") => {
            Some(("rules", malformed()))
        }
        _ => None,
    };
    // Every edit a journey asks for is made, or the stand-in fails naming
    // why: a report it could not edit passed on as it was would let a journey
    // pass against the real llmlint's output instead.
    let edit = |stdout: &[u8], how: &dyn Fn(&mut serde_json::Map<String, Value>) -> bool| {
        let mut report = match serde_json::from_slice::<Value>(stdout) {
            Ok(Value::Object(report)) => report,
            other => {
                eprintln!("fake-llmlint: {lacks}: the real llmlint's output is not a JSON object: {other:?}");
                std::process::exit(99);
            }
        };
        if !how(&mut report) {
            eprintln!("fake-llmlint: {lacks}: the real llmlint's report has nothing to edit");
            std::process::exit(99);
        }
        serde_json::to_vec(&Value::Object(report)).expect("a JSON object serializes")
    };
    let mut stdout = out.stdout.clone();
    if let Some((key, replacement)) = change {
        stdout = edit(&stdout, &|map| {
            let had = map.remove(key).is_some();
            if let Some(value) = replacement.clone() {
                map.insert(key.to_string(), value);
            }
            had
        });
    }
    let first_of = |map: &mut serde_json::Map<String, Value>, key: &str| -> Option<Value> {
        map.get(key)?.as_array()?.first().cloned()
    };
    if lacks == "local-files-relative" && first == "config" {
        stdout = edit(&stdout, &|map| {
            let Some(Value::Object(mut file)) = first_of(map, "local_files") else {
                return false;
            };
            file.insert("path".into(), Value::String("llmlint.yml".into()));
            map["local_files"][0] = Value::Object(file);
            true
        });
    }
    if lacks == "rules-bad-name" && first == "lint" {
        stdout = edit(&stdout, &|map| {
            let Some(Value::Object(mut rule)) = first_of(map, "rules") else {
                return false;
            };
            rule.insert("name".into(), Value::String("not a rule".into()));
            map["rules"][0] = Value::Object(rule);
            true
        });
    }
    if lacks == "violations-malformed" && first == "lint" {
        stdout = edit(&stdout, &|map| {
            let Some(Value::Object(mut rule)) = first_of(map, "rules") else {
                return false;
            };
            rule.insert("violations".into(), Value::String("not a list".into()));
            map["rules"][0] = Value::Object(rule);
            true
        });
    }
    if lacks == "config-rules-duplicate" && first == "config" {
        stdout = edit(&stdout, &|map| {
            let Some(rules) = map
                .get_mut("config")
                .and_then(|config| config.get_mut("rules"))
                .and_then(Value::as_array_mut)
            else {
                return false;
            };
            let Some(rule) = rules.first().cloned() else {
                return false;
            };
            rules.push(rule);
            true
        });
    }
    if [
        ("rules-duplicate", "lint"),
        ("rules-all-duplicate", "rules"),
    ]
    .contains(&(&*lacks, first))
    {
        stdout = edit(&stdout, &|map| {
            let Some(rule) = first_of(map, "rules") else {
                return false;
            };
            map["rules"]
                .as_array_mut()
                .expect("rules is the list first_of read")
                .push(rule);
            true
        });
    }
    std::io::stdout().write_all(&stdout).expect("write");
    std::io::stderr().write_all(&out.stderr).expect("write");
    if lacks == "lint-exit-3" && first == "lint" {
        return ExitCode::from(3);
    }
    match out.status.code().map(u8::try_from) {
        Some(Ok(code)) => ExitCode::from(code),
        Some(Err(_)) => fail(
            99,
            &format!(
                "fake-llmlint: the real llmlint exited {}, past 255",
                out.status
            ),
        ),
        None => fail(
            99,
            &format!("fake-llmlint: the real llmlint was killed: {}", out.status),
        ),
    }
}
