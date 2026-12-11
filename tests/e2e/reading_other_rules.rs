//! Journeys for the outputs a tool judging code written under other rules
//! reads (llmlint-test does): `lint --unknown-rule-ignores warn` and its JSON
//! report's top-level `warnings` array, `config --sources`'s `local_files`, and
//! `fingerprint --format json`. The `warnings` array is a contract with
//! llmlint-test, whose own e2e suite reads it from this same binary.

// llmlint: ignore-file[e2e_not_mocked] every journey drives the built llmlint binary as a subprocess over real temp projects; only the oneharness subprocess, the paid model boundary, is the repository's mock-oneharness fixture (AGENTS.md: "only the oneharness subprocess is stood in"), and the real oneharness is driven by the real-oneharness and live projects

use super::*;

/// A project whose `src/old.rs` carries an inline ignore naming `gone_rule`,
/// which no config declares (it was renamed away), above a line the declared
/// `r` rule fails on.
fn project_with_a_stale_ignore() -> (Project, PathBuf) {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
             - {{ name: r, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "src/old.rs",
        "// llmlint: ignore[gone_rule, r] written under the old rule set\n\
         fn bad() {}\n\
         // llmlint: ignore-block[gone_rule] retired with its rule\n\
         fn also() {}\n\
         // llmlint: ignore-end[gone_rule]\n",
    );
    let verdicts = p.write_verdicts(
        r#"{"r": {"holds": false, "violations": [
            {"file": "src/old.rs", "line": 4, "message": "breaks r"}]}}"#,
    );
    (p, verdicts)
}

fn json_report(out: &std::process::Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "not a JSON report ({e}):\n{}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn warn_lists_an_ignore_naming_an_undeclared_rule_and_suppresses_nothing() {
    let (p, verdicts) = project_with_a_stale_ignore();
    let out = p
        .lint()
        .args(["--unknown-rule-ignores", "warn", "--format", "json"])
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .output()
        .unwrap();
    // Not a refusal (2): the run went on and `r` was judged and failed, its
    // violation inside the `gone_rule` block still reported.
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = json_report(&out);
    assert_eq!(
        report["warnings"],
        serde_json::json!([
            {"kind": "unknown-rule-ignore", "path": "src/old.rs", "line": 1, "rule": "gone_rule"},
            {"kind": "unknown-rule-ignore", "path": "src/old.rs", "line": 3, "rule": "gone_rule"},
            {"kind": "unknown-rule-ignore", "path": "src/old.rs", "line": 5, "rule": "gone_rule"},
        ])
    );
    let r = &report["rules"][0];
    assert_eq!(r["name"], "r");
    assert_eq!(r["outcome"], "fail");
    assert_eq!(r["violations"][0]["line"], 4, "{r}");

    // The human report names each one on stderr and keeps stdout the report.
    let out = p
        .lint()
        .args(["--unknown-rule-ignores", "warn"])
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "warning: src/old.rs:3: ignore directive names rule \"gone_rule\", which no \
             loaded config declares; it suppresses nothing"
        ),
        "{err}"
    );
}

