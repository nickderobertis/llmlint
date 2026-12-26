//! `result`, `relevant`, `rationale` and `at` expectations: met, unmet with a
//! message naming what llmlint said, and the refusals decided before any
//! model turn.

use serde_json::{json, Value};

use super::basics::two_commits;
use crate::support::*;

fn with_cases(expect: &str) -> Sandbox {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        &format!("    expect:\n{expect}"),
    ));
    s
}

#[test]
fn result_and_relevant_expectations_pass_and_fail_with_what_llmlint_said() {
    let s = with_cases(
        "      - { rule: r, result: pass }\n      - { rule: r, relevant: true }\n      \
         - { rule: scoped, relevant: false }\n      - { rule: scoped, result: pass }\n      \
         - { rule: r, result: fail }\n      - { rule: scoped, relevant: true }\n",
    );
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is one line"},
            "scoped": {"relevant": false, "holds": true, "rationale": "no docs"}}"#,
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "a failed expectation fails the run: {report:#}");
    let case = case(&report, "add-b");
    assert_eq!(case["status"], "failed");
    let e = case["expectations"].as_array().unwrap();
    assert_eq!(
        e[0],
        json!({"rule": "r", "expected": {"result": "pass"}, "outcome": "met", "actual": "pass"})
    );
    assert_eq!(e[1]["outcome"], "met");
    assert_eq!(
        e[2],
        json!({"rule": "scoped", "expected": {"relevant": false}, "outcome": "met", "actual": "not_relevant"})
    );
    // A `result` on a rule llmlint did not judge fails, saying so.
    assert_eq!(e[3]["outcome"], "unmet");
    assert_eq!(
        e[3]["reason"],
        "rule \"scoped\" was not relevant to the commit's change (llmlint: not_relevant), so it \
         did not pass"
    );
    assert_eq!(e[4]["outcome"], "unmet");
    assert_eq!(
        e[4]["reason"],
        "expected rule \"r\" to fail, but it passed: b is one line"
    );
    assert_eq!(
        e[5]["reason"],
        "expected rule \"scoped\" to be relevant to the commit's change, but llmlint did not \
         judge it (not_relevant)"
    );

    // The human report names each unmet expectation and why.
    let out = s.cmd(&["run"]).output().unwrap();
    assert_eq!(code_of(&out), 1);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("FAIL add-b"), "{text}");
    assert!(text.contains("FAILED r: result: fail (llmlint: pass)\n      expected rule \"r\" to fail, but it passed: b is one line"), "{text}");
    assert!(text.contains("1 case(s): 0 passed, 1 failed"), "{text}");
}

fn code_of(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn every_rationale_expectation_of_a_case_is_decided_in_one_judge_call() {
    let s = with_cases(
        "      - { rule: r, rationale: \"says b is too long\" }\n      \
         - { rule: scoped, rationale: \"mentions the docs\" }\n",
    );
    s.verdicts(
        r#"{"r": {"holds": false, "rationale": "b is far too long", "violations": []},
            "scoped": {"relevant": true, "holds": true, "rationale": "the docs are short"},
            "e1": {"reason": "it says b is too long", "met": true},
            "e2": {"reason": "it talks about length, not docs", "met": false}}"#,
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    assert_eq!(s.rationale_judge_calls(), 1, "{:?}", s.judge_calls());
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "met");
    assert_eq!(e[0]["reason"], "it says b is too long");
    assert_eq!(e[1]["outcome"], "unmet");
    assert_eq!(e[1]["reason"], "it talks about length, not docs");
    // The judge was asked about llmlint's own rationale for each rule.
    let prompt = s.prompts().last().unwrap()["prompt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        prompt.contains(
            "## e1\nRule: r\nRationale:\nb is far too long\nExpectation:\nsays b is too long"
        ),
        "{prompt}"
    );
    assert!(prompt.contains("## e2\nRule: scoped"), "{prompt}");
}

