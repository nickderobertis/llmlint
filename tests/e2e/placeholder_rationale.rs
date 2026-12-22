//! `rationale_placeholder_pattern`: the built binary run over real config files,
//! with the judge schema it hands oneharness read back through the stand-in's
//! `LLMLINT_MOCK_DUMP_SCHEMA`. The refusal itself — oneharness re-asking the
//! judge and ending in a schema-validation error — is oneharness's to perform,
//! so the real-oneharness tier drives it (`tests/real-oneharness`).

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); these journeys drive the real freshly built llmlint binary over real config files, and the re-ask a refused rationale earns is driven against the released oneharness by the real-oneharness tier (tests/real-oneharness, `just test-oneharness`)

use llmlint::domain::config::DEFAULT_RATIONALE_PLACEHOLDER_PATTERN;

use super::fingerprint::digest;
use super::fingerprint_judgment::answering_release;
use super::*;

/// A project with one rule judged over `src/lib.rs`, the config carrying
/// `extra` (top-level YAML lines) beside its rule.
fn project(extra: &str) -> Project {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\n{extra}rules:\n  \
             - {{ name: r_one, description: \"{RULE}\" }}\n"
        ),
    );
    p.write("src/lib.rs", "// code\n");
    p
}

/// A `lint` in `p` (with `env` set) that passes, returning the judge schema it
/// sent oneharness.
fn lint_schema(p: &Project, env: &[(&str, &str)]) -> Value {
    let verdicts = p.write_verdicts(r#"{"r_one": true}"#);
    let dump = p.path().join("schema.json");
    let mut cmd = p.lint();
    cmd.env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_DUMP_SCHEMA", &dump);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.assert().success();
    serde_json::from_str(&fs::read_to_string(&dump).unwrap()).unwrap()
}

fn rationale<'a>(schema: &'a Value, rule: &str) -> &'a Value {
    &schema["properties"][rule]["properties"]["rationale"]
}

