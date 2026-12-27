//! What `run` keeps and `history` answers: every way a case ends with the facts of
//! the real checkout, each suite run apart, a rule's every evaluation, what still
//! answers without the lint runs, the disk it all takes, and lists of several pages.

// llmlint: ignore-file[e2e_not_mocked] fake-llmlint runs the real built llmlint and only lacks what a journey names (an older version, a command), which no built llmlint does; everything else is the built binaries over real repositories, with only the oneharness model boundary stood in by the repository's fixture

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use llmlint_test::documents::{
    CaseResult, RuleEvaluation, SuiteId, TestEvaluation, TestSuite, Timestamp, Wording,
};
use llmlint_test::history::query::{
    AsExpected, CaseSort, CasesQuery, EvaluationsQuery, Page, SuiteSort, SuitesQuery,
};
use llmlint_test::history::History;
use llmlint_test::{DocumentName, SchemaTarget};
use serde_json::{json, Value};

use super::edges::with_fake;
use super::pull_requests::Squashed;
use crate::support::*;

/// Where the sandbox's suite runs are kept: the default place.
pub fn kept_in(s: &Sandbox) -> PathBuf {
    s.base().join("home/.local/share/llmlint-test/history")
}

/// Hold `document` to the schema of `name`.
fn check(name: DocumentName, document: &Value) {
    let schema = llmlint_test::schema(SchemaTarget::Document(name));
    if let Err(error) = jsonschema::validate(&schema, document) {
        panic!(
            "{}: {error} at {}: {document:#}",
            name.as_str(),
            error.instance_path()
        );
    }
}

/// `history <args>`'s document, held to its schema.
pub fn ask(s: &Sandbox, args: &[&str]) -> Value {
    let mut command = s.cmd(&["history"]);
    let out = command.args(args).args(["--format", "json"]);
    let out = out.output().unwrap();
    assert_eq!(code(&out), 0, "{args:?}: {}", stderr(&out));
    let document = parse(&out);
    let name = match args[0] {
        "suites" => DocumentName::TestSuites,
        "suite" => DocumentName::TestSuite,
        "cases" => DocumentName::TestCases,
        "case" => DocumentName::TestCase,
        "evaluations" => DocumentName::TestEvaluations,
        "usage" => DocumentName::TestUsage,
        "prune" => DocumentName::TestPrune,
        "refresh" => DocumentName::TestRefresh,
        _ => DocumentName::TestLint,
    };
    check(name, &document);
    document
}

/// `history <args>` as a person reads it.
pub fn read(s: &Sandbox, args: &[&str]) -> String {
    let out = s.cmd(&["history"]).args(args).output().unwrap();
    assert_eq!(code(&out), 0, "{args:?}: {}", stderr(&out));
    String::from_utf8(out.stdout).unwrap()
}

/// The error `history <args>` ends in.
pub fn refused(s: &Sandbox, args: &[&str]) -> String {
    let out = s.cmd(&["history"]).args(args).output().unwrap();
    assert_eq!(code(&out), 2, "{args:?}: {out:?}");
    stderr(&out)
}

/// Run the suite in the sandbox's repository, and return its report.
pub fn suite(s: &Sandbox, args: &[&str]) -> Value {
    let mut command = s.cmd(&["run"]);
    let out = command.args(args).args(["--format", "json"]);
    let out = out.output().unwrap();
    assert!(!stderr(&out).contains("warning:"), "{}", stderr(&out));
    parse(&out)
}

pub fn id(report: &Value) -> String {
    let id = report["history_id"].as_str();
    id.unwrap_or_else(|| panic!("not kept: {report:#}"))
        .to_string()
}

pub fn rows(document: &Value, list: &str) -> Vec<Value> {
    document[list].as_array().unwrap().clone()
}

pub fn texts(rows: &[Value], member: &str) -> Vec<String> {
    let text = |row: &Value| row[member].as_str().unwrap().to_string();
    rows.iter().map(text).collect()
}

/// The built llmlint in `dir`, with `args`.
fn llmlint(s: &Sandbox, dir: &Path, args: &[&str]) -> Value {
    let mut command = Command::new(built("llmlint"));
    s.wire(&mut command);
    let out = command.args(args).current_dir(dir).output().unwrap();
    parse(&out)
}

/// A repository whose `origin` is `github.com/acme/<name>`, with a rule of its own
/// and two of a plugin's, and two commits that each change `src/a.rs`.
pub fn shop(name: &str) -> (Sandbox, String, String) {
    let s = Sandbox::new();
    s.write(
        "llmlint.yml",
        "version: 1\nfiles:\n  include: [\"src/**\"]\nplugins: [./rules/shared.yml]\nrules:\n  \
         - { name: small, description: \"Functions are small.\" }\n  \
         - { name: errors_say, override: true, rationale: true }\n",
    )
    .write(
        "rules/shared.yml",
        "version: \"2.1\"\nrules:\n  - { name: errors_say, description: \"Errors say what to \
         do.\" }\n  - { name: docs_hold, description: \"Docs hold.\", relevance: \"docs change\" }\n",
    )
    .write("src/a.rs", "fn a() {}\n");
    s.commit("Begin the shop");
    s.write("src/a.rs", "fn a() {}\nfn add_b() {}\n");
    let first = s.commit("Add b");
    s.write("src/a.rs", "fn a() {}\nfn add_b() {}\nfn add_c() {}\n");
    let second = s.commit("Add c");
    let origin = format!("https://github.com/acme/{name}.git");
    s.git(&["remote", "add", "origin", &origin]);
    s.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    s.verdicts(
        r#"{"small": {"holds": false, "rationale": "add_b does two things.",
                      "violations": [{"file": "src/a.rs", "line": 2, "message": "Split it."}]},
            "errors_say": {"holds": true, "rationale": "No error is raised."},
            "docs_hold": {"relevant": false, "holds": true, "rationale": "No docs change."}}"#,
    );
    (s, first, second)
}

/// Two cases of [`shop`]: `split`, which llmlint fails as expected, and `lenient`,
/// which it fails and should not.
pub fn two_cases(s: &Sandbox, first: &str, second: &str) {
    s.cases(&format!(
        "{}{}",
        case_yaml(
            s,
            "split",
            first,
            "    expect:\n      - { rule: small, result: fail }\n"
        ),
        case_yaml(
            s,
            "lenient",
            second,
            "    expect:\n      - { rule: small, result: pass }\n"
        ),
    ));
}

const FIVE: &str = "    expect:\n      - { rule: small, result: fail }\n      \
     - { rule: small, at: { file: src/b.rs, range: \"1\" } }\n      \
     - { rule: shared, relevant: true }\n";