#[test]
fn the_judge_settings_choose_the_rationale_judges_harness_and_model() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    let dump = s.base().join("judge-args.txt");
    let dump_env = [("LLMLINT_MOCK_DUMP_ARGS", dump.to_str().unwrap())];
    // The last oneharness call of a run is the rationale judge's.
    let judge_args = |settings: &str| {
        s.write("llmlint-test.yaml", settings);
        let (code, report) = s.json_env(&["run"], &dump_env);
        assert_eq!(code, 0, "{report:#}");
        let args: Vec<String> = std::fs::read_to_string(&dump)
            .expect("the judge's arguments")
            .lines()
            .map(str::to_string)
            .collect();
        assert!(
            args.iter().any(|a| a == "## e1"),
            "the rationale judge's call: {args:?}"
        );
        args
    };
    let after = |args: &[String], flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .map(|i| args[i + 1].clone())
    };

    // By default the judge runs on claude-code, and the harness picks the model.
    let args = judge_args("judge: {}\n");
    assert_eq!(
        after(&args, "--harness").as_deref(),
        Some("claude-code"),
        "{args:?}"
    );
    assert_eq!(after(&args, "--model"), None, "{args:?}");
    assert_eq!(
        after(&args, "--timeout").as_deref(),
        Some("300"),
        "{args:?}"
    );

    // A null harness lets oneharness choose; a model and a timeout reach the
    // judge.
    let args = judge_args("judge:\n  harness: null\n  model: judge-model\n  timeout_secs: 7\n");
    assert_eq!(after(&args, "--harness"), None, "{args:?}");
    assert_eq!(
        after(&args, "--model").as_deref(),
        Some("judge-model"),
        "{args:?}"
    );
    assert_eq!(after(&args, "--timeout").as_deref(), Some("7"), "{args:?}");

    // `judge.oneharness_bin` is the judge's own binary, apart from the one
    // llmlint runs: llmlint still lints through the mock, and the case errors
    // naming the judge's binary that cannot start.
    let (code, report) = s.json(&["run", "--set", "judge.oneharness_bin=no-such-oneharness"]);
    assert_eq!(code, 1, "{report:#}");
    let error = case(&report, "add-b")["error"].clone();
    assert!(
        error
            .as_str()
            .unwrap()
            .starts_with("cannot run oneharness (no-such-oneharness): "),
        "{error}"
    );
}

