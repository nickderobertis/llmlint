//! What goes wrong, said plainly: an llmlint lacking a capability or failing
//! a command, bad settings and case files, a working directory outside any
//! repository, registering into an existing file, the judge failing, and
//! expectations with nothing to judge.

use std::process::Output;

use super::basics::two_commits;
use crate::support::*;

/// `llmlint-test args` against an llmlint lacking `lacks`.
fn with_fake(s: &Sandbox, lacks: &str, args: &[&str]) -> Output {
    s.cmd(args)
        .env(
            "LLMLINT_TEST_LLMLINT__BIN",
            env!("CARGO_BIN_EXE_fake-llmlint"),
        )
        .env("LLMLINT_E2E_REAL", built("llmlint"))
        .env("LLMLINT_E2E_LACKS", lacks)
        .output()
        .unwrap()
}

#[test]
fn an_llmlint_lacking_what_llmlint_test_reads_is_refused_naming_it() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    for (lacks, says) in [
        ("local-files", "it lacks `config --sources`'s `local_files`"),
        ("fingerprint-format", "it lacks `fingerprint --format json`"),
        (
            "oneharness-files",
            "it lacks `fingerprint --format json`'s `oneharness_config_files`",
        ),
        (
            "warnings",
            "it lacks the `lint --format json` report's top-level `warnings` array",
        ),
        ("version-fails", "llmlint --version failed"),
        ("config-fails", "llmlint config --sources failed"),
        ("fingerprint-fails", "llmlint: unreadable harness config"),
        ("local-files-malformed", "its `local_files` are malformed"),
    ] {
        let out = with_fake(&s, lacks, &["run"]);
        assert_eq!(code(&out), 2, "{lacks}: {out:?}");
        assert!(stderr(&out).contains(says), "{lacks}: {}", stderr(&out));
    }
    // llmlint failing one case's lint errors that case alone.
    let out = with_fake(&s, "lint-garbage", &["run", "--format", "json"]);
    assert_eq!(code(&out), 1, "{out:?}");
    let report = parse(&out);
    let errored = case(&report, "add-b");
    assert_eq!(errored["status"], "errored");
    assert_eq!(
        errored["error"],
        "llmlint lint exited 2 with no JSON report: llmlint: the judge crashed"
    );
    for (lacks, field) in [
        ("warnings-malformed", "warnings"),
        ("rules-malformed", "rules"),
    ] {
        let out = with_fake(&s, lacks, &["run", "--format", "json"]);
        assert_eq!(code(&out), 1, "{lacks}: {out:?}");
        let error = case(&parse(&out), "add-b")["error"].clone();
        assert!(
            error
                .as_str()
                .unwrap()
                .contains(&format!("llmlint's report has malformed `{field}`")),
            "{lacks}: {error}"
        );
    }
    let out = with_fake(&s, "lint-garbage", &["run"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("ERROR add-b"),
        "{out:?}"
    );
}

#[test]
fn bad_settings_from_any_layer_are_named() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    for (file, says) in [
        ("max_parallel: [\n", "llmlint-test.yaml"),
        ("- a list\n", "a settings file is a mapping of settings"),
        ("schema_version: 2\n", "schema_version is 2; only 1 exists"),
        ("nope: 1\n", "unknown field `nope`"),
        (
            "judge:\n  timeout_secs: 0\n",
            "judge.timeout_secs: must be at least 1",
        ),
        ("instructions:\n  ignore: [\"a[\"]\n", "\"a[\""),
    ] {
        s.write("llmlint-test.yaml", file);
        let out = s.cmd(&["check"]).output().unwrap();
        assert_eq!(code(&out), 2, "{file}: {out:?}");
        assert!(stderr(&out).contains(says), "{file}: {}", stderr(&out));
    }
    // An empty or null file is no settings at all.
    for file in ["", "~\n"] {
        s.write("llmlint-test.yaml", file);
        assert_eq!(code(&s.cmd(&["check"]).output().unwrap()), 0, "{file:?}");
    }
    let out = s
        .cmd(&["check"])
        .env("LLMLINT_TEST_MAX_PARALLEL", "many")
        .output()
        .unwrap();
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("LLMLINT_TEST_MAX_PARALLEL (max_parallel)"),
        "{out:?}"
    );
    let out = s
        .cmd(&["check"])
        .env("LLMLINT_TEST_MAX_PARALLEL", "-1")
        .output()
        .unwrap();
    assert!(
        stderr(&out).contains("LLMLINT_TEST_MAX_PARALLEL"),
        "{out:?}"
    );
    for set in ["max_parallel", "max_parallel=many", "max_parallel=-1"] {
        let out = s.cmd(&["check", "--set", set]).output().unwrap();
        assert_eq!(code(&out), 2, "{set}: {out:?}");
        assert!(
            stderr(&out).contains("max_parallel"),
            "{set}: {}",
            stderr(&out)
        );
    }
}