#[test]
fn every_way_a_case_ends_is_kept_with_the_facts_of_the_real_checkout() {
    let host = Squashed::new();
    let s = &host.s;
    let clone = host.clone("user", &[]);
    fs::create_dir_all(clone.join("rules")).unwrap();
    fs::write(
        clone.join("llmlint.yml"),
        "version: 1\nplugins: [./rules/shared.yml]\nrules:\n  \
         - { name: small, description: \"Functions are small.\" }\n",
    )
    .unwrap();
    fs::write(
        clone.join("rules/shared.yml"),
        "rules:\n  - { name: shared, description: \"Errors say why.\" }\n  \
         - { name: broken, description: \"Nobody can judge it.\" }\n",
    )
    .unwrap();
    git_in(&clone, &["config", "user.email", "e2e@example.com"]);
    git_in(&clone, &["config", "user.name", "e2e"]);
    fs::create_dir_all(clone.join("src")).unwrap();
    fs::write(
        clone.join("src/b.rs"),
        "fn b() { c(); d(); }\nfn e() {\n}\n",
    )
    .unwrap();
    git_in(&clone, &["add", "src/b.rs"]);
    git_in(&clone, &["commit", "-q", "-m", "Add b"]);
    let own = git_in(&clone, &["rev-parse", "HEAD"]);
    let base = git_in(&clone, &["rev-parse", "HEAD~1"]);
    let entry = |name: &str, expect: &str| {
        format!("  - name: {name}\n    commit: {own}\n    base: {base}\n{expect}")
    };
    host.write_cases(
        &clone,
        &[
            entry("passing", FIVE),
            entry(
                "failing",
                "    expect:\n      - { rule: small, result: pass }\n",
            ),
            entry(
                "refused",
                "    expect:\n      - { rule: gone, result: pass }\n",
            ),
            entry(
                "errored",
                "    expect:\n      - { rule: broken, result: pass }\n",
            ),
            case_yaml(
                s,
                "objected",
                &host.objected,
                "    pull_request: 7\n    expect:\n      - { rule: shared, result: pass }\n",
            ),
        ]
        .concat(),
    );
    s.verdicts(
        r#"{"small": {"holds": false, "rationale": "b calls two things.", "violations": [
              {"file": "src/b.rs", "line": 1, "message": "Split it."},
              {"file": "src/b.rs", "line": 2, "end_line": 3, "message": "And here."}]},
            "shared": {"holds": true, "rationale": "Each error says why."}}"#,
    );
    // Once the pull request's history is here nothing reaches for the host, and
    // `origin` can say where it really is.
    let (_, checked) = s.json_in(&clone, &["check", "objected"]);
    assert_eq!(checked["ok"], true, "{checked:#}");
    git_in(&clone, &["config", "--unset", "include.path"]);
    let broken = [
        ("LLMLINT_MOCK_FAIL_SCHEMA", "1"),
        ("LLMLINT_MOCK_ONLY_FOR", "broken"),
        ("ONEHARNESS_HISTORY_LABELS", "team=shop, no label,stage=ci"),
    ];

    // llmlint's own history, where it keeps it when nobody says otherwise.
    let its_own = s.base().join("home/.local/share/llmlint/history");
    let mut lint = Command::new(built("llmlint"));
    s.wire(&mut lint);
    lint.args(["lint", "src/b.rs"]).current_dir(&clone);
    lint.env_remove("LLMLINT_HISTORY_DIR").output().unwrap();
    let before = tree_state(&its_own);
    assert!(!before.is_empty(), "a real lint is recorded");

    let mut run = s.cmd_in(&clone, &["run", "--format", "json"]);
    let out = run
        .env_remove("LLMLINT_HISTORY_DIR")
        .envs(broken)
        .output()
        .unwrap();
    assert_eq!(code(&out), 1, "{}", stderr(&out));
    let report = parse(&out);
    assert_eq!(tree_state(&its_own), before, "no test is in llmlint's own");

    let rules = llmlint(s, &clone, &["rules", "--all", "--format", "json"]);
    let real = |name: &str| -> Value {
        let mut known = rules["rules"].as_array().unwrap().iter();
        known.find(|rule| rule["name"] == name).unwrap().clone()
    };
    assert_ne!(
        real("small")["source"]["id"],
        real("shared")["source"]["id"]
    );
    let page = |commit: &str| format!("https://github.com/acme/widgets/commit/{commit}");

    let suite = ask(s, &["suite", &id(&report)]);
    assert_eq!(suite["repository"], "github.com/acme/widgets");
    let directory = dunce::canonicalize(&clone).unwrap();
    assert_eq!(suite["directory"], directory.to_str().unwrap());
    assert_eq!(
        suite["harness_labels"],
        json!({"team": "shop", "stage": "ci"})
    );
    assert_eq!(
        (&suite["case_count"], &suite["passed_count"]),
        (&json!(5), &json!(2))
    );

    for (name, status, commit, number, reason) in [
        ("passing", "passed", &own, Value::Null, None),
        ("failing", "failed", &own, Value::Null, None),
        (
            "refused",
            "refused",
            &own,
            Value::Null,
            Some("/refusal/message"),
        ),
        ("errored", "errored", &own, Value::Null, Some("/error")),
        ("objected", "passed", &host.objected, json!(7), None),
    ] {
        let kept = ask(s, &["case", name]);
        let run = &kept["runs"][0];
        assert_eq!(*run, {
            let mut run = case(&suite, name).clone();
            run["suite"] = suite["id"].clone();
            run["timestamp"] = suite["started"].clone();
            run
        });
        for facts in [&kept, run] {
            assert_eq!(facts["status"], status, "{name}: {kept:#}");
            assert_eq!(facts["passed"], status == "passed", "{name}");
            assert_eq!(facts["commit"], commit.as_str(), "{name}");
            assert_eq!(facts["url"], page(commit), "{name}");
            assert_eq!(facts["pull_request"], number, "{name}");
        }
        let said = reason.map(|at| case(&report, name).pointer(at).unwrap().clone());
        assert_eq!(run["reason"], said.unwrap_or(Value::Null), "{name}");
        assert_eq!(run["lint_run"].is_string(), name != "refused", "{name}");
        for expectation in rows(run, "expectations") {
            let rule = &expectation["rule"];
            if rule["name"] == "gone" {
                assert_eq!((&rule["id"], &rule["source"]), (&Value::Null, &Value::Null));
                continue;
            }
            let real = real(rule["name"].as_str().unwrap());
            assert_eq!(rule["id"], real["id"], "{name}");
            assert_eq!(rule["source"]["path"], real["source"]["path"], "{name}");
        }
    }

    let passing = case(&suite, "passing");
    let [result, at, relevant] = &rows(passing, "expectations")[..] else {
        panic!("three expectations: {passing:#}")
    };
    assert_eq!(
        (&result["kind"], &result["expected"]),
        (&json!("result"), &json!("fail"))
    );
    assert_eq!(
        (&result["met"], &result["actual"]),
        (&json!(true), &json!("fail"))
    );
    assert_eq!(result["rationale"], "b calls two things.");
    assert_eq!(result["violations"][0]["message"], "Split it.");
    assert_eq!(
        (&relevant["kind"], &relevant["met"]),
        (&json!("relevant"), &json!(true))
    );
    assert_eq!(at["expected"]["text"], "fn b() { c(); d(); }");
    // Every place llmlint named, the one that met it and the one that did not.
    let cited: Vec<(String, Value)> = rows(at, "cited")
        .iter()
        .map(|place| {
            (
                place["path"].as_str().unwrap().into(),
                place["text"].clone(),
            )
        })
        .collect();
    assert_eq!(
        cited,
        [
            ("src/b.rs".to_string(), json!("fn b() { c(); d(); }")),
            ("src/b.rs".to_string(), json!("fn e() {\n}")),
        ]
    );
    let failing = &case(&suite, "failing")["expectations"][0];
    assert_eq!(
        (&failing["met"], &failing["actual"]),
        (&json!(false), &json!("fail"))
    );
    assert!(failing["reason"]
        .as_str()
        .unwrap()
        .contains("but it failed"));
    let errored = &case(&suite, "errored")["expectations"][0];
    assert_eq!(
        (&errored["met"], &errored["actual"]),
        (&Value::Null, &json!("errored"))
    );

    // And as a person reads it, each with what explains it.
    let suite_id = id(&report);
    let text = read(s, &["suite", &suite_id]);
    for says in [
        "github.com/acme/widgets\n",
        "harness labels: stage=ci, team=shop",
        "2 of 5 as expected",
        "ok small: at src/b.rs:1 (llmlint: fail)\n      | fn b() { c(); d(); }\n",
        "llmlint named src/b.rs:2-3",
        "ok shared: relevant true (llmlint: pass)",
        "NOT MET small: result pass (llmlint: fail)",
        "undecided gone: result pass\n  no lint run",
        "undecided broken: result pass (llmlint: errored)",
        "pull request #7\n",
        "conversation 0 not recorded",
    ] {
        assert!(text.contains(says), "{says:?} in {text}");
    }
    let judged = read(s, &["run", &suite_id, "passing"]);
    let small = real("small")["id"].as_str().unwrap().to_string();
    for says in [
        &format!("fail  {small}"),
        "src/b.rs:2-3: And here.",
        "conversation 0",
    ] {
        assert!(judged.contains(says), "{says:?} in {judged}");
    }
    let failed = read(s, &["run", &suite_id, "errored"]);
    assert!(failed.contains("\nerror: "), "{failed}");
    let unasked = read(s, &["run", &suite_id, "refused"]);
    assert!(unasked.contains("llmlint never ran for it."), "{unasked}");
    let told = read(s, &["case", "failing"]);
    assert!(told.starts_with("failing  failed !\n"), "{told}");
    assert!(
        told.contains(&format!("expects something of {small}")),
        "{told}"
    );

    // Those whose newest run was not as expected come first.
    let listed = rows(&ask(s, &["cases"]), "rows");
    let passed: Vec<&Value> = listed.iter().map(|row| &row["passed"]).collect();
    assert_eq!(passed, [false, false, false, true, true]);
}