#[test]
fn a_rationale_expectation_with_rationales_off_is_refused_before_any_model_turn() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("version: 1\n", "version: 1\nrationales: false\n"),
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let refused = case(&report, "add-b");
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["refusal"]["kind"], "rationales-off");
    let message = refused["refusal"]["message"].as_str().unwrap();
    assert!(
        message.contains("`llmlint.args: [--rationales]`"),
        "{message}"
    );
    assert!(
        s.judge_calls().is_empty(),
        "no model turn: {:?}",
        s.judge_calls()
    );

    // The setting it names turns them on, and the case runs.
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    let (code, report) = s.json(&["run", "--set", r#"llmlint.args=["--rationales"]"#]);
    assert_eq!(code, 0, "{report:#}");

    // A rule's own `rationale: false` wins over the run's setting.
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace(
            "description: \"Functions are small.\"",
            "description: \"Functions are small.\", rationale: false",
        ),
    );
    s.clear_logs();
    let (code, report) = s.json(&["run", "--set", r#"llmlint.args=["--rationales"]"#]);
    assert_eq!(code, 1, "{report:#}");
    let message = case(&report, "add-b")["refusal"]["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        message.contains("turns its own rationale off (`rationale: false`)"),
        "{message}"
    );
    assert!(s.judge_calls().is_empty());
}

#[test]
fn an_expectation_on_a_rule_no_config_declares_is_refused() {
    let s = with_cases("      - { rule: nope, result: pass }\n");
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-b");
    assert_eq!(case["refusal"]["kind"], "unknown-rule");
    assert!(case["refusal"]["message"]
        .as_str()
        .unwrap()
        .contains("rule \"nope\""));
    assert!(s.judge_calls().is_empty());
}

/// A rule llmlint skips (no file it covers changed) or ignores (every file it
/// covers carries an `ignore-file` directive for it) was not judged: a
/// `relevant: false` on it is met, and a `result` on it fails, naming what
/// llmlint said.
#[test]
fn skipped_and_ignored_rules_are_not_relevant_and_fail_a_result() {
    // Assembled, so no scan of this source reads it as a directive.
    let directive = format!("// llmlint{} ignore-file[ign] generated code\n", ":");
    let config = format!(
        "{ROOT_CONFIG}  - {{ name: docs_only, description: \"Docs are short.\", files: {{ include: [\"docs/**\"] }} }}\n  \
         - {{ name: ign, description: \"No generated code.\", files: {{ include: [\"src/**\"] }} }}\n"
    );
    let s = Sandbox::new();
    s.write("llmlint.yml", &config)
        .write("src/lib.rs", &format!("{directive}fn a() {{}}\n"));
    s.commit("chore: start");
    s.write(
        "src/lib.rs",
        &format!("{directive}fn a() {{}}\nfn b() {{}}\n"),
    );
    let commit = s.commit("feat: add b");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      \
         - { rule: docs_only, relevant: false }\n      \
         - { rule: ign, relevant: false }\n      \
         - { rule: docs_only, result: pass }\n      \
         - { rule: ign, result: fail }\n      \
         - { rule: ign, relevant: true }\n",
    ));
    s.verdicts(r#"{"r": true, "scoped": {"relevant": false, "holds": true}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let e = case(&report, "add-b")["expectations"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        e[0],
        json!({"rule": "docs_only", "expected": {"relevant": false}, "outcome": "met", "actual": "skipped"})
    );
    assert_eq!(
        e[1],
        json!({"rule": "ign", "expected": {"relevant": false}, "outcome": "met", "actual": "ignored"})
    );
    assert_eq!(e[2]["outcome"], "unmet");
    assert_eq!(
        e[2]["reason"],
        "rule \"docs_only\" was not relevant to the commit's change (llmlint: skipped), so it \
         did not pass"
    );
    assert_eq!(e[3]["outcome"], "unmet");
    assert_eq!(
        e[3]["reason"],
        "rule \"ign\" was not relevant to the commit's change (llmlint: ignored), so it did \
         not fail"
    );
    assert_eq!(
        e[4]["reason"],
        "expected rule \"ign\" to be relevant to the commit's change, but llmlint did not \
         judge it (ignored)"
    );
    // Neither was sent to llmlint's judge.
    for call in s.judge_calls() {
        assert!(
            !call.iter().any(|rule| rule == "docs_only" || rule == "ign"),
            "{call:?}"
        );
    }
}

