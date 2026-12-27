//! A rule's `metadata.docs`: what its config writes for people comes back as
//! written wherever a rule is told of, and changes nothing about judging it.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); every journey runs the real llmlint over real config files and a real history directory

use serde_json::json;

use super::fingerprint::digest;
use super::fingerprint_judgment::fingerprint_cmd;
use super::history_support::recorded;
use super::*;

/// One rule with docs of every JSON type, and one with none. `order` is a number a
/// careless JSON reader gives back changed in its last digit.
const DOCUMENTED: &str = r#"version: 1
files:
  include: ["src/**"]
rules:
  - name: errors_have_context
    description: "true when every logged error names the operation; false otherwise."
    metadata:
      docs:
        title: Say what failed
        summary: |
          A bare "error" sends the next person hunting.
        examples:
          - { before: "log(e)", after: "log(`saving the order: ${e}`)" }
          - [1, two, [3.0]]
        order: 9.230038284357887
        since: 18446744073709551615
        draft: false
        replaces: null
        name: "a key llmlint has too"
        see also: { "a.b/c": {}, "é": [] }
  - name: names_are_words
    description: "true when names are words; false otherwise."
"#;

fn docs() -> Value {
    json!({
        "title": "Say what failed",
        "summary": "A bare \"error\" sends the next person hunting.\n",
        "examples": [
            {"before": "log(e)", "after": "log(`saving the order: ${e}`)"},
            [1, "two", [3.0]],
        ],
        "order": 9.230038284357887,
        "since": 18_446_744_073_709_551_615_u64,
        "draft": false,
        "replaces": null,
        "name": "a key llmlint has too",
        "see also": {"a.b/c": {}, "é": []},
    })
}

