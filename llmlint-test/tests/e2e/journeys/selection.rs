//! Which rules a case's llmlint run judges: by default only the rules its
//! expectations name; every rule llmlint selects under `--all-rules` or
//! `llmlint.rules: all`; and exactly what `llmlint.args` names when it names
//! rules itself.

// llmlint: ignore-file[e2e_not_mocked] fake-llmlint runs the real built llmlint unchanged and only records each lint call's arguments, because the rule selection llmlint-test passes is read nowhere else; the judge calls are the real llmlint's against the repository's oneharness fixture

use serde_json::Value;

use crate::support::*;

/// llmlint's configs here declare four rules, every one covering every file.
const FOUR_RULES: &str = "version: 1\nfiles:\n  include: [\"**\"]\nrules:\n  \
     - { name: r, description: \"Functions are small.\" }\n  \
     - { name: scoped, description: \"Docs are short.\", relevance: \"the change touches docs\" }\n  \
     - { name: other, description: \"Names are clear.\" }\n  \
     - { name: extra, description: \"Errors carry context.\" }\n";

/// Every rule above judged: `scoped` not relevant, the rest held.
const VERDICTS: &str = r#"{"r": {"holds": true, "rationale": "b is one line"},
    "scoped": {"relevant": false, "holds": true, "rationale": "no docs"},
    "other": {"holds": true, "rationale": "b is a fine name"},
    "extra": {"holds": true, "rationale": "nothing fails"},
    "e3": {"reason": "it calls the name fine", "met": true}}"#;

/// A repository whose one commit adds `b`, registered with `expect` (the
/// `expect:` list's YAML items).
fn sandbox(expect: &str) -> Sandbox {
    with_case(&format!("    expect:\n{expect}"))
}

/// A repository whose one commit adds `b`, registered with the case keys
/// `extra`.
fn with_case(extra: &str) -> Sandbox {
    let s = Sandbox::new();
    s.write("llmlint.yml", FOUR_RULES)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let second = s.commit("feat: add b");
    s.cases(&case_yaml(&s, "add-b", &second, extra));
    s.verdicts(VERDICTS);
    s
}

/// `llmlint-test run` with `args` against the built llmlint, through the
/// fake that records each lint call's arguments: the report, and the one
/// lint call's arguments.
fn run(s: &Sandbox, args: &[&str]) -> (i32, Value, Vec<String>) {
    run_env(s, args, &[])
}

/// [`run`], with `extra` environment variables too.
fn run_env(s: &Sandbox, args: &[&str], extra: &[(&str, &str)]) -> (i32, Value, Vec<String>) {
    let log = s.base().join("lint-args.jsonl");
    let fake = env!("CARGO_BIN_EXE_fake-llmlint");
    let real = built("llmlint");
    let mut env = vec![
        ("LLMLINT_TEST_LLMLINT__BIN", fake),
        ("LLMLINT_E2E_REAL", real.to_str().unwrap()),
        ("LLMLINT_E2E_LACKS", "record-lint-args"),
        ("LLMLINT_E2E_ARGLOG", log.to_str().unwrap()),
    ];
    env.extend_from_slice(extra);
    let (code, report) = s.json_env(args, &env);
    let text = std::fs::read_to_string(&log).expect("llmlint linted");
    let calls: Vec<Vec<String>> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("a logged argument list"))
        .collect();
    assert_eq!(calls.len(), 1, "one case, one lint call: {calls:?}");
    std::fs::remove_file(&log).expect("clear the argument log");
    (code, report, calls.into_iter().next().unwrap())
}

/// The `--rule` values a lint call passed, in order.
fn selected(args: &[String]) -> Vec<&str> {
    args.windows(2)
        .filter(|pair| pair[0] == "--rule")
        .map(|pair| pair[1].as_str())
        .chain(args.iter().filter_map(|a| a.strip_prefix("--rule=")))
        .collect()
}

/// The rules llmlint's judge calls asked about (llmlint-test's own `e1..`
/// rationale judge aside), sorted.
fn judged(s: &Sandbox) -> Vec<String> {
    let mut rules: Vec<String> = s
        .judge_calls()
        .into_iter()
        .flatten()
        .filter(|name| !is_expectation_id(name))
        .collect();
    rules.sort();
    rules
}