// llmlint: ignore-block[e2e_not_mocked] the oneharness placed beside llmlint-test is the repository's mock-oneharness fixture, the double AGENTS.md makes the one thing the e2e suites stand in (the paid model boundary); what this journey proves is where the real built llmlint-test and llmlint look for it, which holds for any binary of that name, and the llmlint-test-packaging journey runs the real oneharness a wheel install brings
#[test]
fn a_oneharness_found_only_beside_llmlint_test_is_the_one_llmlint_runs() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    // A tool environment's layout: llmlint-test with oneharness beside it, and
    // a PATH (git's directory alone) holding neither. llmlint is named, so the
    // only oneharness either program can reach is the one beside llmlint-test.
    let exe = std::env::consts::EXE_SUFFIX;
    let git_only = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join(format!("git{exe}")).is_file())
        .expect("git is on PATH");
    let oneharness = format!("oneharness{exe}");
    for dir in [&git_only, built("llmlint").parent().unwrap()] {
        assert!(
            !dir.join(&oneharness).exists(),
            "{} holds a oneharness, so this journey cannot keep one out of reach",
            dir.display()
        );
    }
    let env = s.base().join("env");
    std::fs::create_dir_all(&env).unwrap();
    let copy = env.join(format!("llmlint-test{exe}"));
    std::fs::copy(built("llmlint-test"), &copy).unwrap();
    let run = || {
        let mut cmd = std::process::Command::new(&copy);
        cmd.args(["run", "--format", "json"]).current_dir(s.root());
        s.wire(&mut cmd);
        cmd.env_remove(llmlint_test::settings::env_name("judge.oneharness_bin"))
            .env_remove("LLMLINT_ONEHARNESS_BIN")
            .env("PATH", &git_only)
            .output()
            .unwrap()
    };
    let out = run();
    assert_eq!(code_of(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("cannot find oneharness"),
        "a run with no oneharness names it: {out:?}"
    );

    std::fs::copy(built("llmlint-mock-oneharness"), env.join(&oneharness)).unwrap();
    s.clear_logs();
    let out = run();
    assert_eq!(code_of(&out), 0, "{out:?}");
    let report = parse(&out);
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "met", "{report:#}");
    // llmlint judged the rule through it, and the rationale judge ran after.
    let calls = s.judge_calls();
    assert!(
        calls.len() >= 2,
        "llmlint's and the judge's calls: {calls:?}"
    );
    assert_eq!(s.rationale_judge_calls(), 1, "{calls:?}");
}
// llmlint: ignore-end[e2e_not_mocked]

// llmlint: ignore-block[e2e_not_mocked] these journeys run the built llmlint-test and llmlint over real repositories; what llmlint and the judge answer comes from the mock-oneharness fixture, the paid model boundary AGENTS.md makes the one thing the e2e suites stand in, because each journey needs a model naming exact lines and reasons
/// A repository whose last commit rewrites lines 3 and 4 of `src/pay.tsx`,
/// removes line 20 and adds a line at its end, with one case at it. It also adds
/// `src/other.tsx`, and one line to `src/more.tsx`, and takes one from
/// `src/less.tsx`.
fn pay(expect: &str) -> Sandbox {
    let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/pay.tsx", &(lines.join("\n") + "\n"))
        .write("src/same.tsx", "same\n")
        .write("src/less.tsx", "kept\ngone\n")
        .write("src/more.tsx", "kept\n");
    s.commit("chore: start");
    lines[2] = "throw new Error(\"Refusé 💳\");".to_string();
    lines[3] = "return null;".to_string();
    lines.remove(19);
    lines.push("export default pay;".to_string());
    s.write("src/pay.tsx", &(lines.join("\n") + "\n"))
        .write("src/other.tsx", "export {};\n")
        .write("src/less.tsx", "kept\n")
        .write("src/more.tsx", "kept\nadded\n");
    let commit = s.commit("feat: refuse the card");
    s.cases(&case_yaml(
        &s,
        "refused-card",
        &commit,
        &format!("    expect:\n{expect}"),
    ));
    s
}

/// `at` entries about rule `r` in `src/pay.tsx`, one for each of `places` (the
/// rest of an `at`).
fn places(places: &[&str]) -> String {
    places
        .iter()
        .map(|place| format!("      - {{ rule: r, at: {{ file: src/pay.tsx, {place} }} }}\n"))
        .collect()
}

