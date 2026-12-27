//! `llmlint fingerprint --judgment`: the built binary run against real config
//! files on disk, with only oneharness replaced by the stand-in harness, whose
//! `config` report carries oneharness 0.38.2's `answer_settings` when it reports
//! that release or later (the real-oneharness tier holds that report to the
//! released binary).

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); the journeys drive the real freshly built llmlint binary over real config files, and the real `answer_settings` it reads is driven by the real-oneharness tier (tests/real-oneharness, `just test-oneharness`)

use std::fs;

use llmlint::io::oneharness::{format_version, ANSWER_SETTINGS_MIN_VERSION};

use super::fingerprint::{digest, failure};
use super::*;

/// The first oneharness release reporting `answer_settings`.
pub(super) fn answering_release() -> String {
    format_version(ANSWER_SETTINGS_MIN_VERSION)
}

/// A judge reaching two candidates: `claude-code`, and `codex` through its
/// `fast` variant.
const HARNESS: &str = "harnesses = [\"claude-code\", \"codex:fast\"]\nmode = \"read-only\"\n\n\
                       [harness.codex]\nmodel = \"gpt-5\"\n\n\
                       [harness.codex.variant.fast]\nreasoning = \"low\"\n";

/// A project with one local rule, one local plugin and `harness` as its
/// discovered `oneharness.toml` (none when empty).
fn project(harness: &str) -> Project {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nplugins:\n  - ./team.yml\nrules:\n  \
             - {{ name: local_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "team.yml",
        &format!("rules:\n  - {{ name: team_rule, description: \"{RULE}\" }}\n"),
    );
    p.write("src/lib.rs", "// code\n");
    if !harness.is_empty() {
        p.write("oneharness.toml", harness);
    }
    p
}

/// `llmlint fingerprint` in `p` against the stand-in harness reporting the
/// first release with `answer_settings`; `--judgment` when `judgment`.
pub(super) fn fingerprint_cmd(p: &Project, judgment: bool) -> Command {
    let mut c = p.bare();
    c.arg("fingerprint")
        .arg("--oneharness-bin")
        .arg(mock_path())
        .env("LLMLINT_MOCK_VERSION", answering_release());
    if judgment {
        c.arg("--judgment");
    }
    c
}

fn judgment(p: &Project) -> Command {
    fingerprint_cmd(p, true)
}

fn full(p: &Project) -> Command {
    fingerprint_cmd(p, false)
}

/// Each `(what, harness)` is a routing-only edit of [`HARNESS`]: the judgment
/// digest must not move, while the default digest — the replay key, which
/// covers routing — must, so each edit is a real difference in what oneharness
/// resolves.
#[test]
fn routing_only_harness_changes_keep_the_judgment_digest() {
    let base = project(HARNESS);
    let judged = digest(&mut judgment(&base));
    let replayed = digest(&mut full(&base));
    assert_ne!(judged, replayed, "the two digests are different material");
    let edits: [(&str, String); 5] = [
        (
            "an added unset_env entry",
            format!("{HARNESS}unset_env = [\"OPENAI_API_KEY\"]\n"),
        ),
        ("a changed billing", format!("{HARNESS}billing = \"api-key\"\n")),
        (
            "a variant the chain does not reach",
            format!(
                "{HARNESS}\n[harness.codex.variant.unused]\nmodel = \"other\"\nreasoning = \"high\"\n"
            ),
        ),
        (
            "a reordered chain",
            HARNESS.replace(
                "[\"claude-code\", \"codex:fast\"]",
                "[\"codex:fast\", \"claude-code\"]",
            ),
        ),
        (
            "a confidentiality domain declared and not selected",
            format!(
                "{HARNESS}\n[domains.beta]\nroot = \"/srv/beta\"\nkey = {{ file = \"/keys/beta.key\" }}\n\
                 billing = \"api-key\"\n"
            ),
        ),
    ];
    for (what, harness) in edits {
        let p = project(&harness);
        assert_ne!(
            digest(&mut full(&p)),
            replayed,
            "{what} must reach the default digest"
        );
        assert_eq!(digest(&mut judgment(&p)), judged, "{what}");
    }

    // A routing override from the environment leaves it; an answer override
    // (which `answer_settings` reflects) moves it.
    assert_eq!(
        digest(judgment(&base).env("ONEHARNESS_TIMEOUT", "900")),
        judged,
        "ONEHARNESS_TIMEOUT routes the judge"
    );
    assert_ne!(
        digest(judgment(&base).env("ONEHARNESS_MODE", "plan")),
        judged,
        "ONEHARNESS_MODE is an answer setting"
    );
}

#[test]
fn llmlint_s_and_oneharness_s_versions_leave_the_judgment_digest_alone() {
    let p = project(HARNESS);
    let judged = digest(&mut judgment(&p));
    let replayed = digest(&mut full(&p));
    for version in ["0.38.3", "0.41.0"] {
        assert_eq!(
            digest(judgment(&p).env("LLMLINT_MOCK_VERSION", version)),
            judged,
            "oneharness {version}"
        );
        assert_ne!(
            digest(full(&p).env("LLMLINT_MOCK_VERSION", version)),
            replayed,
            "the default digest keeps oneharness {version}"
        );
    }
    // llmlint's own version is held out by the `fingerprint-version` project,
    // which builds a second llmlint (`just test-fingerprint-version`).
}

/// The same answer settings from configuration files at different paths, from
/// a different `extends` layering, and selected by `oneharness.config`, by
/// `--oneharness-config` and by `LLMLINT_ONEHARNESS_CONFIG`: one judgment
/// digest, though the files `--format json` lists differ.
#[test]
fn where_the_harness_configuration_lives_leaves_the_judgment_digest_alone() {
    let discovered = project(HARNESS);
    let judged = digest(&mut judgment(&discovered));

    let layered = project(
        "extends = \"harness/base.toml\"\nharnesses = [\"claude-code\", \"codex:fast\"]\n\n\
         [harness.codex.variant.fast]\nreasoning = \"low\"\n",
    );
    layered.write(
        "harness/base.toml",
        "mode = \"read-only\"\n\n[harness.codex]\nmodel = \"gpt-5\"\n",
    );
    assert_eq!(
        digest(&mut judgment(&layered)),
        judged,
        "an extends layering"
    );

    let named = project("");
    named.write("harness/judge.toml", HARNESS);
    named.write("elsewhere/deeper/judge.toml", HARNESS);
    assert_eq!(
        digest(judgment(&named).args(["--oneharness-config", "harness/judge.toml"])),
        judged,
        "--oneharness-config"
    );
    assert_eq!(
        digest(judgment(&named).env("LLMLINT_ONEHARNESS_CONFIG", "harness/judge.toml")),
        judged,
        "LLMLINT_ONEHARNESS_CONFIG"
    );
    assert_eq!(
        digest(judgment(&named).args(["--oneharness-config", "elsewhere/deeper/judge.toml"])),
        judged,
        "a file at another path"
    );
    let cfg = fs::read_to_string(named.path().join("llmlint.yml")).unwrap();
    named.write(
        "llmlint.yml",
        &format!("oneharness:\n  config: [\"harness/judge.toml\"]\n{cfg}"),
    );
    assert_eq!(digest(&mut judgment(&named)), judged, "oneharness.config");

    // The resolved files are listed beside the digest, never part of it.
    let listed = |p: &Project, extra: &[&str]| -> (String, Vec<String>) {
        let out = judgment(p)
            .args(["--format", "json"])
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let files = report["oneharness_config_files"]
            .as_array()
            .unwrap_or_else(|| panic!("{report}"))
            .iter()
            .map(|f| f.as_str().unwrap().to_string())
            .collect();
        (report["fingerprint"].as_str().unwrap().to_string(), files)
    };
    let (from_layered, layered_files) = listed(&layered, &[]);
    let (from_elsewhere, elsewhere_files) = listed(
        &named,
        &["--oneharness-config", "elsewhere/deeper/judge.toml"],
    );
    assert_eq!(from_layered, judged);
    assert_eq!(from_elsewhere, judged);
    assert_eq!(layered_files.len(), 2, "{layered_files:?}");
    assert_eq!(elsewhere_files.len(), 2, "{elsewhere_files:?}");
    assert_ne!(layered_files, elsewhere_files);
}

/// What the judge is asked, and the settings oneharness reports can change its
/// answer, each move the judgment digest, one at a time.
#[test]
fn what_the_judge_is_asked_changes_the_judgment_digest() {
    let p = project(HARNESS);
    let base = digest(&mut judgment(&p));
    let mut seen = vec![("baseline", base.clone())];
    let mut differs = |what: &'static str, d: String| {
        for (other, prior) in &seen {
            assert_ne!(&d, prior, "{what} printed the same digest as {other}");
        }
        seen.push((what, d));
    };

    let cfg = fs::read_to_string(p.path().join("llmlint.yml")).unwrap();
    p.write(
        "llmlint.yml",
        &cfg.replace(RULE, "true when tidy; false otherwise."),
    );
    differs("a changed rule", digest(&mut judgment(&p)));
    p.write("llmlint.yml", &cfg);
    assert_eq!(digest(&mut judgment(&p)), base, "restoring it restores it");

    p.write(
        "llmlint.yml",
        &cfg.replace("[\"src/**\"]", "[\"src/**\", \"lib/**\"]"),
    );
    differs("a changed effective config", digest(&mut judgment(&p)));
    p.write("llmlint.yml", &cfg);

    p.write("template.md", "Judge {{ rules }} over {{ files }}.\n");
    differs(
        "a prompt template",
        digest(judgment(&p).args(["--prompt-template", "template.md"])),
    );
    p.write(
        "template.md",
        "Judge {{ rules }} closely over {{ files }}.\n",
    );
    differs(
        "a changed prompt template",
        digest(judgment(&p).args(["--prompt-template", "template.md"])),
    );

    differs(
        "--max-prompt-chars",
        digest(judgment(&p).args(["--max-prompt-chars", "50000"])),
    );
    // Rationales are on by default: the flag written out is the same judge,
    // turning them off another.
    assert_eq!(digest(judgment(&p).arg("--rationales")), base);
    differs(
        "--no-rationales",
        digest(judgment(&p).arg("--no-rationales")),
    );
    differs("--model", digest(judgment(&p).args(["--model", "m-1"])));

    p.write("oneharness.toml", &HARNESS.replace("gpt-5", "gpt-6"));
    differs("a candidate's model", digest(&mut judgment(&p)));
    p.write(
        "oneharness.toml",
        &HARNESS.replace("reasoning = \"low\"", "reasoning = \"high\""),
    );
    differs("a candidate's reasoning", digest(&mut judgment(&p)));
    p.write(
        "oneharness.toml",
        &HARNESS.replace("mode = \"read-only\"", "mode = \"plan\""),
    );
    differs("a candidate's mode", digest(&mut judgment(&p)));
    p.write(
        "oneharness.toml",
        &format!("{HARNESS}args = [\"--max-turns\", \"6\"]\n"),
    );
    differs("a candidate's args", digest(&mut judgment(&p)));
    p.write("oneharness.toml", HARNESS);
    assert_eq!(digest(&mut judgment(&p)), base);
}

