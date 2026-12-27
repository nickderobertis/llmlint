//! What goes wrong, said plainly: an llmlint lacking a capability or failing
//! a command, bad settings and case files, a working directory outside any
//! repository, registering into an existing file, the judge failing, and
//! expectations with nothing to judge.

// llmlint: ignore-file[e2e_not_mocked] fake-llmlint runs the real built llmlint and only takes away or breaks the one output field a journey names, because no real llmlint lacks a capability llmlint-test reads or prints a malformed report; everything else is the built binaries over real repositories, with only the oneharness model boundary stood in by the repository's fixture

use std::process::Output;

use super::basics::two_commits;
use crate::support::*;

/// `llmlint-test args` against an llmlint lacking `lacks`.
pub fn with_fake(s: &Sandbox, lacks: &str, args: &[&str]) -> Output {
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
        (
            "local-files-malformed",
            "its output is malformed: invalid type: string",
        ),
        (
            "config-names",
            "it lacks `config --sources`'s `config_names`",
        ),
        (
            "local-files-null",
            "its output is malformed: invalid type: null",
        ),
        (
            "fingerprint-malformed",
            "its output is malformed: invalid type: string",
        ),
        (
            "fingerprint-relative",
            "it names oneharness.toml by a relative path; llmlint reports its files absolute",
        ),
        (
            "local-files-relative",
            "it names llmlint.yml by a relative path; llmlint reports its files absolute",
        ),
        ("config-garbage", "its output is not JSON"),
        ("config-rules-duplicate", "it declares rule \"r\" twice"),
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
        "llmlint lint exited with 2 and printed no JSON report: llmlint: the judge crashed"
    );
    for (lacks, says) in [
        ("warnings-malformed", "invalid type: string"),
        ("rules-malformed", "invalid type: string"),
        ("violations-malformed", "invalid type: string"),
        (
            "rules-duplicate",
            "it gives rule \"r\" more than one result",
        ),
        ("rules-bad-name", "\"not a rule\" is not a rule name"),
    ] {
        let out = with_fake(&s, lacks, &["run", "--format", "json"]);
        assert_eq!(code(&out), 1, "{lacks}: {out:?}");
        let error = case(&parse(&out), "add-b")["error"].clone();
        assert!(
            error
                .as_str()
                .unwrap()
                .contains(&format!("llmlint's report is malformed: {says}")),
            "{lacks}: {error}"
        );
    }
    // A report whose run exited otherwise than that report calls for is no
    // completed lint: the case errors, naming both.
    let out = with_fake(&s, "lint-exit-3", &["run", "--format", "json"]);
    assert_eq!(code(&out), 1, "{out:?}");
    let error = case(&parse(&out), "add-b")["error"].clone();
    assert!(
        error
            .as_str()
            .unwrap()
            .starts_with("llmlint lint exited with 3, but its report calls for exit 0"),
        "{error}"
    );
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
            "llmlint-test.yaml: judge.timeout_secs: invalid value: integer `0`, expected a \
             nonzero",
        ),
        ("instructions:\n  ignore: [\"a[\"]\n", "\"a[\""),
        (
            "instructions:\n  names: [docs/AGENTS.md]\n",
            "instructions.names[0]: \"docs/AGENTS.md\" is not a file name",
        ),
        (
            "acknowledge: [made-up]\n",
            "acknowledge[0]: \"made-up\" is not a warning key",
        ),
        ("llmlint:\n  bin: \" \"\n", "llmlint.bin: it is blank"),
        (
            "instructions:\n  map:\n    ../out/AGENTS.md: src\n",
            "\"../out/AGENTS.md\" names no file relative to the repository",
        ),
        (
            "instructions:\n  map:\n    svc/AGENTS.md: /etc\n",
            "\"/etc\" names no directory relative to the repository",
        ),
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
    // A misspelled variable under the settings' prefix (one `_` where the
    // path's `.` is two) is refused, naming it and the real ones, never
    // ignored as a variable nothing reads would be.
    let out = s
        .cmd(&["check"])
        .env("LLMLINT_TEST_JUDGE_MODEL", "m")
        .output()
        .unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("LLMLINT_TEST_JUDGE_MODEL: no such setting")
            && stderr(&out).contains("LLMLINT_TEST_JUDGE__MODEL"),
        "{out:?}"
    );
    // The one that names the program an SDK runs may be set for a whole shell.
    let out = s
        .cmd(&["history", "usage"])
        .env("LLMLINT_TEST_BIN", built("llmlint-test"))
        .output()
        .unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    // A setting's variable that is not UTF-8 is refused, never read as unset.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let out = s
            .cmd(&["check"])
            .env(
                "LLMLINT_TEST_JUDGE__MODEL",
                std::ffi::OsStr::from_bytes(b"m\xff"),
            )
            .output()
            .unwrap();
        assert_eq!(code(&out), 2, "{out:?}");
        assert!(
            stderr(&out)
                .contains("LLMLINT_TEST_JUDGE__MODEL (judge.model): its value is not UTF-8"),
            "{out:?}"
        );
    }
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