fn outcomes(case: &Value) -> Vec<&str> {
    case["expectations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["outcome"].as_str().unwrap())
        .collect()
}

#[test]
fn a_failed_rule_is_held_to_the_lines_llmlint_named() {
    let s = pay(&places(&[
        "range: 3",
        "range: 3-4",
        "range: \"3:18-25\"",
        "range: \"3:11-4:6\"",
        "range: 20, side: before",
        "range: 4",
        "range: 30",
    ]));
    let fails_at = |violations: &str| {
        s.verdicts(&format!(
            r#"{{"r": {{"holds": false, "rationale": "no advice", "violations": {violations}}}}}"#
        ));
        s.clear_logs();
        let (code, report) = s.json(&["run"]);
        assert_eq!(code, 1, "{report:#}");
        assert_eq!(
            s.rationale_judge_calls(),
            0,
            "lines are compared, not judged"
        );
        case(&report, "refused-card").clone()
    };

    // Naming other places too is allowed.
    let case = fails_at(
        r#"[{"file": "src/other.tsx", "line": 1}, {"file": "./src/pay.tsx", "line": 3, "message": "m"}]"#,
    );
    assert_eq!(
        outcomes(&case),
        ["met", "met", "met", "met", "unmet", "unmet", "unmet"],
        "{case:#}"
    );
    let place = |line: u64, columns: [Option<u64>; 2], text: &str| {
        json!({
            "path": "src/pay.tsx",
            "start": {"line": line, "column": columns[0]},
            "end": {"line": line, "column": columns[1]},
            "side": "after",
            "text": text,
        })
    };
    let cited = json!([
        {"file": "src/other.tsx", "range": "1"},
        {"file": "./src/pay.tsx", "range": "3"},
    ]);
    assert_eq!(
        case["expectations"][2],
        json!({
            "rule": "r",
            "expected": {"at": {"file": "src/pay.tsx", "range": "3:18-25"}},
            "outcome": "met",
            "actual": "fail",
            "place": place(3, [Some(18), Some(25)], "Refusé 💳"),
            "cited": cited,
        })
    );
    assert_eq!(
        case["expectations"][5],
        json!({
            "rule": "r",
            "expected": {"at": {"file": "src/pay.tsx", "range": "4"}},
            "outcome": "unmet",
            "actual": "fail",
            "reason": "expected rule \"r\" to fail at src/pay.tsx:4, but llmlint named only \
                       src/other.tsx:1, ./src/pay.tsx:3",
            "place": place(4, [None, None], "return null;"),
            "cited": cited,
        })
    );
    assert_eq!(
        case["expectations"][4]["expected"],
        json!({"at": {"file": "src/pay.tsx", "range": "20", "side": "before"}})
    );

    // A span of lines names each of them; a removed line is met by its number.
    let case = fails_at(
        r#"[{"file": "src/pay.tsx", "line": 4, "end_line": 20}, {"file": "src/pay.tsx", "line": 40, "end_line": 2}]"#,
    );
    assert_eq!(
        outcomes(&case),
        ["unmet", "met", "unmet", "met", "met", "met", "unmet"],
        "{case:#}"
    );
    assert_eq!(
        case["expectations"][0]["cited"],
        json!([
            {"file": "src/pay.tsx", "range": "4-20"},
            {"file": "src/pay.tsx", "range": "40"},
        ])
    );

    // A citation with no line or no file is none, and an end of 0 is no end.
    let case = fails_at(
        r#"[{"file": "src/pay.tsx", "line": 0}, {"file": " ", "line": 4}, {"file": "src/pay.tsx", "line": 3, "end_line": 0}]"#,
    );
    assert_eq!(
        case["expectations"][0]["cited"],
        json!([{"file": "src/pay.tsx", "range": "3"}])
    );

    // Naming no line at all meets none, and says so.
    let case = fails_at(r#"[{"message": "somewhere"}, {"file": "src/pay.tsx"}]"#);
    assert!(outcomes(&case).iter().all(|o| *o == "unmet"), "{case:#}");
    assert_eq!(
        case["expectations"][0]["reason"],
        "expected rule \"r\" to fail at src/pay.tsx:3, but llmlint named no line"
    );
    assert!(case["expectations"][0].get("cited").is_none(), "{case:#}");

    let out = s.cmd(&["run"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(
            "  FAILED r: at: src/pay.tsx:3:18-25 (llmlint: fail)\n      | Refusé 💳\n      \
             expected rule \"r\" to fail at src/pay.tsx:3:18-25, but llmlint named no line\n"
        ),
        "{text}"
    );
}

#[test]
fn a_passed_rules_rationale_is_held_to_the_place_in_the_one_judge_call() {
    let s = pay(&format!(
        "      - {{ rule: r, result: pass }}\n{}      \
         - {{ rule: r, rationale: \"says what to do next\" }}\n      \
         - {{ rule: scoped, at: {{ file: src/pay.tsx, range: 3 }} }}\n",
        places(&[
            "range: \"3:18-25\"",
            "range: 20, side: before",
            "range: \"3:11-4:6\""
        ])
    ));
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "The refusal names the card."},
            "scoped": {"relevant": false, "holds": true},
            "e2": {"reason": "it is about the refusal", "met": true},
            "e3": {"reason": "it says nothing of the removed line", "met": false},
            "e4": {"reason": "the refusal is there", "met": true},
            "e5": {"reason": "it gives no next step", "met": false}}"#,
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "refused-card");
    assert_eq!(
        outcomes(case),
        ["met", "met", "unmet", "met", "unmet", "unmet"],
        "{case:#}"
    );
    let e = &case["expectations"];
    assert_eq!(e[1]["reason"], "it is about the refusal");
    assert_eq!(e[1]["place"]["text"], "Refusé 💳");
    assert_eq!(e[2]["reason"], "it says nothing of the removed line");
    assert_eq!(
        e[5]["reason"],
        "rule \"scoped\" was not relevant to the commit's change (llmlint: not_relevant), so it \
         has no rationale"
    );
    assert_eq!(s.rationale_judge_calls(), 1, "{:?}", s.judge_calls());
    let prompts = s.prompts();
    let prompt = prompts.last().unwrap()["prompt"].as_str().unwrap();
    for item in [
        "## e2\nRule: r\nRationale:\nThe refusal names the card.\nPlace: src/pay.tsx, line 3, \
         characters 18 to 25\nWhat stands there:\nRefusé 💳\n",
        "Place: src/pay.tsx, line 20 (before the change, which removed it)\nWhat stands \
         there:\nline 20\n",
        "Place: src/pay.tsx, line 3, character 11 to line 4, character 6\nWhat stands there:\n\
         Error(\"Refusé 💳\");\nreturn\n",
        "## e5\nRule: r\nRationale:\nThe refusal names the card.\nExpectation:\nsays what to do \
         next\n",
    ] {
        assert!(prompt.contains(item), "{item}: {prompt}");
    }
    assert!(!prompt.contains("## e6"), "{prompt}");

    // Judged, but with no rationale: there is nothing to hold to the place.
    s.verdicts(r#"{"r": {"holds": true}}"#);
    s.clear_logs();
    let (_, report) = s.json(&["run"]);
    let case = crate::support::case(&report, "refused-card");
    assert_eq!(
        case["expectations"][1]["reason"],
        "llmlint gave no rationale for rule \"r\""
    );
    assert_eq!(s.rationale_judge_calls(), 0);
}

#[test]
fn check_shows_the_text_each_range_covers() {
    let s = pay(&places(&[
        "range: \"3:18-25\"",
        "range: 3-4",
        "range: 20, side: before",
    ]));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 0, "{report:#}");
    let case = case(&report, "refused-card");
    assert_eq!(outcomes(case), ["unchecked"; 3], "{case:#}");
    assert_eq!(case["expectations"][0]["place"]["text"], "Refusé 💳");
    let out = s.cmd(&["check"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(
            "  expects r: at: src/pay.tsx:3:18-25\n      | Refusé 💳\n  \
             expects r: at: src/pay.tsx:3-4\n      | throw new Error(\"Refusé 💳\");\n      \
             | return null;\n  \
             expects r: at: src/pay.tsx:20 before the change\n      | line 20\n"
        ),
        "{text}"
    );
    assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());
}