#[test]
fn a_case_judges_only_the_one_rule_its_expectation_names() {
    let s = sandbox("      - { rule: r, result: pass }\n");
    let (code, report, args) = run(&s, &["run"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(case(&report, "add-b")["status"], "passed");
    assert_eq!(selected(&args), ["r"], "{args:?}");
    assert_eq!(judged(&s), ["r"], "{:?}", s.judge_calls());
}

#[test]
fn a_case_judges_exactly_the_rules_its_expectations_name_not_relevant_ones_included() {
    let s = sandbox(
        "      - { rule: r, result: pass }\n      - { rule: scoped, relevant: false }\n      \
         - { rule: other, rationale: \"calls the name fine\" }\n      \
         - { rule: r, relevant: true }\n",
    );
    let (code, report, args) = run(&s, &["run"]);
    assert_eq!(code, 0, "{report:#}");
    let e = &case(&report, "add-b")["expectations"];
    // `scoped` was selected, so llmlint judged it not relevant, as expected.
    assert_eq!(e[1]["outcome"], "met");
    assert_eq!(e[1]["actual"], "not_relevant");
    assert_eq!(e[2]["outcome"], "met", "{e:#}");
    assert_eq!(selected(&args), ["other", "r", "scoped"], "{args:?}");
    assert_eq!(
        judged(&s),
        ["other", "r", "scoped"],
        "{:?}",
        s.judge_calls()
    );
}

#[test]
fn a_case_with_no_expectations_adds_no_selection_and_judges_every_rule() {
    let s = with_case("    expect: []\n");
    let (code, report, args) = run(&s, &["run"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(case(&report, "add-b")["status"], "passed");
    assert_eq!(selected(&args), Vec::<&str>::new(), "{args:?}");
    assert_eq!(
        judged(&s),
        ["extra", "other", "r", "scoped"],
        "{:?}",
        s.judge_calls()
    );
}

#[test]
fn the_flag_and_the_setting_judge_every_rule_and_the_flag_wins() {
    let expect = "      - { rule: r, result: pass }\n";
    let every = ["extra", "other", "r", "scoped"];

    let s = sandbox(expect);
    let (code, report, args) = run(&s, &["run", "--all-rules"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(selected(&args), Vec::<&str>::new(), "{args:?}");
    assert_eq!(judged(&s), every, "{:?}", s.judge_calls());

    let s = sandbox(expect);
    s.write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  rules: all\n",
    );
    let (code, report, args) = run(&s, &["run"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(selected(&args), Vec::<&str>::new(), "{args:?}");
    assert_eq!(judged(&s), every, "{:?}", s.judge_calls());

    // The flag over a setting asking for the expected rules.
    s.write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  rules: expected\n",
    );
    s.clear_logs();
    let (_, _, args) = run(&s, &["run"]);
    assert_eq!(selected(&args), ["r"], "the setting selects: {args:?}");
    s.clear_logs();
    let (code, report, args) = run(&s, &["run", "--all-rules"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(
        selected(&args),
        Vec::<&str>::new(),
        "the flag wins: {args:?}"
    );
    assert_eq!(judged(&s), every, "{:?}", s.judge_calls());
}

#[test]
fn a_rule_selection_in_llmlint_args_is_the_selection_and_none_is_added() {
    let s = sandbox("      - { rule: r, result: pass }\n      - { rule: other, result: pass }\n");
    s.write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  args: [--rule, other, --rule=extra]\n",
    );
    let (code, report, args) = run(&s, &["run"]);
    // `llmlint.args` wins: `r`, expected but not named there, is not judged.
    assert_eq!(selected(&args), ["other", "extra"], "{args:?}");
    assert_eq!(judged(&s), ["extra", "other"], "{:?}", s.judge_calls());
    assert_eq!(code, 1, "{report:#}");
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "unmet");
    assert_eq!(e[0]["actual"], "not_relevant");
    assert_eq!(e[1]["outcome"], "met");
}

#[test]
fn an_agent_in_llmlint_args_narrows_the_expected_rules_to_that_agents() {
    let s = sandbox("      - { rule: r, result: pass }\n      - { rule: other, result: pass }\n");
    // `other` and `extra` are the strict agent's; only `other` is expected.
    let config = FOUR_RULES
        .replace("rules:", "agents:\n  strict: {}\nrules:")
        .replace("{ name: other,", "{ name: other, agent: strict,")
        .replace("{ name: extra,", "{ name: extra, agent: strict,");
    s.write("llmlint.yml", &config).write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  args: [--agent, strict]\n",
    );
    let (code, report, args) = run(&s, &["run"]);
    // The expected rules are still selected; llmlint judges the agent's own.
    assert_eq!(selected(&args), ["other", "r"], "{args:?}");
    assert_eq!(judged(&s), ["other"], "{:?}", s.judge_calls());
    assert_eq!(code, 1, "{report:#}");
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "unmet");
    assert_eq!(e[0]["actual"], "not_relevant");
    assert_eq!(e[1]["outcome"], "met");
}

#[test]
fn the_setting_takes_a_bare_word_from_the_environment_and_set_and_refuses_an_unknown_one() {
    const VARIABLE: &str = "LLMLINT_TEST_LLMLINT__RULES";
    let s = sandbox("      - { rule: r, result: pass }\n");
    let (code, report, args) = run_env(&s, &["run"], &[(VARIABLE, "all")]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(selected(&args), Vec::<&str>::new(), "{args:?}");
    let (code, report, args) = run(&s, &["run", "--set", "llmlint.rules=all"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(selected(&args), Vec::<&str>::new(), "{args:?}");
    // `--set` over the environment, both bare.
    let set = ["run", "--set", "llmlint.rules=expected"];
    let (code, report, args) = run_env(&s, &set, &[(VARIABLE, "all")]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(selected(&args), ["r"], "{args:?}");

    s.clear_logs();
    let by_set = s.cmd(&["run", "--set", "llmlint.rules=some"]).output();
    let by_env = s.cmd(&["run"]).env(VARIABLE, "some").output();
    for (out, names) in [(by_set, "llmlint.rules"), (by_env, VARIABLE)] {
        let out = out.unwrap();
        let err = stderr(&out);
        assert_eq!(out.status.code(), Some(2), "{err}");
        assert!(err.contains(names), "{err}");
        assert!(err.contains("unknown variant `some`"), "{err}");
        assert!(err.contains("`expected` or `all`"), "{err}");
    }
    assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());
}