/// Globs that each parse but whose matcher cannot be built (past globset's
/// size limit) are refused as settings, never a panic: one glob alone where
/// it is written, and a set only built together (the case globs, or the
/// settings' ignore globs with a case's) where it is built.
#[test]
fn globs_too_large_to_match_are_refused_where_they_are_built() {
    let (s, _, second) = two_commits();
    // Each of these builds alone; two together pass the size limit.
    let half = |start: char| format!("{start}{}", "?".repeat(100_000));
    let whole = "?".repeat(300_000);

    s.cases(&case_yaml(&s, "add-b", &second, ""));
    s.write(
        "llmlint-test.yaml",
        &format!("instructions:\n  ignore: [\"{whole}\"]\n"),
    );
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(
        stderr(&out).contains("instructions.ignore[0]")
            && stderr(&out).contains("cannot be matched")
            && stderr(&out).contains("(300000 characters)")
            && !stderr(&out).contains("panicked"),
        "{}",
        stderr(&out)
    );

    s.write(
        "llmlint-test.yaml",
        &format!("cases: [\"{}\", \"{}\"]\n", half('a'), half('b')),
    );
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(
        stderr(&out).contains("setting cases: its 2 globs cannot be matched together")
            && !stderr(&out).contains("panicked"),
        "{}",
        stderr(&out)
    );

    s.write(
        "llmlint-test.yaml",
        &format!("instructions:\n  ignore: [\"{}\"]\n", half('a')),
    );
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        &format!("    instructions: {{ignore: [\"{}\"]}}\n", half('b')),
    ));
    let out = s.cmd(&["check", "--format", "json"]).output().unwrap();
    assert_eq!(code(&out), 1, "{}", stderr(&out));
    let report = parse(&out);
    let errored = case(&report, "add-b");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    let error = errored["error"].as_str().unwrap();
    assert!(
        error.starts_with(
            "setting instructions.ignore: with case add-b's instructions.ignore, its 2 globs \
             cannot be matched together"
        ),
        "{error}"
    );
    // Without the case's glob, the settings' alone builds and the case passes.
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 0, "{}", stderr(&out));

    // A case filter past the size limit is a usage error, never a panic. No
    // such filter fits in one command-line argument on Linux, so the SDK,
    // which takes filters of any length, carries it.
    super::sdk::wire_process(&s);
    let err = llmlint_test::Request::Check(llmlint_test::SuiteRequest {
        options: super::sdk::options(&s),
        cases: vec![whole.clone()],
        ..llmlint_test::SuiteRequest::default()
    })
    .execute()
    .expect_err("an oversized case filter is refused");
    let said = err.to_string();
    assert!(
        matches!(err, llmlint_test::Error::Usage(_))
            && said.contains("case filter")
            && said.contains("cannot be matched")
            && said.contains("(300000 characters)"),
        "{said:.300}"
    );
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
            "\"abc\" is not a full commit id",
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
            "gives exactly one of `result`, `relevant`, `rationale` and `at`",
        ),
        (
            &format!(
                "schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: null, \
                 expect: [{{ rule: r, rationale: \" \" }}] }}\n"
            ),
            "its `rationale` is empty",
        ),
        (
            &format!("schema_version: 1\ncases:\n  - {{ name: a, commit: {second} }}\n"),
            "missing field `base`",
        ),
        (
            &format!(
                "schema_version: 1\ncases:\n  - {{ name: a, commit: {second}, base: null, \
                 instructions: {{ map: {{ \"C:/x/AGENTS.md\": src }} }} }}\n"
            ),
            "\"C:/x/AGENTS.md\" names no file relative to the repository",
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
        text.contains(
            "add its expectations under `expect:`, each a `rule` and one of `result`, `relevant`, \
             `rationale` and `at`\n"
        ),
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

    // The judge answering outside its schema errors the case, naming it.
    s.verdicts(r#"{"r": {"holds": true, "rationale": "b is small"}, "e2": {"holds": true}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1);
    let errored = case(&report, "add-b");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    assert!(
        errored["error"]
            .as_str()
            .unwrap()
            .contains("the judge's answer does not match its schema"),
        "{errored:#}"
    );
}

/// The rationale judge's answer is held to what it was asked: a run whose
/// answer failed its schema, output that is no report, an answer missing an expectation, and one
/// answering an expectation it was not asked about each error the case,
/// naming what was wrong. llmlint's own judge answers throughout.
#[test]
fn a_rationale_judge_answer_that_is_not_what_was_asked_errors_the_case() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, rationale: \"says b is small\" }\n      \
         - { rule: r, rationale: \"says why\" }\n",
    ));
    s.verdicts(r#"{"r": {"holds": true, "rationale": "b is small"}}"#);
    let errored = |env: &[(&str, &str)]| -> String {
        let mut env = env.to_vec();
        env.push(("LLMLINT_MOCK_ONLY_FOR", "e1"));
        let (code, report) = s.json_env(&["run"], &env);
        assert_eq!(code, 1, "{report:#}");
        let case = case(&report, "add-b");
        assert_eq!(case["status"], "errored", "{case:#}");
        case["error"].as_str().unwrap().to_string()
    };

    let error = errored(&[("LLMLINT_MOCK_FAIL_SCHEMA", "1")]);
    assert!(
        error.starts_with("the judge's oneharness run did not complete"),
        "{error}"
    );

    let error = errored(&[("LLMLINT_MOCK_GARBAGE", "1")]);
    assert!(
        error.starts_with("the judge's oneharness output is not its JSON report"),
        "{error}"
    );

    let met = r#"{"reason": "it says so", "met": true}"#;
    let replies = s.base().join("replies.json");
    let script = |reply: String| {
        std::fs::write(&replies, format!("[{reply}]")).unwrap();
        let calls = s.base().join("replies.json.calls");
        let _ = std::fs::remove_dir_all(calls);
    };
    let replies_env = replies.to_str().unwrap();
    script(format!(r#"{{"e1": {met}}}"#));
    let error = errored(&[("LLMLINT_MOCK_REPLIES", replies_env)]);
    assert_eq!(
        error,
        "the judge's answer has no `met` and `reason` for e2 (rule r)"
    );

    script(format!(r#"{{"e1": {met}, "e2": {met}, "e3": {met}}}"#));
    let error = errored(&[("LLMLINT_MOCK_REPLIES", replies_env)]);
    assert_eq!(
        error,
        "the judge's answer has items it was not asked about (e3); it was asked about e1, e2"
    );

    // Answered as asked, the same case passes.
    script(format!(r#"{{"e1": {met}, "e2": {met}}}"#));
    let (code, report) = s.json_env(
        &["run"],
        &[
            ("LLMLINT_MOCK_REPLIES", replies_env),
            ("LLMLINT_MOCK_ONLY_FOR", "e1"),
        ],
    );
    assert_eq!(code, 0, "{report:#}");
}

/// The mock's record of the judged tree is all of it or nothing: a file it
/// cannot read stops the mock (exit 2, naming it) rather than leaving the file
/// out of a record a journey would read as the tree.
#[cfg(unix)]
#[test]
fn the_mock_refuses_a_tree_it_cannot_record() {
    use std::os::unix::fs::PermissionsExt;
    let s = Sandbox::new();
    s.write("sealed.txt", "x\n");
    let sealed = s.root().join("sealed.txt");
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&sealed).is_ok() {
        // Run as root, which reads any file: nothing here can be unreadable.
        return;
    }
    let mut cmd = std::process::Command::new(built("llmlint-mock-oneharness"));
    cmd.args(["run", "--format", "json", "--cwd"]).arg(s.root());
    s.wire(&mut cmd);
    let out = cmd.output().unwrap();
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("mock: LLMLINT_MOCK_TREELOG: reading ")
            && stderr(&out).contains("sealed.txt"),
        "{out:?}"
    );
    assert!(out.stdout.is_empty(), "{out:?}");
}

#[test]
fn the_rationale_judge_reads_the_harness_a_fallback_ran_and_no_other() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, rationale: \"says b is small\" }\n",
    ));
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is small"},
            "e1": {"reason": "it says b is small", "met": true}}"#,
    );
    // oneharness fell through a skipped harness to the one that answered:
    // that one's answer decides the expectation.
    let (code, report) = s.json_env(&["run"], &[("LLMLINT_MOCK_FALLBACK", "1")]);
    assert_eq!(code, 0, "{report:#}");
    let passed = case(&report, "add-b");
    assert_eq!(passed["expectations"][0]["outcome"], "met", "{passed:#}");
    assert_eq!(passed["expectations"][0]["reason"], "it says b is small");

    // A fallback run naming no harness that ran gave no answer, whatever a
    // result carries: the case errors, listing each harness and its status.
    let (code, report) = s.json_env(
        &["run"],
        &[
            ("LLMLINT_MOCK_FALLBACK", "1"),
            ("LLMLINT_MOCK_FALLBACK_NO_RAN", "1"),
        ],
    );
    assert_eq!(code, 1, "{report:#}");
    let errored = case(&report, "add-b");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    let error = errored["error"].as_str().unwrap();
    assert!(
        error.starts_with("the judge gave no answer: codex (skipped: "),
        "{error}"
    );
    assert!(error.contains("; claude-code (ok: no answer)"), "{error}");
}