#[test]
fn each_suite_run_opens_by_its_reports_id_and_holds_the_cases_it_ran_and_no_others() {
    let (s, first, second) = shop("shop");
    s.cases(&format!(
        "{}{}{}",
        case_yaml(
            &s,
            "split",
            &first,
            "    expect:\n      - { rule: small, result: fail }\n"
        ),
        case_yaml(
            &s,
            "lenient",
            &second,
            "    expect:\n      - { rule: small, result: pass }\n"
        ),
        case_yaml(
            &s,
            "early",
            &second,
            "    expect:\n      - { rule: gone, result: pass }\n"
        ),
    ));
    let one = suite(&s, &["split", "early"]);
    let other = suite(&s, &["split", "lenient"]);
    assert_ne!(id(&one), id(&other));
    for (report, names) in [(&one, ["split", "early"]), (&other, ["split", "lenient"])] {
        let kept = ask(&s, &["suite", &id(report)]);
        assert_eq!(texts(&rows(&kept, "cases"), "name"), names);
        assert_eq!(kept["case_count"], 2);
    }
    assert_eq!(
        texts(&rows(&ask(&s, &["suites"]), "rows"), "id"),
        [id(&other), id(&one)]
    );
    let human = s.cmd(&["run", "split"]).output().unwrap();
    let human = String::from_utf8(human.stdout).unwrap();
    let newest = &ask(&s, &["suites"])["rows"][0]["id"];
    assert!(
        human.contains(&format!("history_id {}", newest.as_str().unwrap())),
        "{human}"
    );

    // The reason is the report's own words, wherever the case is read.
    let said = &case(&one, "early")["refusal"]["message"];
    let kept = ask(&s, &["suite", &id(&one)]);
    let early = case(&kept, "early");
    assert_eq!((&early["reason"], &early["lint_run"]), (said, &Value::Null));
    assert_eq!(&ask(&s, &["case", "early"])["runs"][0]["reason"], said);
    assert_eq!(case(&kept, "split")["reason"], Value::Null);
    for text in [
        read(&s, &["suite", &id(&one)]),
        read(&s, &["case", "early"]),
    ] {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let at = lines
            .iter()
            .position(|l| l.starts_with("refused ! ("))
            .unwrap();
        assert_eq!(lines[at + 1], said.as_str().unwrap(), "{text}");
    }
    let unasked = ask(&s, &["run", &id(&one), "early"]);
    assert_eq!(
        (&unasked["unavailable"], &unasked["run"]),
        (&json!("no-lint-run"), &Value::Null)
    );

    let line = read(&s, &["suites"]);
    assert!(line.contains("1 of 2 as expected"), "{line}");
    let first_page = read(&s, &["suites", "--limit", "1"]);
    assert!(first_page.contains("1 of 3 shown"), "{first_page}");
    let table = read(&s, &["cases"]);
    let row = table
        .lines()
        .find(|line| line.starts_with("split "))
        .unwrap();
    assert!(
        row.contains("passed") && row.contains(" ... "),
        "three runs as expected: {row}"
    );
    for (args, says) in [
        (
            vec!["suites", "--search", "no-such"],
            "No suite runs match.",
        ),
        (vec!["cases", "--search", "no-such"], "No cases match."),
        (
            vec!["case", "split", "--until", "2000-01-01"],
            "No run matches; it last ran",
        ),
        (
            vec!["evaluations", "--rule", "small", "--until", "2000-01-01"],
            "no evaluations",
        ),
    ] {
        let text = read(&s, &args);
        assert!(text.contains(says), "{args:?}: {text}");
    }
    for (args, says) in [
        (vec!["suite", "nope"], "no suite run \"nope\" is kept"),
        (vec!["case", "nope"], "no case \"nope\" was ever run"),
        (
            vec!["suites", "--cursor", "nope"],
            "is no cursor of this list",
        ),
        (vec!["evaluations", "--rule", "nope"], "of a rule `nope`"),
        (vec!["run", "--session", "nope"], "session \"nope\""),
    ] {
        let error = refused(&s, &args);
        assert!(error.contains(says), "{args:?}: {error}");
    }
    let error = refused(&s, &["diff", &id(&one), "lenient"]);
    assert!(error.contains("ran no case \"lenient\""), "{error}");

    // A rule a case names and no config declares was never judged.
    let gone = ask(&s, &["evaluations", "--rule", "gone"]);
    assert_eq!(
        (&gone["rule"]["name"], &gone["rule"]["id"], &gone["total"]),
        (&json!("gone"), &Value::Null, &json!(0))
    );
}

#[test]
fn before_anything_is_kept_every_question_has_an_answer_and_nothing_is_created() {
    let s = Sandbox::new();
    for (question, list) in [
        ("suites", "rows"),
        ("cases", "rows"),
        ("usage", "repositories"),
    ] {
        assert_eq!(rows(&ask(&s, &[question]), list), Vec::<Value>::new());
        assert!(!read(&s, &[question]).is_empty(), "{question}");
    }
    let pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
    assert_eq!(
        (&pruned["suites"], &pruned["runs"], &pruned["bytes"]),
        (&json!(0), &json!(0), &json!(0))
    );
    assert!(!kept_in(&s).exists());
}