fn project(config: &str) -> Project {
    let p = Project::new();
    p.write("llmlint.yml", config);
    p.write("src/a.rs", "fn a() {}\n");
    p.write_verdicts(r#"{"errors_have_context": true, "names_are_words": true}"#);
    p
}

/// `lint`, every rule holding.
fn passing(p: &Project) -> Command {
    let mut c = p.lint();
    c.env("LLMLINT_MOCK_VERDICTS", p.path().join("verdicts.json"));
    c
}

/// The JSON `llmlint <args>` prints.
fn ask(p: &Project, args: &[&str]) -> Value {
    let out = p.bare().args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn rule_set(p: &Project) -> Value {
    ask(p, &["rules", "--all", "--format", "json"])
}

/// The rule named `name` in a rules document or a config.
fn rule<'a>(of: &'a Value, name: &str) -> &'a Value {
    let mut rules = of["rules"].as_array().unwrap().iter();
    rules
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no {name}: {of:#}"))
}

#[test]
fn docs_come_back_as_written_from_the_rules_the_config_and_a_past_run() {
    let p = project(DOCUMENTED);
    let run = recorded(passing(&p));
    let documented = rule_set(&p);
    let config = ask(&p, &["config"])["config"].take();
    // What a run kept is its own: the config may since have changed.
    p.write(
        "llmlint.yml",
        "version: 1\nrules:\n  - { name: another, description: It holds. }\n",
    );
    let kept = ask(&p, &["history", "run", &run, "--format", "json"]);
    for (from, of) in [
        ("rules --all", &documented),
        ("config", &config),
        ("history run", &kept["rule_set"]),
    ] {
        // As text, which shows the order of the keys and 3.0 apart from 3.
        assert_eq!(
            rule(of, "errors_have_context")["metadata"].to_string(),
            json!({"docs": docs()}).to_string(),
            "{from}"
        );
        assert_eq!(
            rule(of, "names_are_words").get("metadata"),
            None,
            "{from}: a rule without docs has no metadata"
        );
    }
}

#[test]
fn a_key_beside_docs_is_refused_naming_its_rule_and_the_key() {
    let owner = DOCUMENTED.replace("      docs:\n", "      owner: platform\n      docs:\n");
    let shared = "version: 1\nplugins: [./team.yml]\nfiles:\n  include: [\"src/**\"]\n";
    for (config, team) in [(owner.as_str(), ""), (shared, owner.as_str())] {
        let p = project(config);
        p.write("team.yml", team);
        let spawned = p.path().join("spawned");
        for mut command in [passing(&p), p.validate()] {
            let out = command
                .env("LLMLINT_MOCK_SPAWNLOG", &spawned)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{said}");
            assert!(out.stdout.is_empty(), "{out:?}");
            assert!(said.contains("\"errors_have_context\""), "{said}");
            assert!(said.contains("`owner`"), "{said}");
            let file = if team.is_empty() {
                "llmlint.yml"
            } else {
                "team.yml"
            };
            assert!(said.contains(file), "{said}");
        }
        assert_eq!(harness_spawns(&spawned), 0, "no judge may run");
    }

    let p = project(&DOCUMENTED.replace("title: Say what failed", "title: .nan"));
    let out = p.bare().arg("config").output().unwrap();
    assert_eq!(out.status.code(), Some(2), "NaN is no JSON value: {out:?}");
}

/// The two edits every comparison below makes to [`DOCUMENTED`].
fn redocumented() -> String {
    DOCUMENTED
        .replace("Say what failed", "Name the operation")
        .replace("draft: false", "draft: { by: { someone: else } }")
}
fn reworded() -> String {
    DOCUMENTED.replace("names the operation;", "names the failed operation;")
}

/// What decides how `config` is judged: the prompt by the built-in template and by
/// one that prints all it is given of a rule, the wording digest, and both
/// fingerprints.
fn judged_by(config: &str) -> [String; 5] {
    let p = project(config);
    p.write("template.md", "Judge {{ rules }} over {{ files }}.\n");
    let prompt = |args: &[&str]| {
        let dump = p.path().join("prompt");
        let mut lint = passing(&p);
        lint.args(args).env("LLMLINT_MOCK_DUMP", &dump);
        lint.assert().success();
        fs::read_to_string(dump).unwrap()
    };
    [
        prompt(&[]),
        prompt(&["--prompt-template", "template.md"]),
        rule(&rule_set(&p), "errors_have_context")["digest"].to_string(),
        digest(&mut fingerprint_cmd(&p, false)),
        digest(&mut fingerprint_cmd(&p, true)),
    ]
}

#[test]
fn docs_reach_no_prompt_and_no_digest() {
    let base = judged_by(DOCUMENTED);
    assert!(base[0].contains("every logged error"), "{}", base[0]);
    assert!(!base[1].contains("Say what failed"), "{}", base[1]);
    assert_eq!(judged_by(&redocumented()), base);
    let (documented, _) = DOCUMENTED.split_once("    metadata:\n").unwrap();
    let (_, rest) = DOCUMENTED.split_once("  - name: names_are_words").unwrap();
    let undocumented = format!("{documented}  - name: names_are_words{rest}");
    assert_eq!(judged_by(&undocumented), base);

    for (at, (new, old)) in judged_by(&reworded()).iter().zip(&base).enumerate() {
        assert_ne!(new, old, "a changed description must change {at}");
    }
}

/// How `lint` came out here, kept by `llmlint fingerprint` as the README says a
/// caller may: judged only where no verdict is kept for that key.
fn lint_through_a_cache(p: &Project, runs: &Path) -> Option<i32> {
    let key = digest(&mut fingerprint_cmd(p, false));
    let verdict = p.path().join("kept").join(key);
    if let Ok(kept) = fs::read_to_string(&verdict) {
        return kept.parse().ok();
    }
    let out = passing(p)
        .env("LLMLINT_MOCK_RUNLOG", runs)
        .output()
        .unwrap();
    let code = out.status.code()?;
    fs::create_dir_all(verdict.parent().unwrap()).unwrap();
    fs::write(verdict, code.to_string()).unwrap();
    Some(code)
}

#[test]
fn an_edit_to_docs_reuses_the_verdict_and_makes_no_new_version_of_the_rule() {
    let p = project(DOCUMENTED);
    let runs = p.path().join("runs");
    fs::create_dir(&runs).unwrap();
    let judged = || fs::read_dir(&runs).unwrap().count();
    assert_eq!(lint_through_a_cache(&p, &runs), Some(0));
    assert_eq!(judged(), 1);

    p.write("llmlint.yml", &redocumented());
    assert_eq!(lint_through_a_cache(&p, &runs), Some(0));
    assert_eq!(judged(), 1, "the kept verdict still stands");

    // Judged again all the same, it is the rule it was, told of by its newest docs.
    let history = || {
        ask(
            &p,
            &["history", "rule", "errors_have_context", "--format", "json"],
        )
    };
    recorded(passing(&p));
    let rule = history();
    assert_eq!(rule["total"], 2, "{rule:#}");
    assert_eq!(rule["versions"].as_array().unwrap().len(), 1, "{rule:#}");
    assert_eq!(
        rule["definition"]["metadata"]["docs"]["title"],
        "Name the operation"
    );

    p.write("llmlint.yml", &reworded());
    assert_eq!(lint_through_a_cache(&p, &runs), Some(0));
    assert_eq!(judged(), 2, "another wording is judged");
    assert_eq!(history()["versions"].as_array().unwrap().len(), 2);
}

#[test]
fn an_override_replaces_docs_whole_or_keeps_them() {
    let p = project(
        r#"version: 1
plugins: [./team.yml]
rules:
  - name: replaced
    override: true
    metadata:
      docs:
        title: Ours
  - name: kept
    override: true
    judges: 3
    metadata: {}
  - name: added
    override: true
    metadata: { docs: { title: New } }
"#,
    );
    let theirs = "metadata: { docs: { title: Theirs, summary: { long: true } } }";
    p.write(
        "team.yml",
        &format!(
            "rules:\n  \
             - {{ name: replaced, description: \"{RULE}\", {theirs} }}\n  \
             - {{ name: kept, description: \"{RULE}\", {theirs} }}\n  \
             - {{ name: added, description: \"{RULE}\" }}\n"
        ),
    );
    let set = rule_set(&p);
    let config = ask(&p, &["config"])["config"].take();
    for (name, docs, field, line) in [
        ("replaced", json!({"title": "Ours"}), "metadata", 6),
        (
            "kept",
            json!({"title": "Theirs", "summary": {"long": true}}),
            "judges",
            11,
        ),
        ("added", json!({"title": "New"}), "metadata", 15),
    ] {
        let found = rule(&set, name);
        assert_eq!(found["metadata"], json!({"docs": docs}), "{name}");
        assert_eq!(rule(&config, name)["metadata"], found["metadata"], "{name}");
        let [change] = found["overrides"].as_array().unwrap().as_slice() else {
            panic!("{name}: {found:#}");
        };
        assert_eq!(change["field"], field, "{name}");
        assert_eq!(change["line"], line, "{name}");
        let from = change["source"]["path"].as_str().unwrap();
        assert!(from.ends_with("llmlint.yml"), "{name}: {from}");
    }

    for (name, file) in [("replaced", "llmlint.yml"), ("kept", "team.yml")] {
        let out = p
            .bare()
            .args(["where", &format!("rules.{name}.metadata")])
            .output()
            .unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        assert!(said.trim_end().ends_with(file), "{name}: {said}");
    }
}