/// `config --sources` in `p` (with `env` set): the effective config and its
/// provenance.
fn config_sources(p: &Project, env: &[(&str, &str)]) -> Value {
    let mut cmd = p.bare();
    cmd.args(["config", "--sources"]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A YAML single-quoted scalar holding `s` verbatim (backslashes included).
fn yaml_str(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[test]
fn the_default_pattern_refuses_a_placeholder_rationale_unconfigured() {
    let p = project("");
    let schema = lint_schema(&p, &[]);
    let r = rationale(&schema, "r_one");
    assert_eq!(
        r["not"],
        serde_json::json!({ "pattern": DEFAULT_RATIONALE_PLACEHOLDER_PATTERN })
    );
    assert_eq!(r["minLength"], 1);
    let description = r["description"].as_str().unwrap();
    assert!(description.contains("placeholder"), "{description}");
    assert!(description.contains("is refused"), "{description}");

    // Unset stays unset in `llmlint config`: no key is added to its output.
    let v = config_sources(&p, &[]);
    assert!(
        v["config"].get("rationale_placeholder_pattern").is_none(),
        "{}",
        v["config"]
    );
    assert!(v["sources"]["settings"]
        .get("rationale_placeholder_pattern")
        .is_none());
}

#[test]
fn a_configured_pattern_reaches_the_schema_and_traces_to_its_file() {
    let p = project("rationale_placeholder_pattern: '^\\s*(WIP|later)\\s*$'\n");
    let schema = lint_schema(&p, &[]);
    assert_eq!(
        rationale(&schema, "r_one")["not"]["pattern"],
        "^\\s*(WIP|later)\\s*$"
    );

    let v = config_sources(&p, &[]);
    assert_eq!(
        v["config"]["rationale_placeholder_pattern"],
        "^\\s*(WIP|later)\\s*$"
    );
    let source = v["sources"]["settings"]["rationale_placeholder_pattern"]
        .as_str()
        .unwrap();
    assert!(source.ends_with("llmlint.yml"), "{source}");

    let out = p
        .bare()
        .args(["where", "rationale_placeholder_pattern"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .ends_with("llmlint.yml"));
}

#[test]
fn the_env_pattern_wins_over_the_file_and_traces_to_its_variable() {
    let p = project("rationale_placeholder_pattern: '^file$'\n");
    let env = [("LLMLINT_RATIONALE_PLACEHOLDER_PATTERN", "^\\s*env\\s*$")];
    let schema = lint_schema(&p, &env);
    assert_eq!(
        rationale(&schema, "r_one")["not"]["pattern"],
        "^\\s*env\\s*$"
    );

    let v = config_sources(&p, &env);
    assert_eq!(
        v["config"]["rationale_placeholder_pattern"],
        "^\\s*env\\s*$"
    );
    assert_eq!(
        v["sources"]["settings"]["rationale_placeholder_pattern"],
        "env:LLMLINT_RATIONALE_PLACEHOLDER_PATTERN"
    );
}

#[test]
fn the_root_pattern_wins_over_a_plugins() {
    let p = project("plugins:\n  - ./team.yml\nrationale_placeholder_pattern: '^root$'\n");
    p.write(
        "team.yml",
        &format!(
            "rationale_placeholder_pattern: '^plugin$'\nrules:\n  \
             - {{ name: team_rule, description: \"{RULE}\" }}\n"
        ),
    );
    let schema = lint_schema(&p, &[]);
    // The plugin's rule is judged under the root's pattern too: one session
    // setting, not a per-rule one.
    for rule in ["r_one", "team_rule"] {
        assert_eq!(
            rationale(&schema, rule)["not"]["pattern"],
            "^root$",
            "{rule}"
        );
    }
    let v = config_sources(&p, &[]);
    let source = v["sources"]["settings"]["rationale_placeholder_pattern"]
        .as_str()
        .unwrap();
    assert!(source.ends_with("llmlint.yml"), "{source}");

    // A root that leaves it unset takes the plugin's.
    let bare = project("plugins:\n  - ./team.yml\n");
    bare.write(
        "team.yml",
        "rationale_placeholder_pattern: '^plugin$'\nrules: []\n",
    );
    let schema = lint_schema(&bare, &[]);
    assert_eq!(rationale(&schema, "r_one")["not"]["pattern"], "^plugin$");
}

#[test]
fn the_nearest_config_to_the_working_directory_wins_over_an_ancestors() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        "rationale_placeholder_pattern: '^ancestor$'\n",
    );
    p.write(
        "sub/llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
             - {{ name: r_one, description: \"{RULE}\" }}\n"
        ),
    );
    p.write("sub/src/lib.rs", "// code\n");
    let verdicts = p.write_verdicts(r#"{"r_one": true}"#);
    let schema_from_sub = |dump: &str| {
        let dump = p.path().join(dump);
        p.lint()
            .current_dir(p.path().join("sub"))
            .env("LLMLINT_MOCK_VERDICTS", &verdicts)
            .env("LLMLINT_MOCK_DUMP_SCHEMA", &dump)
            .assert()
            .success();
        let schema: Value = serde_json::from_str(&fs::read_to_string(&dump).unwrap()).unwrap();
        schema
    };
    // The nearer config leaves it unset: the ancestor's applies.
    let schema = schema_from_sub("ancestor.json");
    assert_eq!(rationale(&schema, "r_one")["not"]["pattern"], "^ancestor$");

    // The nearer config sets it: the nearer one wins.
    p.write(
        "sub/llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrationale_placeholder_pattern: '^near$'\n\
             rules:\n  - {{ name: r_one, description: \"{RULE}\" }}\n"
        ),
    );
    let schema = schema_from_sub("near.json");
    assert_eq!(rationale(&schema, "r_one")["not"]["pattern"], "^near$");
}

#[test]
fn the_empty_pattern_turns_the_refusal_off() {
    let p = project("rationale_placeholder_pattern: \"\"\n");
    let schema = lint_schema(&p, &[]);
    assert_eq!(
        rationale(&schema, "r_one"),
        &serde_json::json!({
            "type": "string",
            "minLength": 1,
            "description": "Terse, evidence-citing justification for `holds`, written before the verdict."
        })
    );
    assert!(!schema.to_string().contains("\"not\""));
}

#[test]
fn a_rule_without_a_rationale_has_no_refusal() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
             - {{ name: r_one, description: \"{RULE}\", rationale: false }}\n  \
             - {{ name: r_two, description: \"{RULE}\" }}\n"
        ),
    );
    p.write("src/lib.rs", "// code\n");
    let verdicts = p.write_verdicts(r#"{"r_one": true, "r_two": true}"#);
    let dump = p.path().join("schema.json");
    p.lint()
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_DUMP_SCHEMA", &dump)
        .assert()
        .success();
    let schema: Value = serde_json::from_str(&fs::read_to_string(&dump).unwrap()).unwrap();
    let off = &schema["properties"]["r_one"];
    assert!(off["properties"].get("rationale").is_none());
    assert!(!off.to_string().contains("\"not\""), "{off}");
    // Its neighbour in the same batch still refuses a placeholder.
    assert_eq!(
        rationale(&schema, "r_two")["not"]["pattern"],
        DEFAULT_RATIONALE_PLACEHOLDER_PATTERN
    );

    // Session-wide `--no-rationales`: no rule carries the refusal.
    let dump = p.path().join("schema-off.json");
    p.lint()
        .arg("--no-rationales")
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_DUMP_SCHEMA", &dump)
        .assert()
        .success();
    let schema = fs::read_to_string(&dump).unwrap();
    assert!(!schema.contains("rationale"), "{schema}");
    assert!(!schema.contains("\"not\""), "{schema}");
}

#[test]
fn an_invalid_pattern_stops_lint_validate_and_config_before_any_judge() {
    let p = project("rationale_placeholder_pattern: '^(unclosed'\n");
    let spawns = p.path().join("spawns");
    let names_it = || {
        predicate::str::contains("rationale_placeholder_pattern")
            .and(predicate::str::contains("^(unclosed"))
            .and(predicate::str::contains("not a valid regular expression"))
    };
    p.lint()
        .env("LLMLINT_MOCK_SPAWNLOG", &spawns)
        .assert()
        .code(2)
        .stderr(names_it());
    assert_eq!(harness_spawns(&spawns), 0, "the judge harness was spawned");
    p.validate().assert().code(2).stderr(names_it());
    p.bare().arg("config").assert().code(2).stderr(names_it());

    // An env-set value is refused just the same, over a valid file.
    let ok = project("");
    let spawns = ok.path().join("spawns");
    ok.lint()
        .env("LLMLINT_MOCK_SPAWNLOG", &spawns)
        .env("LLMLINT_RATIONALE_PLACEHOLDER_PATTERN", "[unclosed")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("rationale_placeholder_pattern"))
        .stderr(predicate::str::contains("[unclosed"));
    assert_eq!(harness_spawns(&spawns), 0, "the judge harness was spawned");
    // `fingerprint` describes no judge `lint` would refuse to start.
    ok.bare()
        .arg("fingerprint")
        .arg("--oneharness-bin")
        .arg(mock_path())
        .env("LLMLINT_RATIONALE_PLACEHOLDER_PATTERN", "[unclosed")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("rationale_placeholder_pattern"));
}

#[test]
fn fingerprint_moves_with_the_pattern_but_not_its_spelling() {
    let fingerprint = |p: &Project| {
        let mut c = p.bare();
        c.arg("fingerprint")
            .arg("--oneharness-bin")
            .arg(mock_path());
        digest(&mut c)
    };
    let unset = project("");
    let spelled = project(&format!(
        "rationale_placeholder_pattern: {}\n",
        yaml_str(DEFAULT_RATIONALE_PLACEHOLDER_PATTERN)
    ));
    let other = project("rationale_placeholder_pattern: '^\\s*WIP\\s*$'\n");
    let off = project("rationale_placeholder_pattern: \"\"\n");

    // The checkouts differ only in where they live and in this setting.
    let base = fingerprint(&unset);
    assert_eq!(fingerprint(&spelled), base, "spelling out the default");
    assert_ne!(fingerprint(&other), base, "a different pattern");
    assert_ne!(fingerprint(&off), base, "the check turned off");

    // `--judgment` hashes it as a judgment input as well.
    let judgment = |p: &Project| {
        let mut c = p.bare();
        c.args(["fingerprint", "--judgment"])
            .arg("--oneharness-bin")
            .arg(mock_path())
            // `--judgment` needs a release that reports `answer_settings`.
            .env("LLMLINT_MOCK_VERSION", answering_release());
        digest(&mut c)
    };
    let base = judgment(&unset);
    assert_eq!(judgment(&spelled), base);
    assert_ne!(judgment(&other), base);
}