/// Only what reads a lint run needs an llmlint, and says so where there is none.
#[test]
fn with_no_llmlint_installed_what_llmlint_test_kept_is_answered() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let kept = id(&suite(&s, &[]));
    let without = |args: &[&str]| {
        let mut command = s.cmd(&["history"]);
        let absent = s.base().join("no-llmlint");
        let command = command.args(args).args(["--format", "json"]);
        let out = command.env("LLMLINT_TEST_LLMLINT__BIN", absent).output();
        out.unwrap()
    };
    let questions: [&[&str]; 6] = [
        &["suites"],
        &["suite", &kept],
        &["cases"],
        &["case", "split"],
        &["evaluations", "--rule", "small"],
        &["usage"],
    ];
    for args in questions {
        assert_eq!(parse(&without(args)), ask(&s, args), "{args:?}");
    }
    let out = without(&["run", &kept, "split"]);
    assert_eq!((code(&out), out.stdout.len()), (2, 0), "{out:?}");
    assert!(stderr(&out).contains("no-llmlint"), "{out:?}");
}

#[test]
fn a_rules_evaluations_are_every_time_a_test_judged_it_and_no_other() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let one = suite(&s, &["split", "--all-rules"]);
    let shared = s.root().join("rules/shared.yml");
    let reworded = fs::read_to_string(&shared).unwrap();
    fs::write(&shared, reworded.replace("what to do", "what to do next")).unwrap();
    let two = suite(&s, &["--all-rules"]);
    // One that judges only what is expected judges no other rule.
    suite(&s, &["split"]);

    let shared_id = "github.com/acme/shop/rules/shared.yml#errors_say";
    let by_name = ask(&s, &["evaluations", "--rule", "errors_say"]);
    assert_eq!(by_name, ask(&s, &["evaluations", "--rule", shared_id]));
    assert_eq!(by_name["rule"]["id"], shared_id);
    let judged: Vec<(Value, Value, Value)> = rows(&by_name, "evaluations")
        .iter()
        .map(|e| (e["suite"].clone(), e["case"].clone(), e["commit"].clone()))
        .collect();
    let of =
        |report: &Value, name: &str, commit: &str| (json!(id(report)), json!(name), json!(commit));
    assert_eq!(
        judged,
        [
            of(&two, "lenient", &second),
            of(&two, "split", &first),
            of(&one, "split", &first)
        ]
    );
    assert_eq!(by_name["counts"]["pass"], 3);
    let [newest, .., oldest] = &rows(&by_name, "evaluations")[..] else {
        panic!("three")
    };
    let started = &ask(&s, &["suite", &id(&two)])["started"];
    assert_eq!(&newest["timestamp"], started);
    assert_eq!(
        (&newest["outcome"], &newest["files"]),
        (&json!("pass"), &json!(["src/a.rs"]))
    );
    assert_eq!(newest["rationale"], "No error is raised.");
    let versions = rows(&by_name, "versions");
    assert_eq!(
        texts(&versions, "description"),
        ["Errors say what to do next.", "Errors say what to do."]
    );
    assert_eq!(newest["definition_digest"], versions[0]["digest"]);
    assert_eq!(oldest["definition_digest"], versions[1]["digest"]);

    // Judged as not relevant, and expected by no case.
    let unexpected = ask(&s, &["evaluations", "--rule", "docs_hold"]);
    assert_eq!(unexpected["counts"]["not_relevant"], 3);
    let expected = ask(&s, &["evaluations", "--rule", "small"]);
    assert_eq!(
        (&expected["total"], &expected["counts"]["fail"]),
        (&json!(4), &json!(4))
    );
    assert_eq!(expected["evaluations"][0]["violations"][0]["line"], 2);
    let text = read(&s, &["evaluations", "--rule", "errors_say"]);
    assert!(
        text.contains("3 passed") && text.contains("Errors say what to do next."),
        "{text}"
    );
}

#[test]
fn without_the_lint_runs_only_the_questions_that_read_them_are_unavailable() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let suite_id = id(&suite(&s, &[]));
    let lists: [&[&str]; 5] = [
        &["suites"],
        &["suite", &suite_id],
        &["cases"],
        &["case", "split"],
        &["evaluations", "--rule", "small"],
    ];
    let of_lint: [&[&str]; 3] = [
        &["run", &suite_id, "split"],
        &["diff", &suite_id, "split"],
        &["conversation", &suite_id, "split", "0"],
    ];
    let before: Vec<Value> = lists.iter().map(|args| ask(&s, args)).collect();
    for args in of_lint {
        assert_eq!(ask(&s, args)["unavailable"], Value::Null, "{args:?}");
    }
    let error = refused(&s, &["conversation", &suite_id, "split", "7"]);
    assert!(error.contains("numbered from 0 to 0"), "{error}");

    let wrote = &before[1]["llmlint_version"];
    let kept = tree_state(&kept_in(&s));
    for args in of_lint {
        let args = [&["history"], args, &["--format", "json"]].concat();
        let answer = parse(&with_fake(&s, "older", &args));
        assert_eq!(answer["unavailable"], "older-llmlint", "{args:?}");
        assert_eq!(&answer["needs"], wrote, "{args:?}");
        check(DocumentName::TestLint, &answer);
        let text = with_fake(&s, "older", &args[..args.len() - 2]).stdout;
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains(wrote.as_str().unwrap()), "{text}");
    }
    assert_eq!(
        tree_state(&kept_in(&s)),
        kept,
        "an older llmlint changes nothing"
    );

    // One lint run gone by llmlint's own hand, then all of them by a person's.
    let split = &case(&before[1], "split")["lint_run"];
    let lint = kept_in(&s).join("lint");
    let gone = ["history", "prune", "--yes", "--format", "json", "--dir"];
    let dir = lint.to_str().unwrap();
    let pruned = llmlint(
        &s,
        s.base(),
        &[&gone[..], &[dir, "--run", split.as_str().unwrap()]].concat(),
    );
    assert_eq!(pruned["runs"], 1);
    let missing = |s: &Sandbox| {
        for args in of_lint {
            assert_eq!(ask(s, args)["unavailable"], "missing", "{args:?}");
            assert!(read(s, args).contains("Its lint run is gone."), "{args:?}");
        }
    };
    missing(&s);
    assert_eq!(
        ask(&s, &["run", &suite_id, "lenient"])["unavailable"],
        Value::Null
    );
    fs::remove_dir_all(&lint).unwrap();
    let kept = tree_state(&kept_in(&s));
    missing(&s);
    let after: Vec<Value> = lists.iter().map(|args| ask(&s, args)).collect();
    assert_eq!(after, before);
    assert_eq!(tree_state(&kept_in(&s)), kept, "asking changes nothing");
    assert_eq!(ask(&s, &["usage"])["lint_bytes"], 0);
    let pruned = ask(&s, &["prune", "--suite", &suite_id, "--yes"]);
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(1), &json!(0)));
}

/// The directory a `test-usage` names, as a path: Windows spells one more than one way.
pub fn directory_of(usage: &Value) -> PathBuf {
    PathBuf::from(usage["directory"].as_str().unwrap())
}

/// The bytes of every file under `dir`.
pub fn size_of(dir: &Path) -> u64 {
    tree_state(dir)
        .values()
        .map(|entry| match entry {
            Entry::File(bytes) => bytes.len() as u64,
            _ => 0,
        })
        .sum()
}