#[test]
fn a_place_outside_the_commits_change_is_refused_before_any_model_turn() {
    let s = pay("");
    let commit = s.sha("HEAD");
    // Each place, beside what its refusal says.
    let refused = [
        ("src/pay.tsx, range: 12", "line 12 of src/pay.tsx is outside the commit's change, whose changed lines there are 3-4, 30"),
        ("src/pay.tsx, range: 1-2", "the commit leaves it unchanged"),
        ("src/pay.tsx, range: 4-20", "line 8 of src/pay.tsx is outside the commit's change"),
        ("src/pay.tsx, range: 30-31", "line 31 is past the end of src/pay.tsx, which has 30 line(s) after the change"),
        ("src/pay.tsx, range: \"4:1-13\"", "character 13 is past the end of line 4 of src/pay.tsx, which has 12 character(s)"),
        ("src/pay.tsx, range: \"3:29-4:1\"", "character 29 is past the end of line 3 of src/pay.tsx, which has 28 character(s)"),
        ("src/pay.tsx, range: 19, side: before", "the commit leaves it unchanged"),
        ("src/same.tsx, range: 1", "the commit's change shows no file named src/same.tsx after it"),
        ("src/other.tsx, range: 1, side: before", "the commit's change shows no file named src/other.tsx before it"),
        ("src/less.tsx, range: 1", "the commit adds no line to src/less.tsx; name a line it removes with `side: before`"),
        ("src/more.tsx, range: 1, side: before", "the commit removes no line of src/more.tsx"),
    ];
    let cases: String = refused
        .iter()
        .enumerate()
        .map(|(n, (place, _))| {
            let expect = format!("    expect:\n      - {{ rule: r, at: {{ file: {place} }} }}\n");
            case_yaml(&s, &format!("c{n}"), &commit, &expect)
        })
        .collect();
    s.cases(&cases);
    let spawned = s.base().join("spawned");
    let judged = |report: &Value| {
        assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());
        assert_eq!(report["summary"]["refused"], refused.len(), "{report:#}");
    };
    for command in ["check", "run"] {
        let (code, report) = s.json(&[command]);
        assert_eq!(code, 1, "{report:#}");
        judged(&report);
        for (n, (place, says)) in refused.iter().enumerate() {
            let refusal = &case(&report, &format!("c{n}"))["refusal"];
            assert_eq!(refusal["kind"], "place-not-in-change", "{place}");
            let message = refusal["message"].as_str().unwrap();
            assert!(message.contains(says), "{place}: {message}");
        }
    }

    // A range no commit could hold stops the command where it is read.
    for (range, says) in [
        ("4-3", "range \"4-3\" ends before it starts"),
        ("\"3:9-2\"", "range \"3:9-2\" ends before it starts"),
        ("0", "\"0\" is not a range"),
        ("\"3:9\"", "\"3:9\" is not a range"),
    ] {
        let expect = format!("    expect:\n{}", places(&[&format!("range: {range}")]));
        s.cases(&case_yaml(&s, "c", &commit, &expect));
        let out = s
            .cmd(&["check"])
            .env("LLMLINT_MOCK_SPAWNLOG", &spawned)
            .output()
            .unwrap();
        assert_eq!(code_of(&out), 2, "{range}: {out:?}");
        assert!(stderr(&out).contains(says), "{range}: {}", stderr(&out));
        assert!(!spawned.exists(), "{range}: a harness was started");
    }
}