#[test]
fn bad_case_files_and_places_are_named() {
    let (s, _, second) = two_commits();
    for (file, says) in [
        ("cases: [\n", "cases.yaml"),
        (
            "schema_version: 1\ncases:\n  - { name: \" \", commit: x, base: null }\n",
            "a case needs a name",
        ),
        (
            &format!("schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: abc }}\n"),
            "base \"abc\" is not a full commit id",
        ),
        (
            &format!(
                "schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: null, \
                 instructions: {{ ignore: [\"a[\"] }} }}\n"
            ),
            "\"a[\"",
        ),
        (
            &format!(
                "schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: null, \
                 expect: [{{ rule: r }}] }}\n"
            ),
            "gives exactly one of `result`, `relevant` and `rationale`",
        ),
        (
            &format!(
                "schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: null, \
                 expect: [{{ rule: r, rationale: \" \" }}] }}\n"
            ),
            "its `rationale` is empty",
        ),
    ] {
        s.write("llmlint-tests/cases.yaml", file);
        let out = s.cmd(&["check"]).output().unwrap();
        assert_eq!(code(&out), 2, "{file}: {out:?}");
        assert!(stderr(&out).contains(says), "{file}: {}", stderr(&out));
    }
    // A name two files share.
    s.cases(&case_yaml(&s, "twice", &second, ""));
    s.write(
        "llmlint-tests/more.yaml",
        &format!(
            "schema_version: 1\ncases:\n{}",
            case_yaml(&s, "twice", &second, "")
        ),
    );
    let out = s.cmd(&["check"]).output().unwrap();
    assert!(
        stderr(&out).contains("the name is already used in"),
        "{out:?}"
    );
    s.remove("llmlint-tests/more.yaml");

    // No repository, no directory, no commit.
    let elsewhere = s.base().join("home");
    let out = s.cmd_in(&elsewhere, &["check"]).output().unwrap();
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("is not inside a git repository"),
        "{out:?}"
    );
    let out = s.cmd(&["check", "--cwd", "no/such/dir"]).output().unwrap();
    assert!(stderr(&out).contains("is not a directory"), "{out:?}");
    let empty = s.base().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    git_in(&empty, &["init", "-q"]);
    let out = s.cmd_in(&empty, &["check"]).output().unwrap();
    assert!(stderr(&out).contains("has no commit at HEAD"), "{out:?}");
    // A filter over a suite with no case.
    std::fs::remove_dir_all(s.root().join("llmlint-tests")).unwrap();
    let out = s.cmd(&["check", "x"]).output().unwrap();
    assert!(
        stderr(&out).contains("the suite's cases are: none"),
        "{out:?}"
    );
}

#[test]
fn register_appends_to_an_existing_file_and_says_when_no_glob_selects_it() {
    let (s, root, _) = two_commits();
    // A file whose `cases` is not its last key is rewritten whole.
    s.write("llmlint-tests/cases.yaml", "cases: []\nschema_version: 1\n");
    let out = s
        .cmd(&["register", "HEAD", "--name", "first"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("registered case \"first\""), "{text}");
    assert!(
        text.contains("add its expectations under `expect:`"),
        "{text}"
    );
    // Appended under a trailing `cases:` list, comments kept.
    let path = s.root().join("llmlint-tests/cases.yaml");
    let mut kept = std::fs::read_to_string(&path).unwrap();
    kept.insert_str(0, "# the suite\n");
    std::fs::write(&path, &kept).unwrap();
    let out = s
        .cmd(&["register", "HEAD~1", "--name", "second"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# the suite\n"), "{text}");
    assert!(text.contains(&format!("commit: {root}")), "{text}");
    // A name in use is refused.
    let out = s
        .cmd(&["register", "HEAD", "--name", "first"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("a case named \"first\" already exists"),
        "{out:?}"
    );
    let out = s
        .cmd(&[
            "register",
            "HEAD",
            "--name",
            "first",
            "--file",
            "elsewhere/x.yaml",
        ])
        .output()
        .unwrap();
    assert!(stderr(&out).contains("already exists"), "{out:?}");
    // A file the `cases` globs do not select.
    let out = s
        .cmd(&[
            "register",
            "HEAD",
            "--name",
            "third",
            "--file",
            "elsewhere/x.yaml",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("the settings' `cases` globs do not select"),
        "{out:?}"
    );
    // The same name inside that one file.
    let out = s
        .cmd(&[
            "register",
            "HEAD~1",
            "--name",
            "third",
            "--file",
            "elsewhere/x.yaml",
        ])
        .output()
        .unwrap();
    assert!(
        stderr(&out).contains("already used in this file"),
        "{out:?}"
    );
}

#[test]
fn rationale_expectations_with_nothing_to_judge_or_a_failing_judge() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: scoped, rationale: \"mentions docs\" }\n      \
         - { rule: r, rationale: \"says b is small\" }\n      \
         - { rule: r, relevant: false }\n",
    ));
    // `scoped` was not relevant; `r` was judged without a rationale.
    s.verdicts(r#"{"r": {"holds": true}, "scoped": {"relevant": false, "holds": true}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(
        e[0]["reason"],
        "rule \"scoped\" was not relevant to the commit's change (llmlint: not_relevant), so it \
         has no rationale"
    );
    assert_eq!(e[1]["reason"], "llmlint gave no rationale for rule \"r\"");
    assert_eq!(
        e[2]["reason"],
        "expected rule \"r\" not to be relevant to the commit's change, but llmlint judged it \
         (pass)"
    );
    assert_eq!(s.rationale_judge_calls(), 0);

    // The judge answering without `met` errors the case, naming it.
    s.verdicts(r#"{"r": {"holds": true, "rationale": "b is small"}, "e2": {"holds": true}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1);
    let case = case(&report, "add-b");
    assert_eq!(case["status"], "errored", "{case:#}");
    assert!(
        case["error"]
            .as_str()
            .unwrap()
            .contains("no `met` and `reason` for e2"),
        "{case:#}"
    );
}
