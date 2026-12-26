//! `examples`: each verdict a suite expects, as the `rule-examples` document,
//! from the case and its commit alone. Every `Sandbox::json` here also holds the
//! typed SDK request to the binary's answer.

use llmlint_test::{DocumentName, SchemaTarget};
use serde_json::{json, Value};

use super::edges::with_fake;
use crate::support::*;

const REPOSITORY: &str = "github.com/acme/storefront";

/// `local_rule` in the repository's own config, `shared_rule` in a plugin it
/// loads.
const CONFIG: &str = "version: 1\nplugins: [\"./rules/shared.yml\"]\nrules:\n  \
     - { name: local_rule, description: \"Prices are exact.\" }\n";
const PLUGIN: &str = "version: 1\nrules:\n  \
     - { name: shared_rule, description: \"Errors say what to do.\" }\n";

/// Lines `1..=count`, each `name N`.
fn numbered(name: &str, count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("{name} {n}")).collect()
}

fn text(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

/// The storefront: a commit changing two files in several hunks, accented
/// letters and emoji among them, then one small commit.
struct Store {
    s: Sandbox,
    root: String,
    wide: String,
    small: String,
}

fn store() -> Store {
    let s = Sandbox::new();
    s.git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/acme/storefront.git",
    ]);
    let mut cart = numbered("cart", 40);
    let mut menu = numbered("menu", 30);
    menu[19] = "greet(\"Déjà vu 🎉 ici\")".to_string();
    s.write("llmlint.yml", CONFIG)
        .write("rules/shared.yml", PLUGIN)
        .write("src/cart.ts", &text(&cart))
        .write("src/carte été.ts", &text(&menu));
    let root = s.commit("chore: start");
    // Hunks that move the lines after them, so the two sides count apart.
    cart.splice(4..5, ["added one".to_string(), "added two".to_string()]);
    cart[30] = "say(\"Café 👩‍🍳 fermé 🎉\")".to_string();
    menu.splice(19..20, []);
    menu.push("-- looks like a header".to_string());
    s.write("src/cart.ts", &text(&cart))
        .write("src/carte été.ts", &text(&menu));
    let wide = s.commit("feat: reopen the café");
    s.write("src/cart.ts", &text(&cart[..39]));
    let small = s.commit("fix: drop the last lines");
    Store {
        s,
        root,
        wide,
        small,
    }
}

/// `document`'s examples, once it holds to the schema `llmlint-test schema`
/// prints.
fn examples(document: &Value) -> &Vec<Value> {
    let schema = llmlint_test::schema(SchemaTarget::Document(DocumentName::RuleExamples));
    if let Err(error) = jsonschema::validate(&schema, document) {
        panic!("{error} at {}: {document:#}", error.instance_path());
    }
    document["examples"].as_array().unwrap()
}

/// What an example is of: its rule, verdict and case.
fn named(document: &Value) -> Vec<(String, String, String)> {
    let word = |example: &Value, key: &str| example[key].as_str().unwrap().to_string();
    examples(document)
        .iter()
        .map(|e| (word(e, "rule"), word(e, "verdict"), word(e, "case")))
        .collect()
}