#[test]
fn a_place_on_an_expected_pass_needs_rationales_on() {
    let s = pay(&format!(
        "      - {{ rule: r, result: pass }}\n{}",
        places(&["range: 3"])
    ));
    let off = ROOT_CONFIG.replace("version: 1\n", "version: 1\nrationales: false\n");
    s.write("llmlint.yml", &off);
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "{report:#}");
    let refusal = &case(&report, "refused-card")["refusal"];
    assert_eq!(refusal["kind"], "rationales-off");
    let message = refusal["message"].as_str().unwrap();
    assert!(
        message.contains(
            "an `at` expectation on rule \"r\", which the case expects to pass, cannot be \
             decided, because rationales are off for this run"
        ),
        "{message}"
    );
    assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());

    // One on an expected failure is compared by line, and needs none.
    let cases = s.root().join("llmlint-tests/cases.yaml");
    let text = std::fs::read_to_string(&cases).unwrap();
    std::fs::write(&cases, text.replace("result: pass", "result: fail")).unwrap();
    s.verdicts(r#"{"r": {"holds": false, "violations": [{"file": "src/pay.tsx", "line": 3}]}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
}

/// One case of the workload a budget measures, and the judge calls
/// llmlint-test made for it (`llmlint-test/budgets`, which reads what this records).
#[derive(serde::Serialize)]
struct Measured {
    case: String,
    kind: &'static str,
    /// The characters each judge call sent.
    calls: Vec<usize>,
}