/// A carried file mapped under a directory that is a symlink in the commit's
/// tree is never written through it: the case errors, naming the directory.
#[cfg(unix)]
#[test]
fn a_carried_file_is_never_written_through_a_symlinked_historical_directory() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("AGENTS.md", "Keep functions small.\n")
        .write("real/x.rs", "fn x() {}\n")
        .symlink("link", "real")
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let second = s.commit("feat: add b");
    s.write("svc/AGENTS.md", "Service rules.\n");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    instructions:\n      map:\n        svc/AGENTS.md: link\n",
    ));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "{report:#}");
    let errored = case(&report, "add-b");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    let error = errored["error"].as_str().unwrap();
    assert!(
        error.contains("link/AGENTS.md would be written through this symlinked directory"),
        "{error}"
    );
    // The symlink's target in the user's checkout is untouched.
    assert!(!s.root().join("real/AGENTS.md").exists());
}

/// A directory discovery cannot read fails the command, naming it, rather
/// than silently shrinking the suite or the instruction files carried.
#[cfg(unix)]
#[test]
fn an_unreadable_directory_fails_discovery_rather_than_being_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let (s, _, second) = two_commits();
    s.write(
        "suite/cases/c.yaml",
        &format!(
            "schema_version: 1\ncases:\n{}",
            case_yaml(&s, "add-b", &second, "")
        ),
    )
    .write("suite/llmlint-test.yaml", "cases: [\"cases/*.yaml\"]\n")
    .write("locked/x.rs", "fn x() {}\n");
    let locked = s.root().join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    // A user who can read it anyway (root) cannot see this refusal.
    if std::fs::read_dir(&locked).is_ok() {
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    // The case files' walk meets it first...
    let cases = s.cmd(&["check"]).output().unwrap();
    // ...and with the suite elsewhere, the instruction files' walk does.
    let instructions = s
        .cmd(&["check", "--config", "suite/llmlint-test.yaml"])
        .output()
        .unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code(&cases), 2, "{cases:?}");
    assert!(
        stderr(&cases).contains("cannot list the case files"),
        "{}",
        stderr(&cases)
    );
    assert_eq!(code(&instructions), 2, "{instructions:?}");
    assert!(
        stderr(&instructions).contains("find the instruction files in"),
        "{}",
        stderr(&instructions)
    );
}