#[test]
fn usage_is_the_bytes_on_disk_and_each_repositorys_share_of_them() {
    let (s, first, second) = shop("one");
    two_cases(&s, &first, &second);
    let mut suites = Vec::new();
    for (origin, runs) in [("one", 1), ("two", 2), ("three", 1)] {
        let origin = format!("https://github.com/acme/{origin}.git");
        s.git(&["remote", "set-url", "origin", &origin]);
        for _ in 0..runs {
            suites.push(id(&suite(&s, &["--all-rules"])));
        }
    }
    let usage = |s: &Sandbox| -> Value {
        let usage = ask(s, &["usage"]);
        let kept = kept_in(s);
        assert_eq!(usage["bytes"], size_of(&kept));
        assert_eq!(usage["lint_bytes"], size_of(&kept.join("lint")));
        let shares = rows(&usage, "repositories");
        let sum: u64 = shares.iter().map(|r| r["bytes"].as_u64().unwrap()).sum();
        assert_eq!(usage["bytes"], sum, "the shares are the whole: {usage:#}");
        let sdk = s.with_wired_env(&[], || History::open(&[]).unwrap().usage().unwrap());
        assert_eq!(json!(sdk), usage);
        usage
    };
    let before = usage(&s);
    let suites_of = |usage: &Value| -> BTreeMap<String, u64> {
        let each = rows(usage, "repositories");
        let each = each.iter().map(|r| {
            let name = r["repository"].as_str().unwrap().to_string();
            (name, r["suites"].as_u64().unwrap())
        });
        each.collect()
    };
    let named = |name: &str| format!("github.com/acme/{name}");
    assert_eq!(
        suites_of(&before),
        BTreeMap::from([(named("one"), 1), (named("two"), 2), (named("three"), 1)])
    );
    assert_eq!(directory_of(&before), kept_in(&s));

    let pruned = ask(&s, &["prune", "--suite", &suites[1], &suites[3], "--yes"]);
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(2), &json!(4)));
    let after = usage(&s);
    let fell = |member: &str| before[member].as_u64().unwrap() - after[member].as_u64().unwrap();
    assert_eq!(fell("bytes"), pruned["bytes"].as_u64().unwrap());
    assert_eq!(fell("suites"), 2);
    assert_eq!(
        suites_of(&after),
        BTreeMap::from([(named("one"), 1), (named("two"), 1)])
    );
    let text = read(&s, &["usage"]);
    assert!(
        text.contains("2 suite runs") && text.contains(&named("one")),
        "{text}"
    );
}

/// A made-up suite run of `repository`, begun at `started`, whose cases and how each
/// ended are `cases`; rule `small` judged each one.
pub fn made_up(repository: &str, started: &str, serial: usize, cases: &[(&str, bool)]) -> MadeUp {
    let commit = format!("{serial:040x}");
    let rule = json!({
        "id": format!("{repository}/llmlint.yml#small"), "name": "small",
        "source": null, "url": null,
    });
    let digest = "a".repeat(64);
    let suite = format!("{}-{serial:04}", started.replace(['-', ':'], ""));
    let of_case = |(name, passed): &(&str, bool)| {
        json!({
            "name": name, "subject": format!("Change {serial}"), "commit": commit, "base": null,
            "pull_request": null, "url": null, "status": if *passed { "passed" } else { "failed" },
            "reason": null, "passed": passed, "seconds": 1.0, "lint_run": null,
            "conversations": [], "expectations": [{
                "rule": rule, "kind": "result", "expected": "fail", "met": passed,
                "actual": "fail", "rationale": null, "violations": [], "reason": null, "cited": [],
            }],
        })
    };
    let document = json!({
        "schema_version": 1, "id": suite, "started": started, "finished": null,
        "repository": repository, "directory": "/srv/example/shop", "tool_version": "0.3.0",
        "llmlint_version": null, "harness_labels": {"turn": serial.to_string()},
        "case_count": cases.len(),
        "passed_count": cases.iter().filter(|c| c.1).count(), "discovered_by": "local",
        "cases": cases.iter().map(of_case).collect::<Vec<_>>(),
    });
    let evaluations = cases.iter().map(|(name, _)| {
        let evaluation = json!({
            "rule": rule, "suite": suite, "case": name, "timestamp": started,
            "repository": repository, "commit": commit, "url": null, "files": ["src/a.rs"],
            "outcome": "fail", "rationale": format!("Reason {serial}."), "violations": [],
            "definition_digest": digest,
        });
        serde_json::from_value(evaluation).unwrap()
    });
    MadeUp {
        evaluations: evaluations.collect(),
        wordings: serde_json::from_value(
            json!([{"rule": rule, "digest": digest, "description": "Small."}]),
        )
        .unwrap(),
        suite: serde_json::from_value(document).unwrap(),
    }
}

pub struct MadeUp {
    pub suite: TestSuite,
    pub evaluations: Vec<RuleEvaluation>,
    pub wordings: Vec<Wording>,
}

/// Every row of a list, page after page, by the command line and by `sdk` alike: each
/// page must be the same document from both. Each follows its own cursor, which holds
/// the moment its first page was asked where that says what the list covers.
fn all_pages(
    s: &Sandbox,
    args: &[&str],
    list: &str,
    sdk: impl Fn(&History, Page) -> Value,
) -> Vec<Value> {
    let mut found = Vec::new();
    let mut cursors: Option<[String; 2]> = None;
    loop {
        let mut asked = args.to_vec();
        asked.extend(["--limit", "3"]);
        if let Some([cli, _]) = &cursors {
            asked.extend(["--cursor", cli]);
        }
        let mut page = ask(s, &asked);
        let same = Page {
            cursor: cursors.clone().map(|[_, sdk]| sdk.try_into().unwrap()),
            limit: "3".parse().ok(),
        };
        let mut given = s.with_wired_env(&[], || sdk(&History::open(&[]).unwrap(), same));
        let next = [&mut page, &mut given].map(|document| document["next_cursor"].take());
        assert_eq!(given, page, "{asked:?}");
        let rows = rows(&page, list);
        assert!(rows.len() <= 3);
        found.extend(rows);
        assert!(found.len() as u64 <= page["total"].as_u64().unwrap());
        cursors = match next {
            [Value::String(cli), Value::String(sdk)] => Some([cli, sdk]),
            next => {
                assert_eq!(next, [Value::Null, Value::Null], "both end together");
                assert_eq!(page["total"], found.len(), "{args:?}");
                return found;
            }
        }
    }
}