#[test]
fn a_plugin_resolving_to_a_newer_version_changes_the_judgment_digest() {
    let (p, origin, cache) = project_with_pinned_plugin("shared_rule", "1.2");
    let run = || {
        let mut c = judgment(&p);
        c.env("LLMLINT_CACHE_DIR", &cache)
            .env("LLMLINT_PLUGIN_TTL", "0");
        digest(&mut c)
    };
    let first = run();
    assert_eq!(run(), first);
    publish(&origin, "shared_rule", "1.4");
    assert_ne!(run(), first, "the same rule at a newer fetched version");
}

#[test]
fn json_output_carries_the_judgment_digest() {
    let p = project(HARNESS);
    let judged = digest(&mut judgment(&p));
    let out = judgment(&p).args(["--format", "json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let keys: Vec<&String> = report.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["fingerprint", "oneharness_config_files"], "{report}");
    assert_eq!(report["fingerprint"], judged.as_str());
}

#[test]
fn a_oneharness_without_answer_settings_fails_naming_the_release_needed() {
    let p = project(HARNESS);
    // The stand-in reports llmlint's floor by default: a release older than the
    // `answer_settings` report, which `fingerprint` alone still accepts.
    digest(
        p.bare()
            .args(["fingerprint", "--oneharness-bin"])
            .arg(mock_path()),
    );
    let mut c = p.bare();
    c.args(["fingerprint", "--judgment", "--oneharness-bin"])
        .arg(mock_path());
    let msg = failure(&mut c);
    assert!(msg.contains("answer_settings"), "{msg}");
    assert!(
        msg.contains(&format!("oneharness >= {}", answering_release())),
        "{msg}"
    );
    let out = p
        .bare()
        .args([
            "fingerprint",
            "--judgment",
            "--format",
            "json",
            "--oneharness-bin",
        ])
        .arg(mock_path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn a_malformed_answer_settings_report_is_refused_by_name() {
    let p = project(HARNESS);
    // Each is not a list of `{harness, model, settings}` candidates, so it is
    // refused naming the entry rather than hashed as a judge.
    for answer in [
        r#"[]"#,
        r#"{}"#,
        r#"{"candidates": {}}"#,
        r#"{"candidates": [{"harness": 1, "model": null, "settings": {}}]}"#,
        r#"{"candidates": [{"harness": "codex", "model": 5, "settings": {}}]}"#,
        r#"{"candidates": [{"harness": "codex", "model": "m"}]}"#,
        r#"{"candidates": [{"harness": "codex", "model": "m", "settings": []}]}"#,
    ] {
        let reply = format!(r#"{{"config_files": [], "answer_settings": {answer}}}"#);
        let msg = failure(judgment(&p).env("LLMLINT_MOCK_CONFIG_REPLY", &reply));
        assert!(msg.contains("`answer_settings`"), "{answer}: {msg}");
        // The default digest reads the same report and refuses it too.
        let msg = failure(full(&p).env("LLMLINT_MOCK_CONFIG_REPLY", &reply));
        assert!(msg.contains("`answer_settings`"), "{answer}: {msg}");
    }
    // A well-formed one with a `null` model is admitted.
    let reply = r#"{"config_files": [], "answer_settings": {"candidates": [{"harness": "codex", "model": null, "settings": {}}]}}"#;
    digest(judgment(&p).env("LLMLINT_MOCK_CONFIG_REPLY", reply));
}

/// The stand-in's `config` report for `p` at the first answering release,
/// changed by `edit` before llmlint reads it.
fn answering_report(p: &Project, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let out = std::process::Command::new(mock_path())
        .args(["config", "--format", "json", "--cwd"])
        .arg(p.path())
        .env_remove("ONEHARNESS_CONFIG")
        .env("LLMLINT_MOCK_VERSION", answering_release())
        .output()
        .unwrap();
    let mut report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    edit(&mut report);
    report.to_string()
}

/// oneharness ships new report fields in patch releases beside an unchanged
/// report (0.38.2's `answer_settings` kept its `schema_version`), so an entry
/// llmlint does not know is read, not refused: both digests print, the default
/// one hashes a plain entry as reported (so it moves when that entry does, and
/// only then), and `--judgment`, which reads only `answer_settings`, ignores
/// it. A setting llmlint knows of the wrong shape is still refused by name.
#[test]
fn a_report_entry_a_newer_oneharness_adds_is_read_not_refused() {
    let p = project(HARNESS);
    let with = |cmd: fn(&Project) -> Command, edit: fn(&mut serde_json::Value)| {
        digest(cmd(&p).env("LLMLINT_MOCK_CONFIG_REPLY", answering_report(&p, edit)))
    };
    let full_base = with(full, |_| {});
    let judgment_base = with(judgment, |_| {});

    let added = with(full, |r| {
        r["run_policy"] = serde_json::json!({"retries": 3})
    });
    assert_ne!(added, full_base, "an unknown plain entry is hashed");
    assert_eq!(
        with(full, |r| r["run_policy"] =
            serde_json::json!({"retries": 3})),
        added,
        "one report is one digest"
    );
    assert_ne!(
        with(full, |r| r["run_policy"] =
            serde_json::json!({"retries": 4})),
        added,
        "the entry's content is hashed as reported"
    );
    // A setting-shaped one is a setting: its value counts, its source does not.
    let flag =
        with(
            full,
            |r| r["new_flag"] = serde_json::json!({"value": true, "source": "/a/oneharness.toml"}),
        );
    assert_ne!(flag, full_base);
    assert_eq!(
        with(full, |r| {
            r["new_flag"] = serde_json::json!({"value": true, "source": "/b/oneharness.toml"})
        }),
        flag
    );
    assert_eq!(
        with(judgment, |r| {
            r["run_policy"] = serde_json::json!({"retries": 3});
            r["new_flag"] = serde_json::json!({"value": true, "source": "default"});
        }),
        judgment_base,
        "--judgment reads only answer_settings"
    );

    // A known setting is still held to its shape.
    let reply = answering_report(&p, |r| r["mode"] = serde_json::json!("read-only"));
    let msg = failure(full(&p).env("LLMLINT_MOCK_CONFIG_REPLY", &reply));
    assert!(
        msg.contains("did not report a configuration") && msg.contains("`mode`"),
        "{msg}"
    );
}