/// The ids the built llmlint gives this checkout's rules.
fn rule_ids(s: &Sandbox) -> Value {
    let mut cmd = std::process::Command::new(built("llmlint"));
    cmd.args(["rules", "--all", "--format", "json"])
        .current_dir(s.root());
    s.wire(&mut cmd);
    let set = parse(&cmd.output().unwrap());
    set["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| {
            (
                rule["name"].as_str().unwrap().to_string(),
                rule["id"].clone(),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// The lines git shows of `path` in `patch`, by number, on one side.
fn patch_lines(patch: &str, path: &str, side: &str) -> std::collections::BTreeMap<u64, String> {
    // git quotes a name holding a byte outside ASCII.
    let header = match path {
        "src/carte été.ts" => r#"\303\251t\303\251.ts""#,
        plain => plain,
    };
    let section = patch
        .split("diff --git ")
        .skip(1)
        .find(|section| section.lines().next().unwrap().ends_with(header))
        .unwrap_or_else(|| panic!("no {path} in {patch}"));
    let (skip, column) = if side == "before" { ('+', 1) } else { ('-', 2) };
    let mut shown = std::collections::BTreeMap::new();
    let mut number = 0;
    for line in section.lines().skip_while(|line| !line.starts_with("@@ ")) {
        if let Some(header) = line.strip_prefix("@@ ") {
            let range = header.split(' ').nth(column - 1).unwrap();
            number = range[1..].split(',').next().unwrap().parse().unwrap();
        } else if !line.starts_with(skip) && !line.starts_with('\\') {
            shown.insert(number, line[1..].to_string());
            number += 1;
        }
    }
    shown
}

#[test]
fn an_example_carries_the_commits_own_change_and_the_places_and_reasons_of_its_rule() {
    let Store { s, root, wide, .. } = store();
    s.cases(&case_yaml(
        &s,
        "reopened",
        &wide,
        "    expect:\n      \
         - { rule: shared_rule, result: fail }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: 5-6 } }\n      \
         - { rule: local_rule, result: pass }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: \"31:6-9\" } }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: \"31:11-13\" } }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: \"31:21-21\" } }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: 30, side: before } }\n      \
         - { rule: shared_rule, at: { file: src/carte été.ts, range: \"20:8-16\", side: before } }\n      \
         - { rule: shared_rule, at: { file: src/carte été.ts, range: \"29:6-30:2\" } }\n      \
         - { rule: shared_rule, rationale: \"Says the shop is closed.\" }\n      \
         - { rule: shared_rule, relevant: true }\n",
    ));
    let spawned = s.base().join("spawned");
    let spawn_log = [("LLMLINT_MOCK_SPAWNLOG", spawned.to_str().unwrap())];
    let (code, document) = s.json_env(&["examples"], &spawn_log);
    assert_eq!(code, 0, "{document:#}");
    assert!(!spawned.exists(), "a harness was started");
    // The log is wired: a check of the same case, which reads the harness's
    // configuration, starts one.
    // llmlint: ignore[e2e_not_mocked] the mock-oneharness fixture is the paid model boundary, the one thing AGENTS.md has the e2e suites stand in; this only shows that its spawn log records
    s.json_env(&["check"], &spawn_log);
    assert!(spawned.exists(), "the spawn log records nothing");

    let ids = rule_ids(&s);
    assert_eq!(
        ids["shared_rule"],
        format!("{REPOSITORY}/rules/shared.yml#shared_rule")
    );
    let [fail, pass] = &examples(&document)[..] else {
        panic!("one example for each verdict: {document:#}")
    };
    for (example, rule, verdict) in [(fail, "shared_rule", "fail"), (pass, "local_rule", "pass")] {
        assert_eq!(example["rule"], rule);
        assert_eq!(example["rule_id"], ids[rule], "{rule}");
        assert_eq!(example["verdict"], verdict);
        assert_eq!(example["case"], "reopened");
        assert_eq!(example["subject"], "feat: reopen the café");
        assert_eq!(example["repository"], REPOSITORY);
        assert_eq!(example["commit"], wide.as_str());
        assert_eq!(example["base"], root.as_str());
        assert_eq!(example["pull_request"], Value::Null);
        assert_eq!(
            example["url"],
            format!("https://github.com/acme/storefront/commit/{wide}")
        );
        assert_eq!(example["files"], json!(["src/cart.ts", "src/carte été.ts"]));
        let own = s.git(&["diff-tree", "-p", "--full-index", "-M", &root, &wide]);
        assert_eq!(example["patch"].as_str().unwrap().trim(), own);
    }
    assert_eq!(pass["at"], json!([]), "another rule's places");
    assert_eq!(pass["rationales"], json!([]), "another rule's reasons");
    assert_eq!(fail["rationales"], json!(["Says the shop is closed."]));

    let place =
        |path: &str, start: [Option<u64>; 2], end: [Option<u64>; 2], side: &str, text: &str| {
            json!({
                "path": path,
                "start": {"line": start[0], "column": start[1]},
                "end": {"line": end[0], "column": end[1]},
                "side": side,
                "text": text,
            })
        };
    let (cart, menu) = ("src/cart.ts", "src/carte été.ts");
    let at = |line: u64, column: u64| [Some(line), Some(column)];
    let whole = |line: u64| [Some(line), None];
    assert_eq!(
        fail["at"],
        json!([
            place(cart, whole(5), whole(6), "after", "added one\nadded two"),
            place(cart, at(31, 6), at(31, 9), "after", "Café"),
            place(cart, at(31, 11), at(31, 13), "after", "👩‍🍳"),
            place(cart, at(31, 21), at(31, 21), "after", "🎉"),
            place(cart, whole(30), whole(30), "before", "cart 30"),
            place(menu, at(20, 8), at(20, 16), "before", "Déjà vu 🎉"),
            place(menu, at(29, 6), at(30, 2), "after", "30\n--"),
        ])
    );
    // Each one's lines are those of the example's own patch.
    let patch = fail["patch"].as_str().unwrap();
    for place in fail["at"].as_array().unwrap() {
        let shown = patch_lines(
            patch,
            place["path"].as_str().unwrap(),
            place["side"].as_str().unwrap(),
        );
        let text = place["text"].as_str().unwrap();
        for (line, text) in (place["start"]["line"].as_u64().unwrap()..).zip(text.lines()) {
            assert!(shown[&line].contains(text), "{place}: {:?}", shown[&line]);
        }
    }
}

#[test]
fn a_suite_gives_exactly_one_example_for_each_verdict_it_expects() {
    let Store {
        s,
        root,
        wide,
        small,
    } = store();
    s.cases(&format!(
        "{}{}{}{}{}",
        case_yaml(
            &s,
            "passes",
            &wide,
            "    expect:\n      - { rule: local_rule, result: pass }\n"
        ),
        case_yaml(
            &s,
            "fails",
            &small,
            "    expect:\n      - { rule: shared_rule, result: fail }\n"
        ),
        case_yaml(
            &s,
            "both",
            &small,
            "    expect:\n      - { rule: shared_rule, result: pass }\n      \
             - { rule: local_rule, relevant: true }\n      \
             - { rule: local_rule, result: fail }\n      \
             - { rule: retired_rule, result: pass }\n"
        ),
        case_yaml(
            &s,
            "says nothing of a verdict",
            &wide,
            "    expect:\n      - { rule: local_rule, relevant: false }\n"
        ),
        case_yaml(
            &s,
            "root",
            &root,
            "    expect:\n      - { rule: local_rule, result: pass }\n"
        ),
    ));
    let (code, document) = s.json(&["examples"]);
    assert_eq!(code, 0, "{document:#}");
    let row = |rule: &str, verdict: &str, case: &str| {
        (rule.to_string(), verdict.to_string(), case.to_string())
    };
    assert_eq!(
        named(&document),
        [
            row("local_rule", "pass", "passes"),
            row("shared_rule", "fail", "fails"),
            row("shared_rule", "pass", "both"),
            row("local_rule", "fail", "both"),
            row("retired_rule", "pass", "both"),
            row("local_rule", "pass", "root"),
        ]
    );
    let all = examples(&document);
    assert_eq!(all[4]["rule_id"], Value::Null, "a rule no config declares");
    assert_eq!(all[5]["base"], Value::Null, "a root commit");
    assert!(all[5]["patch"].as_str().unwrap().contains("+cart 40"));

    // Filters: cases by name or glob, and rules by name.
    let (code, document) = s.json(&["examples", "b*", "--rule", "local_rule"]);
    assert_eq!(code, 0, "{document:#}");
    assert_eq!(named(&document), [row("local_rule", "fail", "both")]);
    let (_, document) = s.json(&["examples", "both", "--rule", "retired_rule"]);
    assert_eq!(named(&document), [row("retired_rule", "pass", "both")]);
    let two = [
        "examples",
        "both",
        "--rule",
        "retired_rule",
        "--rule",
        "shared_rule",
    ];
    let (_, document) = s.json(&two);
    assert_eq!(
        named(&document),
        [
            row("shared_rule", "pass", "both"),
            row("retired_rule", "pass", "both"),
        ]
    );
    let (_, document) = s.json(&["examples", "fails", "--rule", "local_rule"]);
    assert_eq!(named(&document), [], "a rule with no example is no error");
    for (args, says) in [
        (
            ["examples", "--rule", "no_such_rule"],
            "rule filter \"no_such_rule\" names a rule no config llmlint loads today declares",
        ),
        (
            ["examples", "--rule", "no-such"],
            "\"no-such\" is not a rule name",
        ),
        (
            ["examples", "nope", "--format=human"],
            "case filter \"nope\" selects no case",
        ),
    ] {
        let out = s.cmd(&args).output().unwrap();
        assert_eq!(code_of(&out), 2, "{args:?}: {out:?}");
        assert!(stderr(&out).contains(says), "{args:?}: {}", stderr(&out));
    }
}

fn code_of(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn a_case_whose_commit_or_place_is_gone_is_left_out_and_named() {
    let Store { s, wide, small, .. } = store();
    let expect = "    expect:\n      - { rule: local_rule, result: pass }\n";
    let rewritten = case_yaml(&s, "rewritten", &small, expect);
    s.write("src/cart.ts", "one line\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-q", "--amend", "-m", "fix: another"]);
    s.cases(&format!(
        "{}{rewritten}  - name: gone\n    commit: {}\n    base: null\n{expect}{}",
        case_yaml(&s, "kept", &wide, expect),
        "a".repeat(40),
        case_yaml(
            &s,
            "misplaced",
            &wide,
            &format!(
                "{expect}      - {{ rule: local_rule, at: {{ file: src/cart.ts, range: 1 }} }}\n"
            )
        ),
    ));
    let (code, document) = s.json(&["examples"]);
    assert_eq!(code, 1, "{document:#}");
    let kept = (
        "local_rule".to_string(),
        "pass".to_string(),
        "kept".to_string(),
    );
    assert_eq!(named(&document), [kept]);

    let out = s.cmd(&["examples"]).output().unwrap();
    assert_eq!(code_of(&out), 1, "{out:?}");
    let err = stderr(&out);
    for says in [
        format!("left out case \"rewritten\": commit {small} is no longer part of"),
        format!(
            "left out case \"gone\": commit {} is no longer in the repository",
            "a".repeat(40)
        ),
        "left out case \"misplaced\": rule \"local_rule\" is expected at src/cart.ts:1: ".into(),
    ] {
        assert!(err.contains(&says), "{says}: {err}");
    }
    assert!(!err.contains("\"kept\""), "{err}");
    let printed = String::from_utf8_lossy(&out.stdout);
    assert!(printed.ends_with("1 example(s)\n"), "{printed}");
    // A case with no example of the rule asked for is not left out of anything.
    let (code, document) = s.json(&["examples", "--rule", "shared_rule"]);
    assert_eq!((code, named(&document)), (0, vec![]));
}

#[test]
fn a_person_reads_each_example_with_its_places_reasons_and_change() {
    let Store { s, wide, .. } = store();
    s.cases(&case_yaml(
        &s,
        "reopened",
        &wide,
        "    expect:\n      - { rule: shared_rule, result: fail }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: 5-6 } }\n      \
         - { rule: shared_rule, at: { file: src/cart.ts, range: \"30:1-4\", side: before } }\n      \
         - { rule: shared_rule, at: { file: src/carte été.ts, range: \"29:6-30:2\" } }\n      \
         - { rule: shared_rule, rationale: \"Says the shop is closed.\" }\n",
    ));
    let out = s.cmd(&["examples"]).output().unwrap();
    assert_eq!(code_of(&out), 0, "{out:?}");
    let printed = String::from_utf8_lossy(&out.stdout);
    let head = format!(
        "fail shared_rule: reopened\n  \
           rule {REPOSITORY}/rules/shared.yml#shared_rule\n  \
           commit feat: reopen the café (https://github.com/acme/storefront/commit/{wide})\n  \
           at src/cart.ts:5-6\n      | added one\n      | added two\n  \
           at src/cart.ts:30:1-4 before the change\n      | cart\n  \
           at src/carte été.ts:29:6-30:2\n      | 30\n      | --\n  \
           rationale: Says the shop is closed.\n\n    \
             diff --git a/src/cart.ts b/src/cart.ts\n"
    );
    assert!(printed.starts_with(&head), "{printed}");
    assert!(printed.contains("\n    +added one\n"), "{printed}");
}

/// A renamed file is named as each side names it, and a line that ends as
/// Windows writes it is counted without its ending.
#[test]
fn a_place_is_found_in_a_renamed_file_and_one_with_windows_line_endings() {
    let s = Sandbox::new();
    let old = numbered("step", 30);
    s.write("llmlint.yml", CONFIG)
        .write("rules/shared.yml", PLUGIN)
        .write("docs/old.md", &text(&old))
        .write("win.txt", "one\r\ntwo\r\n");
    s.commit("chore: start");
    s.git(&["mv", "docs/old.md", "docs/new.md"]);
    let mut new = old.clone();
    new[9] = "step ten".to_string();
    s.write("docs/new.md", &text(&new))
        .write("win.txt", "one\r\nthree\r\n");
    let commit = s.commit("docs: rename");
    s.cases(&case_yaml(
        &s,
        "renamed",
        &commit,
        "    expect:\n      - { rule: local_rule, result: fail }\n      \
         - { rule: local_rule, at: { file: docs/old.md, range: 10, side: before } }\n      \
         - { rule: local_rule, at: { file: docs/new.md, range: \"10:6-8\" } }\n      \
         - { rule: local_rule, at: { file: win.txt, range: \"2:1-5\" } }\n",
    ));
    let (code, document) = s.json(&["examples"]);
    assert_eq!(code, 0, "{document:#}");
    let example = &examples(&document)[0];
    let texts: Vec<&Value> = example["at"]
        .as_array()
        .unwrap()
        .iter()
        .map(|place| &place["text"])
        .collect();
    assert_eq!(texts, ["step 10", "ten", "three"]);
    assert_eq!(
        example["files"],
        json!(["docs/old.md", "docs/new.md", "win.txt"])
    );
    // Each name is the file's on its own side alone.
    let cases = s.root().join("llmlint-tests/cases.yaml");
    let written = std::fs::read_to_string(&cases).unwrap();
    let swapped = written.replace(
        "docs/old.md, range: 10, side: before",
        "docs/old.md, range: 10",
    );
    assert_ne!(swapped, written);
    std::fs::write(&cases, swapped).unwrap();
    let (_, report) = s.json(&["check"]);
    let message = &case(&report, "renamed")["refusal"]["message"];
    assert!(
        message
            .as_str()
            .unwrap()
            .contains("shows no file named docs/old.md after it"),
        "{message}"
    );
    std::fs::write(&cases, written).unwrap();

    // No `origin`: no repository to name, and no page to link.
    assert_eq!(example["repository"], Value::Null);
    assert_eq!(example["url"], Value::Null);

    // llmlint names the file as it is now, wherever the line was removed from.
    // llmlint: ignore[e2e_not_mocked] the mock-oneharness fixture is the paid model boundary, the one thing AGENTS.md has the e2e suites stand in; the built llmlint reports the line it names
    s.verdicts(
        r#"{"local_rule": {"holds": false, "rationale": "step 10 is gone",
            "violations": [{"file": "docs/new.md", "line": 10}]}}"#,
    );
    let (_, report) = s.json(&["run"]);
    let outcomes: Vec<&Value> = case(&report, "renamed")["expectations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["outcome"])
        .collect();
    assert_eq!(outcomes, ["met", "met", "met", "unmet"], "{report:#}");
}

#[test]
fn a_config_llmlint_cannot_load_fails_the_command_in_llmlints_words() {
    let Store { s, wide, .. } = store();
    s.cases(&case_yaml(
        &s,
        "reopened",
        &wide,
        "    expect:\n      - { rule: local_rule, result: pass }\n",
    ));
    s.write("llmlint.yml", &CONFIG.replace("shared.yml", "moved.yml"));
    let out = s.cmd(&["examples"]).output().unwrap();
    assert_eq!(code_of(&out), 2, "{out:?}");
    let err = stderr(&out);
    assert!(
        err.contains("llmlint rules --all --format json failed in"),
        "{err}"
    );
    assert!(err.contains("moved.yml"), "{err}");
}

/// What a commit may lack or hold oddly: a subject, a host with known pages, a
/// final newline, and text that is UTF-8.
#[test]
fn an_odd_commit_is_an_example_all_the_same() {
    let s = Sandbox::new();
    s.git(&[
        "remote",
        "add",
        "origin",
        "https://git.example.com/acme/shop.git",
    ]);
    let latin = |text: &[u8]| std::fs::write(s.root().join("latin.txt"), text).unwrap();
    s.write("llmlint.yml", CONFIG)
        .write("rules/shared.yml", PLUGIN)
        .write("open.txt", "one\ntwo");
    latin(b"caf\xe9\n");
    s.commit("chore: start");
    s.write("open.txt", "one\n2\nthree");
    latin(b"th\xe9 vert\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-q", "--allow-empty-message", "-m", ""]);
    let commit = s.sha("HEAD");
    s.cases(&case_yaml(
        &s,
        "odd",
        &commit,
        "    expect:\n      - { rule: local_rule, result: fail }\n      \
         - { rule: local_rule, at: { file: open.txt, range: 2, side: before } }\n      \
         - { rule: local_rule, at: { file: open.txt, range: 2-3 } }\n      \
         - { rule: local_rule, at: { file: latin.txt, range: \"1:3-6\" } }\n",
    ));
    let (code, document) = s.json(&["examples"]);
    assert_eq!(code, 0, "{document:#}");
    let example = &examples(&document)[0];
    assert_eq!(example["subject"], Value::Null);
    assert_eq!(example["repository"], "git.example.com/acme/shop");
    assert_eq!(example["url"], Value::Null, "a host with no known pages");
    let texts: Vec<&Value> = (0..3).map(|n| &example["at"][n]["text"]).collect();
    assert_eq!(texts, ["two", "2\nthree", "\u{fffd} ve"]);
    let patch = example["patch"].as_str().unwrap();
    assert!(patch.contains("+th\u{fffd} vert\n"), "{patch}");
    let out = s.cmd(&["examples"]).output().unwrap();
    let printed = String::from_utf8_lossy(&out.stdout);
    assert!(
        printed.contains(&format!("  commit no subject ({commit})\n")),
        "{printed}"
    );
}

/// A name the diff escapes is read back as the file's own, whichever escape
/// each of its characters is written as.
#[cfg(unix)]
#[test]
fn a_place_is_found_in_a_file_whose_name_the_diff_escapes() {
    let s = Sandbox::new();
    let name = "tab\there \"quoted\" \u{7}\u{8}\n\u{b}\u{c}\r.txt";
    s.write("llmlint.yml", CONFIG)
        .write("rules/shared.yml", PLUGIN)
        .write(name, "one\n");
    s.commit("chore: start");
    s.write(name, "two\n");
    let commit = s.commit("fix: two");
    let file = json!(name);
    s.cases(&case_yaml(
        &s,
        "escaped",
        &commit,
        &format!(
            "    expect:\n      - {{ rule: local_rule, result: fail }}\n      \
             - {{ rule: local_rule, at: {{ file: {file}, range: 1 }} }}\n"
        ),
    ));
    let (code, document) = s.json(&["examples"]);
    assert_eq!(code, 0, "{document:#}");
    let example = &examples(&document)[0];
    assert_eq!(example["at"][0]["path"], name);
    assert_eq!(example["at"][0]["text"], "two");
    assert_eq!(example["files"], json!([name]));
}

// llmlint: ignore-block[e2e_not_mocked] no llmlint a test can install offline lacks `rules --all` or prints a malformed rule set; fake_llmlint.rs runs the real built one and takes away or breaks only that
#[test]
fn an_llmlint_without_the_rules_ids_is_refused_naming_what_it_lacks() {
    let Store { s, wide, .. } = store();
    s.cases(&case_yaml(
        &s,
        "reopened",
        &wide,
        "    expect:\n      - { rule: local_rule, result: pass }\n",
    ));
    for (lacks, says) in [
        (
            "rules",
            "is too old for llmlint-test: it lacks `rules --all`",
        ),
        (
            "rules-all",
            "is too old for llmlint-test: it lacks `rules --all`",
        ),
        (
            "rules-all-malformed",
            "llmlint rules --all --format json failed",
        ),
        ("rules-all-duplicate", "it declares rule"),
    ] {
        let out = with_fake(&s, lacks, &["examples"]);
        assert_eq!(code_of(&out), 2, "{lacks}: {out:?}");
        assert!(out.stdout.is_empty(), "{lacks}: {out:?}");
        assert!(stderr(&out).contains(says), "{lacks}: {}", stderr(&out));
    }
}
// llmlint: ignore-end[e2e_not_mocked]