#[test]
fn following_the_cursor_gives_every_row_once_and_each_filter_the_expected_ones() {
    let s = Sandbox::new();
    let (shop, web) = ("github.com/acme/shop", "github.com/acme/web");
    let now = std::time::SystemTime::now();
    let days_ago = |days: u64| -> String {
        // The binary's own clock and calendar: the day a suite run of now begins.
        let date = now - std::time::Duration::from_secs(days * 86_400);
        let secs = date
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        moment(secs)
    };
    let made: Vec<MadeUp> = [
        (shop, 400, vec![("retired", false)]),
        (shop, 120, vec![("split", true), ("lenient", false)]),
        (web, 40, vec![("split", true)]),
        (shop, 30, vec![("split", true), ("lenient", false)]),
        (shop, 30, vec![("split", false), ("lenient", true)]),
        (web, 20, vec![("split", false), ("menu", true)]),
        (shop, 10, vec![("split", true), ("lenient", true)]),
        (shop, 5, vec![("split", true)]),
    ]
    .iter()
    .enumerate()
    .map(|(serial, (repository, days, cases))| made_up(repository, &days_ago(*days), serial, cases))
    .collect();
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        for one in &made {
            history
                .record(&one.suite, &one.evaluations, &one.wordings)
                .unwrap();
        }
    });
    let ids = |from: usize| -> Vec<String> {
        let ids = made[from..].iter().rev();
        ids.map(|one| one.suite.row.id.as_str().to_string())
            .collect()
    };
    let every = ["--since", "2000-01-01"];
    let since = Some("2000-01-01".parse().unwrap());

    let suites = |args: &[&str], query: SuitesQuery| -> Vec<String> {
        let args = [&["suites"], args].concat();
        let found = all_pages(&s, &args, "rows", |history, page| {
            let query = SuitesQuery {
                page,
                ..query.clone()
            };
            json!(history.suites(&query).unwrap())
        });
        texts(&found, "id")
    };
    assert_eq!(
        suites(&[], SuitesQuery::default()),
        ids(2),
        "the last 90 days"
    );
    let mut all = SuitesQuery::default();
    all.dates.since = since.clone();
    assert_eq!(suites(&every, all.clone()), ids(0));
    let only = |keep: &[usize]| -> Vec<String> {
        let ids = keep
            .iter()
            .map(|n| made[*n].suite.row.id.as_str().to_string());
        ids.collect()
    };
    let filtered = |change: &dyn Fn(&mut SuitesQuery)| {
        let mut query = all.clone();
        change(&mut query);
        query
    };
    for (args, query, expected) in [
        (
            vec!["--repository", web],
            filtered(&|q| q.repositories.repository = vec![web.parse().unwrap()]),
            only(&[5, 2]),
        ),
        (
            vec!["--as-expected", "yes"],
            filtered(&|q| q.ended.as_expected = Some(AsExpected::Yes)),
            only(&[7, 6, 2]),
        ),
        (
            vec![
                "--rule",
                "github.com/acme/web/llmlint.yml#small",
                "--status",
                "failed",
            ],
            filtered(&|q| {
                q.rule = vec!["github.com/acme/web/llmlint.yml#small".parse().unwrap()];
                q.ended.status = vec!["failed".to_string().try_into().unwrap()];
            }),
            only(&[5]),
        ),
        (
            vec!["--search", "MENU"],
            filtered(&|q| q.search = Some("MENU".into())),
            only(&[5]),
        ),
    ] {
        assert_eq!(
            suites(&[&every[..], &args].concat(), query),
            expected,
            "{args:?}"
        );
    }
    for (sort, query, expected) in [
        ("oldest", SuiteSort::Oldest, only(&[0, 1, 2, 3, 4, 5, 6, 7])),
        (
            "unexpected",
            SuiteSort::Unexpected,
            only(&[5, 4, 3, 1, 0, 7, 6, 2]),
        ),
    ] {
        let args = [&every[..], &["--sort", sort]].concat();
        assert_eq!(
            suites(&args, filtered(&|q| q.sort = query)),
            expected,
            "{sort}"
        );
    }
    let day = |days| days_ago(days)[..10].to_string();
    let (from, to) = (day(40), day(20));
    let mut between = SuitesQuery::default();
    between.dates.since = Some(from.parse().unwrap());
    between.dates.until = Some(to.parse().unwrap());
    let args = ["--since", &from, "--until", &to];
    assert_eq!(
        suites(&args, between),
        only(&[5, 4, 3, 2]),
        "both days whole"
    );

    // Every case ever run, whatever its age.
    let cases = |args: &[&str], query: CasesQuery| -> Vec<(Value, Value)> {
        let args = [&["cases"], args].concat();
        let found = all_pages(&s, &args, "rows", |history, page| {
            let query = CasesQuery {
                page,
                ..query.clone()
            };
            json!(history.cases(&query).unwrap())
        });
        let key = |row: &Value| (row["repository"].clone(), row["name"].clone());
        found.iter().map(key).collect()
    };
    let named = |rows: &[(&str, &str)]| -> Vec<(Value, Value)> {
        rows.iter().map(|(r, n)| (json!(r), json!(n))).collect()
    };
    let unexpected_first = [
        (web, "split"),
        (shop, "retired"),
        (shop, "split"),
        (shop, "lenient"),
        (web, "menu"),
    ];
    assert_eq!(cases(&[], CasesQuery::default()), named(&unexpected_first));
    let by_name = CasesQuery {
        sort: CaseSort::Name,
        ..CasesQuery::default()
    };
    assert_eq!(
        cases(&["--sort", "name"], by_name),
        named(&[
            (shop, "lenient"),
            (web, "menu"),
            (shop, "retired"),
            (shop, "split"),
            (web, "split")
        ])
    );
    let newest_first = [
        (shop, "split"),
        (shop, "lenient"),
        (web, "menu"),
        (web, "split"),
        (shop, "retired"),
    ];
    let sorted = |sort| CasesQuery {
        sort,
        ..CasesQuery::default()
    };
    let newest = cases(&["--sort", "newest"], sorted(CaseSort::Newest));
    assert_eq!(newest, named(&newest_first));
    let oldest = cases(&["--sort", "oldest"], sorted(CaseSort::Oldest));
    assert_eq!(oldest.into_iter().rev().collect::<Vec<_>>(), newest);
    let mut failing = CasesQuery::default();
    failing.ended.as_expected = Some(AsExpected::No);
    assert_eq!(
        cases(&["--as-expected", "no"], failing),
        named(&unexpected_first[..2])
    );
    let mut recent = CasesQuery::default();
    recent.dates.since = Some(day(20).parse().unwrap());
    assert_eq!(
        cases(&["--since", &day(20)], recent),
        named(&[
            (web, "split"),
            (shop, "split"),
            (shop, "lenient"),
            (web, "menu")
        ])
    );

    let error = refused(&s, &["case", "split"]);
    assert!(error.contains(shop) && error.contains(web), "{error}");
    let args = [
        "case",
        "split",
        "--repository",
        shop,
        "--since",
        "2000-01-01",
    ];
    let runs = all_pages(&s, &args, "runs", |history, page| {
        let query = llmlint_test::history::query::CaseQuery {
            only: Default::default(),
            name: "split".try_into().unwrap(),
            repository: Some(shop.parse().unwrap()),
            ended: Default::default(),
            dates: all.dates.clone(),
            sort: Default::default(),
            page,
        };
        json!(history.case(&query).unwrap())
    });
    assert_eq!(texts(&runs, "suite"), only(&[7, 6, 4, 3, 1]));
    let oldest = ask(&s, &[&args[..], &["--sort", "oldest"]].concat());
    let first_seen = texts(&rows(&oldest, "runs"), "suite");
    assert_eq!(first_seen, only(&[1, 3, 4, 6, 7]));
    let row = ask(
        &s,
        &["case", "split", "--repository", shop, "--status", "failed"],
    );
    assert_eq!(
        (&row["total"], &row["status"]),
        (&json!(1), &json!("passed"))
    );
    let recent = rows(&row, "recent");
    assert_eq!(
        texts(&recent, "suite"),
        only(&[1, 3, 4, 6, 7]),
        "oldest first"
    );

    let small = format!("{shop}/llmlint.yml#small");
    let error = refused(&s, &["evaluations", "--rule", "small"]);
    assert!(error.contains(&small) && error.contains(web), "{error}");
    let evaluations = |args: &[&str], since: Option<&str>, search: Option<&str>| {
        let args = [&["evaluations", "--rule", &small], args].concat();
        let found = all_pages(&s, &args, "evaluations", |history, page| {
            let mut query = EvaluationsQuery {
                only: Default::default(),
                rule: small.parse().unwrap(),
                repositories: Default::default(),
                ended: Default::default(),
                search: search.map(String::from),
                dates: Default::default(),
                sort: Default::default(),
                page,
            };
            query.dates.since = since.map(|at| at.parse().unwrap());
            json!(history.evaluations(&query).unwrap())
        });
        let of: Vec<TestEvaluation> = serde_json::from_value(json!(found)).unwrap();
        let key = |e: &TestEvaluation| (e.suite.clone(), e.case.to_string());
        of.iter().map(key).collect::<Vec<_>>()
    };
    let expected = |from: usize| -> Vec<(SuiteId, String)> {
        let of_shop = made[from..].iter().rev();
        let of_shop = of_shop.filter(|m| m.suite.row.repository.as_ref().unwrap().as_str() == shop);
        of_shop
            .flat_map(|m| m.evaluations.iter().rev())
            .map(|e| (e.evaluation.suite.clone(), e.evaluation.case.to_string()))
            .collect()
    };
    assert_eq!(evaluations(&[], None, None), expected(2));
    let found = evaluations(&every, Some("2000-01-01"), None);
    assert_eq!(found, expected(0));
    assert_eq!(found.iter().collect::<BTreeSet<_>>().len(), found.len());
    let oldest = [
        "--rule",
        &small,
        "--sort",
        "oldest",
        "--since",
        "2000-01-01",
    ];
    let oldest = ask(&s, &[&["evaluations"], &oldest[..]].concat());
    let of_oldest = texts(&rows(&oldest, "evaluations"), "suite");
    let reversed = found.iter().rev().map(|(suite, _)| suite.as_str());
    assert!(reversed.eq(of_oldest.iter().map(String::as_str)));
    let search = ["--search", "reason 6"];
    assert_eq!(evaluations(&search, None, Some("reason 6")).len(), 2);
    assert!(made
        .iter()
        .any(|m| m.suite.cases[0].passed == CaseResult::NotAsExpected));
}

