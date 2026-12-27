//! Links in answers, where nothing can give them: the answer is whole and says why
//! once. What the released onevcs gives is `llmlint-e2e-released`'s to prove. The
//! broken installs are shell scripts, so these journeys are Unix's.
#![cfg(unix)]

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); the scripts here are the broken onevcs installs a person can have, which no released one can be made to be

use std::time::{Duration, Instant};

use llmlint::history::MIN_ONEVCS;
use serde_json::json;

use super::discovery_plugins::{leaving, runs, signal, wait_until};
use super::history_support::*;
use super::*;

/// A `PATH` with git on it and no onevcs, beside `onevcs` when a script is given.
fn path_with(machine: &Machine, name: &str, onevcs: Option<&str>) -> PathBuf {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let bin = machine.p.path().join(name);
    fs::create_dir_all(&bin).unwrap();
    for tool in ["git", "sh", "sleep", "cat", "mv"] {
        let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join(tool))
            .find(|path| path.is_file());
        symlink(found.unwrap(), bin.join(tool)).unwrap();
    }
    if let Some(script) = onevcs {
        fs::write(bin.join("onevcs"), format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(bin.join("onevcs"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

/// Set every address in `value` to null.
fn without_urls(value: &mut Value) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                if name == "url" || name.ends_with("_url") {
                    *member = Value::Null;
                } else {
                    without_urls(member);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(without_urls),
        _ => {}
    }
}

#[test]
fn an_answer_without_links_is_whole_and_says_why_once() {
    let machine = Machine::new();
    let shop = machine.repository(
        "shop",
        "https://bot:s3cret-t0ken@github.com/acme/shop.git",
        &[
            (
                "llmlint.yml",
                &format!(
                    "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
                     - {{ name: errors_say, description: \"{RULE}\" }}\n"
                ),
            ),
            ("src/a.rs", "fn a() {}\n"),
        ],
    );
    let pushed = git_out(&shop.path, &["rev-parse", "HEAD"]);
    shop.write("src/a.rs", "fn b() {}\n");
    let own = shop.commit();
    let run = shop.lint(
        &["--diff", "--diff-base", "HEAD~1"],
        json!({"errors_say": true}),
    );

    let questions = [
        vec!["history", "run", &run],
        vec!["history", "runs"],
        vec!["history", "diff", &run],
        vec!["history", "rules"],
        vec!["history", "rule", "errors_say", "--since", "2000-01-01"],
    ];
    let broken = [
        ("absent", None, "not on PATH"),
        (
            "older",
            Some("echo \"error: unrecognized subcommand '$1'\" >&2; exit 2"),
            "could not answer",
        ),
        ("failing", Some("exit 1"), "could not answer"),
        ("confused", Some("echo hello"), "something else"),
        (
            "short",
            Some("echo '{\"schema_version\":1,\"answers\":[]}'"),
            "something else",
        ),
        // Listing the one run asks for three addresses.
        (
            "newer",
            Some("echo '{\"schema_version\":2,\"answers\":[{\"url\":null},{\"url\":null},{\"url\":null}]}'"),
            "something else",
        ),
        // It ends at once, and what it left holding its output open ends with it.
        ("lingering", Some("sleep 60 &"), "something else"),
        (
            "silent",
            Some("sleep 60"),
            "did not answer within 5 seconds",
        ),
    ];
    let whole: Vec<Value> = questions
        .iter()
        .map(|question| {
            let mut answer = machine.ask(question);
            without_urls(&mut answer);
            answer
        })
        .collect();
    thread::scope(|s| {
        for (name, script, why) in broken {
            let (machine, questions, whole) = (&machine, &questions, &whole);
            let path = path_with(machine, name, script);
            s.spawn(move || {
                let ask = |question: &[&str], format: &str| {
                    let mut command = machine.llmlint(machine.p.path());
                    command.env("PATH", &path).args(question);
                    let out = command.args(["--format", format]).output().unwrap();
                    assert!(out.status.success(), "{name} {question:?}: {out:?}");
                    String::from_utf8(out.stdout).unwrap()
                };
                // The text alone is enough of the one that is waited out.
                let asked = if name == "silent" { 0 } else { questions.len() };
                for (question, expected) in questions.iter().zip(whole).take(asked) {
                    let answer: Value = serde_json::from_str(&ask(question, "json")).unwrap();
                    assert_eq!(&answer, expected, "{name} {question:?}");
                }
                let text = ask(&questions[0], "human");
                assert_eq!(text.matches("No links: ").count(), 1, "{name}: {text}");
                assert!(text.contains(why), "{name}: {text}");
                assert!(
                    text.contains(&format!("onevcs {MIN_ONEVCS} or later")),
                    "{text}"
                );
            });
        }
    });

    // A file link would name the commit origin holds, never the one it does not.
    let document = machine.ask(&["history", "run", &run]);
    assert_eq!(document["rule_set"]["sources"][0]["ref"], pushed.as_str());
    assert_eq!(document["diff"]["head"], own.as_str());

    // The credential in the origin's address is in no answer and no file.
    for question in &questions {
        assert!(!machine.text(question).contains("s3cret"), "{question:?}");
        assert!(
            !machine.ask(question).to_string().contains("s3cret"),
            "{question:?}"
        );
    }
    for (path, _) in tree(&machine.history()) {
        let bytes = fs::read(&path).unwrap();
        let mut plain = Vec::new();
        let opened = flate2::read::GzDecoder::new(bytes.as_slice()).read_to_end(&mut plain);
        let held = if opened.is_ok() { plain } else { bytes };
        assert!(
            !String::from_utf8_lossy(&held).contains("s3cret"),
            "{}",
            path.display()
        );
    }
}

/// A person who stops waiting leaves no onevcs running, whichever command asked it.
#[test]
fn an_interrupted_command_ends_the_onevcs_it_waits_for() {
    let machine = Machine::new();
    let shop = machine.repository(
        "shop",
        "https://github.com/acme/shop.git",
        &[
            (
                "llmlint.yml",
                &format!(
                    "version: 1\nrules:\n  - {{ name: errors_say, description: \"{RULE}\" }}\n"
                ),
            ),
            ("src/a.rs", "fn a() {}\n"),
        ],
    );
    shop.write("src/a.rs", "fn b() {}\n");
    shop.commit();
    shop.lint(
        &["--diff", "--diff-base", "HEAD~1"],
        json!({"errors_say": true}),
    );
    // Named once it is whole.
    let script = "echo $$ > \"$0.new\"; mv \"$0.new\" \"$0.pid\"; exec sleep 600";
    let path = path_with(&machine, "waiting", Some(script));
    let noted = path.join("onevcs.pid");
    let cwd = shop.path.to_str().unwrap();
    for question in [
        &["history", "runs", "--cwd", cwd][..],
        &["rules", "--all", "--cwd", cwd],
    ] {
        let mut asking = leaving(&machine, question)
            .env("PATH", &path)
            .spawn()
            .unwrap();
        wait_until("onevcs is asked", || noted.exists());
        let onevcs = fs::read_to_string(&noted).unwrap();
        let onevcs = onevcs.trim().parse().unwrap();
        let signalled = Instant::now();
        signal(&asking, "-INT");
        assert!(asking.wait().unwrap().code().is_none(), "{question:?}");
        wait_until("its end", || !runs(onevcs));
        // Its own limit would have ended it later.
        assert!(signalled.elapsed() < Duration::from_secs(4), "{question:?}");
        fs::remove_file(&noted).unwrap();
    }
}