/// Outside Windows a `\` is a literal character of a file name, not a
/// separator: a repository holding `src\b.rs` is refused, naming that file,
/// rather than read as the different path `src/b.rs`.
#[cfg(unix)]
#[test]
fn a_file_name_holding_a_backslash_is_refused_not_aliased() {
    let (s, _, _) = two_commits();
    s.write("src\\b.rs", "fn c() {}\n");
    let odd = s.commit("feat: add a backslashed name");
    s.cases(&case_yaml(&s, "odd", &odd, ""));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "{report:#}");
    let errored = case(&report, "odd");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    let error = errored["error"].as_str().unwrap();
    assert!(
        error.contains(r#""src\\b.rs" names no file relative to the repository"#),
        "{error}"
    );
    assert!(!error.contains("src/b.rs"), "{error}");

    // Reached through a symlink (macOS's temporary directory is one), the
    // SDK and the CLI name the repository by the same, physical, path: the
    // parity check inside `json_in` compares the two refusals word for word.
    let link = s.base().join("linked-repo");
    std::os::unix::fs::symlink(s.root(), &link).unwrap();
    let (code, report) = s.json_in(&link, &["check"]);
    assert_eq!(code, 1, "{report:#}");
    let error = case(&report, "odd")["error"].as_str().unwrap().to_string();
    assert!(!error.contains("linked-repo"), "{error}");
}