/// `secs` since 1970 as a UTC moment.
fn moment(secs: u64) -> String {
    let mut days = secs / 86_400;
    let mut year = 1970;
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let february = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let (h, m, s) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    let text = format!("{year:04}-{month:02}-{:02}T{h:02}:{m:02}:{s:02}Z", days + 1);
    Timestamp::try_from(text.clone()).unwrap();
    text
}

#[test]
fn nothing_is_kept_when_off_or_checked_and_a_place_that_cannot_be_written_only_warns() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let (_, report) = s.json(&["check"]);
    assert!(report.get("history_id").is_none(), "{report:#}");
    let kept = suite(&s, &["--set", "history.enabled=false"]);
    assert!(kept.get("history_id").is_none(), "{kept:#}");
    assert!(!kept_in(&s).exists());
    assert!(
        !s.base().join("history").exists(),
        "nor is it in llmlint's own"
    );

    // llmlint's own switch, and its own directory, are its own.
    let off = [
        ("LLMLINT_HISTORY_ENABLED", "false"),
        ("LLMLINT_NO_HISTORY", "1"),
    ];
    let out = s
        .cmd(&["run", "--format", "json"])
        .envs(off)
        .output()
        .unwrap();
    let on = parse(&out);
    assert_eq!(ask(&s, &["suite", &id(&on)])["case_count"], 2);
    assert!(!s.base().join("history").exists());
    // `--no-history` was every case's own flag once; it still does nothing.
    let args = r#"llmlint.args=["--no-history"]"#;
    assert_eq!(
        ask(&s, &["suite", &id(&suite(&s, &["--set", args]))])["case_count"],
        2
    );

    fs::write(s.base().join("a-file"), "").unwrap();
    let place = s.base().join("a-file/history");
    let place = place.to_str().unwrap();
    let out = s
        .cmd(&["run", "--format", "json"])
        .env("LLMLINT_TEST_HISTORY__DIR", place)
        .output()
        .unwrap();
    assert_eq!(code(&out), 1);
    let error = stderr(&out);
    assert!(
        error.contains("warning: this suite run is not kept") && error.contains("a-file"),
        "{error}"
    );
    let report = parse(&out);
    assert_eq!(without_timings(report.clone()), without_timings(on));
    assert!(report.get("history_id").is_none());

    // Nor does an llmlint that cannot keep or remove lint runs stop a suite.
    let out = with_fake(&s, "history-prune", &["run", "split"]);
    assert_eq!(code(&out), 0, "{out:?}");
    let error = stderr(&out);
    assert!(
        error.contains("is not kept") && error.contains("too old"),
        "{error}"
    );
}

/// The record is written last of all, when the lint runs are already there.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_written_at_the_end_warns_and_leaves_a_prune_the_rest() {
    use std::os::unix::fs::PermissionsExt;
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let whole = id(&suite(&s, &[]));
    let records = kept_in(&s).join("suites/records");
    let mode = |mode| fs::set_permissions(&records, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let out = s.cmd(&["run", "--format", "json"]).output().unwrap();
    mode(0o700);
    assert_eq!(code(&out), 1, "{out:?}");
    assert!(
        stderr(&out).contains("this suite run is not kept"),
        "{out:?}"
    );
    let report = parse(&out);
    assert_eq!(report["summary"]["passed"], 1);
    assert!(report.get("history_id").is_none());
    assert_eq!(ask(&s, &["suites"])["total"], 1);
    let pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(2), &json!(4)));
    let left = tree_state(&kept_in(&s)).into_keys();
    let left: Vec<PathBuf> = left
        .filter(|path| path.display().to_string().contains(&whole[..9]))
        .collect();
    assert_eq!(left, Vec::<PathBuf>::new());
}

#[test]
fn with_no_directory_set_it_is_in_the_platforms_data_directory() {
    let s = Sandbox::new();
    let local = s.base().join("local");
    let out = s
        .cmd(&["history", "usage", "--format", "json"])
        .env_remove("XDG_DATA_HOME")
        .env("LOCALAPPDATA", &local)
        .output()
        .unwrap();
    let expected = if cfg!(windows) {
        local.join("llmlint-test").join("data").join("history")
    } else {
        s.base().join("home/.local/share/llmlint-test/history")
    };
    assert_eq!(directory_of(&parse(&out)), expected);
}