#[test]
fn the_default_still_refuses_an_ignore_naming_an_undeclared_rule() {
    let (p, verdicts) = project_with_a_stale_ignore();
    for mode in [None, Some("error")] {
        let mut cmd = p.lint();
        if let Some(mode) = mode {
            cmd.args(["--unknown-rule-ignores", mode]);
        }
        let out = cmd
            .env("LLMLINT_MOCK_VERDICTS", &verdicts)
            .env("LLMLINT_MOCK_RUNLOG", p.path().join("runs"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{mode:?}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("src/old.rs:1: unknown rule \"gone_rule\""),
            "{err}"
        );
        assert!(!p.path().join("runs").exists(), "no judge ran");
    }
    // A clean report still carries the array, empty.
    p.write("src/old.rs", "fn fine() {}\n");
    let out = p.lint().args(["--format", "json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(json_report(&out)["warnings"], serde_json::json!([]));
}

#[test]
fn warn_still_refuses_a_malformed_block_naming_an_undeclared_rule() {
    let (p, verdicts) = project_with_a_stale_ignore();
    p.write(
        "src/old.rs",
        "// llmlint: ignore-block[gone_rule] opened\n\
         // llmlint: ignore-block[gone_rule] reopened\n\
         fn bad() {}\n\
         // llmlint: ignore-end[gone_rule]\n\
         // llmlint: ignore-end[gone_rule]\n\
         // llmlint: ignore-block[old_rule] never closed\n",
    );
    let out = p
        .lint()
        .args(["--unknown-rule-ignores", "warn", "--format", "json"])
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_RUNLOG", p.path().join("runs"))
        .output()
        .unwrap();
    // A malformed directive is refused whatever rule it names: an exit-2
    // boundary error before any judge runs.
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    for expected in [
        "src/old.rs:2: rule \"gone_rule\" already has an open ignore-block at line 1",
        "src/old.rs:5: ignore-end for rule \"gone_rule\" with no open ignore-block above it",
        "src/old.rs:6: unclosed ignore-block for rule \"old_rule\"",
    ] {
        assert!(err.contains(expected), "{expected}\n{err}");
    }
    assert!(!p.path().join("runs").exists(), "no judge ran");
}

#[test]
fn warn_is_set_by_the_environment_and_the_config_with_the_flag_winning() {
    let (p, verdicts) = project_with_a_stale_ignore();
    let code = |cmd: &mut Command| cmd.output().unwrap().status.code();
    // Environment layer.
    assert_eq!(
        code(
            p.lint()
                .env("LLMLINT_MOCK_VERDICTS", &verdicts)
                .env("LLMLINT_UNKNOWN_RULE_IGNORES", "warn")
        ),
        Some(1)
    );
    // The flag wins over the environment.
    assert_eq!(
        code(
            p.lint()
                .args(["--unknown-rule-ignores", "error"])
                .env("LLMLINT_MOCK_VERDICTS", &verdicts)
                .env("LLMLINT_UNKNOWN_RULE_IGNORES", "warn")
        ),
        Some(2)
    );
    // A malformed value is a boundary error naming the variable.
    let out = p
        .lint()
        .env("LLMLINT_UNKNOWN_RULE_IGNORES", "loud")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("LLMLINT_UNKNOWN_RULE_IGNORES"));
    // So is a malformed flag value, refused before anything runs.
    let out = p
        .lint()
        .args(["--unknown-rule-ignores", "loud"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("--unknown-rule-ignores"));
    // Config layer, which the environment overrides.
    let config = fs::read_to_string(p.path().join("llmlint.yml")).unwrap();
    p.write(
        "llmlint.yml",
        &config.replace("version: 1\n", "version: 1\nunknown_rule_ignores: warn\n"),
    );
    assert_eq!(
        code(p.lint().env("LLMLINT_MOCK_VERDICTS", &verdicts)),
        Some(1)
    );
    assert_eq!(
        code(
            p.lint()
                .env("LLMLINT_MOCK_VERDICTS", &verdicts)
                .env("LLMLINT_UNKNOWN_RULE_IGNORES", "error")
        ),
        Some(2)
    ); // And a malformed config value, which names the key.
    p.write(
        "llmlint.yml",
        &config.replace("version: 1\n", "version: 1\nunknown_rule_ignores: loud\n"),
    );
    let out = p.lint().output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unknown_rule_ignores"),
        "{out:?}"
    );
}

#[test]
fn config_sources_lists_a_rules_file_once_per_config_naming_it() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nplugins:\n  - ./rules/a.yml\n  - ./rules/b.yml\nrules:\n  \
             - {{ name: root_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "rules/a.yml",
        &format!("rules:\n  - {{ name: a_rule, description: \"{RULE}\" }}\n"),
    );
    p.write(
        "rules/b.yml",
        &format!(
            "plugins:\n  - ./a.yml\nrules:\n  - {{ name: b_rule, description: \"{RULE}\" }}\n"
        ),
    );
    let out = p.bare().args(["config", "--sources"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let listed = report["local_files"].as_array().expect("local_files");
    let named = |file: &Value, rel: &str| {
        file.as_str()
            .is_some_and(|path| Path::new(path).ends_with(rel))
    };
    // `a.yml`, loaded once, is listed under both configs that name it, each
    // with its own reference as written.
    let a: Vec<(&Value, &Value)> = listed
        .iter()
        .filter(|f| named(&f["path"], "rules/a.yml"))
        .map(|f| (&f["reference"], &f["referenced_by"]))
        .collect();
    assert_eq!(a.len(), 2, "{listed:?}");
    assert_eq!(a[0].0, "./rules/a.yml");
    assert!(named(a[0].1, "llmlint.yml"), "{listed:?}");
    assert_eq!(a[1].0, "./a.yml");
    assert!(named(a[1].1, "rules/b.yml"), "{listed:?}");
    assert_eq!(
        listed.len(),
        4,
        "the config, b.yml and a.yml twice: {listed:?}"
    );
    // Its rule is declared once: a rule declared twice would refuse the load.
    let out = p.bare().arg("config").output().unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn config_sources_lists_every_local_file_the_load_read() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nplugins:\n  - ./rules/team.yml\nrules:\n  \
             - {{ name: root_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "rules/team.yml",
        &format!("rules:\n  - {{ name: team_rule, description: \"{RULE}\" }}\n"),
    );
    p.write(
        "svc/llmlint.yml",
        &format!(
            "plugins:\n  - ../rules/svc.yml\nrules:\n  \
             - {{ name: svc_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "rules/svc.yml",
        &format!("rules:\n  - {{ name: svc_team_rule, description: \"{RULE}\" }}\n"),
    );
    let out = p.bare().args(["config", "--sources"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let root = fs::canonicalize(p.path()).unwrap_or_else(|_| p.path().to_path_buf());
    // Whether a reported path is `rel` in the project, by components: Windows
    // reports may mix `\\` and `/`, and a temp dir's short or canonical name.
    let is_at = |reported: &Value, rel: &str| {
        reported
            .as_str()
            .is_some_and(|s| Path::new(s) == p.path().join(rel) || Path::new(s) == root.join(rel))
    };
    let listed = report["local_files"]
        .as_array()
        .expect("local_files")
        .clone();
    let find = |rel: &str| {
        listed
            .iter()
            .find(|f| is_at(&f["path"], rel))
            .unwrap_or_else(|| panic!("{rel} not listed in {listed:?}"))
            .clone()
    };
    let config = find("llmlint.yml");
    assert_eq!(config["kind"], "config");
    assert_eq!(config["discovered"], true);
    assert!(config.get("referenced_by").is_none(), "{config}");
    assert_eq!(find("svc/llmlint.yml")["discovered"], true);
    let team = find("rules/team.yml");
    assert_eq!(team["kind"], "plugin");
    assert!(team.get("discovered").is_none(), "{team}");
    assert_eq!(team["reference"], "./rules/team.yml");
    assert_eq!(team["referenced_by"], config["path"]);
    let svc = find("rules/svc.yml");
    assert_eq!(svc["reference"], "../rules/svc.yml");
    assert_eq!(svc["referenced_by"], find("svc/llmlint.yml")["path"]);
    assert_eq!(listed.len(), 4, "{listed:?}");
    assert_eq!(
        report["config_names"],
        serde_json::json!([
            "llmlint.yml",
            "llmlint.yaml",
            ".llmlint.yml",
            ".llmlint.yaml"
        ])
    );

    // A config named by `--config` is listed as not discovered, with the
    // local files it loads, and nothing nested is.
    let out = p
        .bare()
        .args(["config", "--sources", "--config", "svc/llmlint.yml"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let explicit: Value = serde_json::from_slice(&out.stdout).unwrap();
    let explicit = explicit["local_files"].as_array().expect("local_files");
    assert_eq!(explicit.len(), 2, "{explicit:?}");
    let named = explicit
        .iter()
        .find(|f| f["kind"] == "config")
        .expect("the named config");
    assert!(is_at(&named["path"], "svc/llmlint.yml"), "{named}");
    assert_eq!(named["discovered"], false);
    let loaded = explicit
        .iter()
        .find(|f| f["kind"] == "plugin")
        .expect("the rules file it loads");
    assert_eq!(loaded["reference"], "../rules/svc.yml");
    assert_eq!(loaded["referenced_by"], named["path"]);

    // Without `--sources` the report is unchanged.
    let out = p.bare().arg("config").output().unwrap();
    let plain: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(plain.get("local_files").is_none());
}

#[test]
fn fingerprint_json_names_every_oneharness_config_file_beside_the_digest() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\noneharness:\n  config: [harness/named.toml]\nrules:\n  \
             - {{ name: r, description: \"{RULE}\" }}\n"
        ),
    );
    p.write("harness/base.toml", "model = \"base-model\"\n");
    p.write("harness/named.toml", "extends = \"base.toml\"\n");
    let fingerprint = |format: Option<&str>| {
        let mut c = p.bare();
        c.arg("fingerprint")
            .arg("--oneharness-bin")
            .arg(mock_path());
        if let Some(format) = format {
            c.args(["--format", format]);
        }
        let out = c.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let plain = fingerprint(None);
    assert_eq!(fingerprint(Some("human")), plain);
    let report: Value = serde_json::from_str(&fingerprint(Some("json"))).unwrap();
    assert_eq!(report["fingerprint"], plain.trim());
    let files: Vec<String> = report["oneharness_config_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().replace('\\', "/"))
        .collect();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files[0].ends_with("harness/base.toml"), "{files:?}");
    assert!(files[1].ends_with("harness/named.toml"), "{files:?}");
    assert!(
        files.iter().all(|f| Path::new(f).is_absolute()),
        "{files:?}"
    );

    // A discovered oneharness.toml is listed too, and the `ONEHARNESS_*`
    // environment, which is no file, is not.
    p.write(
        "llmlint.yml",
        &format!("version: 1\nrules:\n  - {{ name: r, description: \"{RULE}\" }}\n"),
    );
    p.write("oneharness.toml", "model = \"m\"\n");
    let mut c = p.bare();
    c.args(["fingerprint", "--format", "json", "--oneharness-bin"])
        .arg(mock_path())
        .env("ONEHARNESS_MODEL", "from-env");
    let out = c.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let files = report["oneharness_config_files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].as_str().unwrap().ends_with("oneharness.toml"));
}