/// Where the `test` target has the workload's judge calls recorded, relative to
/// this package, where its tests run.
const TELEMETRY: &str = "JUDGE_CALLS_TELEMETRY";

#[test]
fn a_suite_of_every_kind_of_case_asks_the_judge_only_what_a_rationale_must_decide() {
    let result = "      - { rule: r, result: pass }\n".to_string();
    let rationales: String = ["names the card", "says it was refused", "says what is next"]
        .map(|text| format!("      - {{ rule: r, rationale: \"{text}\" }}\n"))
        .concat();
    let three = places(&[
        "range: \"3:18-25\"",
        "range: 3-4",
        "range: 20, side: before",
    ]);
    let kinds = [
        ("verdict", result.clone()),
        ("rationales", format!("{result}{rationales}")),
        ("places", format!("{result}{three}")),
        (
            "places-and-rationales",
            format!("{result}{three}{rationales}"),
        ),
    ];
    let s = pay("");
    let commit = s.sha("HEAD");
    let cases: String = kinds
        .iter()
        .flat_map(|(kind, expect)| {
            (1..=3).map(move |n| (format!("{kind}-{n}"), format!("    expect:\n{expect}")))
        })
        .map(|(name, expect)| case_yaml(&s, &name, &commit, &expect))
        .collect();
    s.cases(&cases);
    let answers: String = (2..=7)
        .map(|n| format!(r#", "e{n}": {{"reason": "it does", "met": true}}"#))
        .collect();
    s.verdicts(&format!(
        r#"{{"r": {{"holds": true, "rationale": "The refusal names the card."}}{answers}}}"#
    ));
    // One case at a time, so each judge call follows the lint of its own case.
    let (code, report) = s.json(&["run", "--set", "max_parallel=1"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(report["summary"]["passed"], 12, "{report:#}");

    let sent = |prompt: &Value| -> usize {
        ["system", "prompt"]
            .map(|part| prompt[part].as_str().unwrap().chars().count())
            .iter()
            .sum()
    };
    let mut measured: Vec<Measured> = Vec::new();
    let mut names = report["cases"].as_array().unwrap().iter();
    for (asked, prompt) in s.judge_calls().iter().zip(s.prompts()) {
        if asked.iter().all(|name| is_expectation_id(name)) {
            measured.last_mut().unwrap().calls.push(sent(&prompt));
        } else {
            let case = names.next().unwrap()["name"].as_str().unwrap().to_string();
            let kind = kinds
                .iter()
                .map(|(kind, _)| *kind)
                .find(|kind| case.strip_prefix(kind).is_some_and(|n| n.len() == 2))
                .unwrap();
            let calls = Vec::new();
            measured.push(Measured { case, kind, calls });
        }
    }
    assert_eq!(measured.len(), 12, "one lint for each case");
    for case in &measured {
        assert_eq!(
            case.calls.is_empty(),
            case.kind == "verdict",
            "{}",
            case.case
        );
    }
    if let Some(path) = std::env::var_os(TELEMETRY) {
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let telemetry = json!({"schema_version": 1, "cases": measured});
        std::fs::write(&path, format!("{telemetry:#}\n")).unwrap();
    }
}
// llmlint: ignore-end[e2e_not_mocked]