/// A suite run that cannot be kept whole is not kept, with a warning and the suite's
/// own result; what its lint runs left goes with a prune.
#[test]
fn a_suite_run_that_cannot_be_recorded_whole_warns_and_leaves_nothing_a_prune_does_not_take() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    for (how, says) in [
        ("no-history-id", "llmlint kept no lint run of case"),
        ("history-run-fails", "the disk is read-only"),
        ("history-malformed", "its output is malformed"),
        ("history-other-run", "it answers about lint run 2020"),
        ("history-twice", "more than one outcome"),
        ("prune-count-fails", "the disk is read-only"),
    ] {
        let out = with_fake(&s, how, &["run", "--format", "json"]);
        assert_eq!(code(&out), 1, "{how}: {out:?}");
        let error = stderr(&out);
        assert!(
            error.contains("this suite run is not kept") && error.contains(says),
            "{how}: {error}"
        );
        let report = parse(&out);
        assert_eq!(report["summary"]["passed"], 1, "{how}");
        assert!(report.get("history_id").is_none(), "{how}");
        assert_eq!(ask(&s, &["suites"])["total"], 0, "{how}");
        let pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
        assert_eq!(
            (&pruned["suites"], &pruned["runs"]),
            (&json!(1), &json!(2)),
            "{how}"
        );
        let usage = ask(&s, &["usage"]);
        assert_eq!(usage["suites"], 0, "{how}");
        let left = llmlint(
            &s,
            s.base(),
            &[
                "history",
                "runs",
                "--format",
                "json",
                "--dir",
                kept_in(&s).join("lint").to_str().unwrap(),
            ],
        );
        assert_eq!(left["total"], 0, "{how}");
    }

    // One that cannot even begin leaves nothing at all.
    let state = tree_state(&kept_in(&s));
    let out = with_fake(&s, "rules-all-duplicate", &["run", "--format", "json"]);
    let error = stderr(&out);
    assert!(
        error.contains("this suite run is not kept") && error.contains("declares rule"),
        "{error}"
    );
    assert_eq!(parse(&out)["summary"]["passed"], 1);
    assert_eq!(tree_state(&kept_in(&s)), state);

    // A removal that fails after a suite run was kept changes nothing about it.
    let older = id(&suite(&s, &[]));
    let limit = ["run", "--format", "json", "--set", "history.max_suites=1"];
    let out = with_fake(&s, "prune-fails", &limit);
    let newest = id(&parse(&out));
    assert!(
        stderr(&out).contains("older suite runs are still to be removed"),
        "{out:?}"
    );
    let listed = texts(&rows(&ask(&s, &["suites"]), "rows"), "id");
    assert_eq!(listed, std::slice::from_ref(&newest));
    assert_eq!(ask(&s, &["usage"])["suites"], 2, "{older} is on disk still");
    let finished = ask(&s, &["prune", "--suite", "never-kept", "--yes"]);
    assert_eq!(
        (&finished["suites"], &finished["runs"]),
        (&json!(1), &json!(2))
    );

    // Asked of an llmlint that fails or answers something else, a question fails too,
    // on stderr alone.
    let run = vec!["history", "run", &newest, "split"];
    let diff = vec!["history", "diff", &newest, "split"];
    let conversation = vec!["history", "conversation", &newest, "split", "0"];
    for (how, asked) in [
        ("history-run-fails", vec![&run]),
        ("transcript-fails", vec![&conversation]),
        ("history-malformed", vec![&run, &diff, &conversation]),
        ("history-notes-malformed", vec![&run, &diff, &conversation]),
        ("history-notes-missing", vec![&run, &diff, &conversation]),
        ("history-reason-unknown", vec![&diff, &conversation]),
        ("history-other-run", vec![&run, &diff, &conversation]),
    ] {
        for args in asked {
            let out = with_fake(&s, how, args);
            assert_eq!(code(&out), 2, "{how} {args:?}: {out:?}");
            assert!(out.stdout.is_empty(), "{how} {args:?}: {out:?}");
            assert!(!out.stderr.is_empty(), "{how} {args:?}: {out:?}");
        }
    }
}

#[test]
fn a_repository_with_no_hosted_origin_is_named_by_its_directory() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let hosted = id(&suite(&s, &["split"]));
    s.git(&["remote", "remove", "origin"]);
    // What a judge says must not steer a terminal.
    s.verdicts(
        r#"{"small": {"holds": false, "rationale": "Red \u001b[31malert\u0007.",
                      "violations": [{"file": "src/a.rs", "line": 2, "message": "Split it."}]}}"#,
    );
    let own = id(&suite(&s, &["split"]));
    let kept = ask(&s, &["suite", &own]);
    assert_eq!(
        (&kept["repository"], &case(&kept, "split")["url"]),
        (&Value::Null, &Value::Null)
    );
    let directory = kept["directory"].as_str().unwrap();
    let rule = &case(&kept, "split")["expectations"][0]["rule"]["id"];
    let rule = rule.as_str().unwrap();
    assert!(
        rule.starts_with("local:") && rule.ends_with("llmlint.yml#small"),
        "{rule}"
    );
    let by_directory = ask(&s, &["suites", "--repository", directory]);
    assert_eq!(
        texts(&rows(&by_directory, "rows"), "id"),
        std::slice::from_ref(&own)
    );
    let text = read(&s, &["suite", &own]);
    assert!(
        text.contains("Red [31malert.") && text.contains(directory),
        "{text:?}"
    );
    assert!(!text.contains(['\u{1b}', '\u{7}']), "{text:?}");

    let error = refused(&s, &["case", "split"]);
    assert!(
        error.contains(directory) && error.contains("github.com/acme/shop"),
        "{error}"
    );
    let one = ask(&s, &["case", "split", "--repository", directory]);
    assert_eq!(one["runs"][0]["suite"], own.as_str());
    let pruned = ask(
        &s,
        &["prune", "--keep", "0", "--repository", directory, "--yes"],
    );
    assert_eq!(pruned["suites"], 1);
    assert_eq!(texts(&rows(&ask(&s, &["suites"]), "rows"), "id"), [hosted]);
    let error = refused(&s, &["suites", "--repository", "shop"]);
    assert!(error.contains("neither a hosted repository"), "{error}");
}

/// Every file under `dir`, packed ones opened.
#[cfg(unix)]
fn contents(dir: &Path) -> Vec<(PathBuf, String)> {
    let opened = |(path, entry): (PathBuf, Entry)| {
        let Entry::File(bytes) = entry else {
            return None;
        };
        let bytes = if path.extension().is_some_and(|e| e == "gz") {
            let out = Command::new("gzip")
                .arg("-dc")
                .arg(dir.join(&path))
                .output();
            out.unwrap().stdout
        } else {
            bytes
        };
        Some((path, String::from_utf8_lossy(&bytes).into_owned()))
    };
    tree_state(dir).into_iter().filter_map(opened).collect()
}

#[cfg(unix)]
#[test]
fn what_is_kept_is_closed_to_other_accounts_and_holds_no_diff_when_told_not_to() {
    use std::os::unix::fs::PermissionsExt;
    let (s, first, _) = shop("shop");
    s.cases(&case_yaml(
        &s,
        "split",
        &first,
        "    expect:\n      - { rule: small, result: fail }\n      \
         - { rule: small, at: { file: src/a.rs, range: \"2\" } }\n",
    ));
    let run = |set: &str| {
        let mut permissive = Command::new("sh");
        permissive.args(["-c", "umask 000; exec \"$0\" \"$@\""]);
        permissive.arg(built("llmlint-test"));
        permissive.args(["run", "--set", set]).current_dir(s.root());
        s.wire(&mut permissive);
        let out = permissive.output().unwrap();
        assert_eq!(code(&out), 0, "{out:?}");
    };
    run("history.diffs=false");
    let home = kept_in(&s);
    let changed = "fn add_b()";
    for (path, text) in contents(&home) {
        assert!(!text.contains(changed), "{}: {text}", path.display());
    }
    let newest = ask(&s, &["suites"])["rows"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let diff = &ask(&s, &["diff", &newest, "split"])["diff"];
    assert_eq!(
        (&diff["patch"], &diff["unavailable"]),
        (&Value::Null, &json!("not-recorded"))
    );
    let text = read(&s, &["diff", &newest, "split"]);
    assert!(text.contains("not kept"), "{text}");

    run("history.diffs=true");
    assert!(contents(&home)
        .iter()
        .any(|(_, text)| text.contains(changed)));
    let own = home.parent().unwrap();
    let written = tree_state(own).into_keys().map(|path| own.join(path));
    let mut seen = 0;
    for path in written.chain([own.to_path_buf()]) {
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}: {mode:o}", path.display());
        seen += 1;
    }
    assert!(seen > 20, "llmlint's files are among the {seen}");
}
