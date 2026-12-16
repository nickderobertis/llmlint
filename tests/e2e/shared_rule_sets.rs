//! A rule set several subtree configs include: its rules apply under every
//! including subtree (each with that subtree's own `files` filter) and nowhere
//! else, as one rule judged once. Every journey drives the real binary over one
//! fixture tree; `lint` runs against the mock oneharness, which records each
//! prompt and run it received.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); it only records the prompts and runs the real `lint` sends, and every journey drives the real freshly built llmlint binary over real files

use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// Rule name → the paths it applies to.
type RuleFiles = BTreeMap<String, BTreeSet<String>>;

/// Every file the fixture holds, all of them passed to the full runs.
const ALL_FILES: [&str; 11] = [
    "top.md",
    "alpha/page.md",
    "alpha/notes.txt",
    "alpha/skip.md",
    "alpha/drafts/wip.md",
    "beta/readme.md",
    "beta/notes.txt",
    "beta/docs/guide.md",
    "beta/docs/drafts/wip.md",
    "beta/docs/old/legacy.md",
    "gamma/page.md",
];

const SKIP_REASON: &str = "kept in the old layout";

/// The tree: `rulesets/shared.yml` declares two shared rules on an agent of its
/// own, and `rulesets/bridge.yml` only includes it. `alpha/` lists the shared set
/// directly *and* through the bridge (a diamond along one chain); `beta/` reaches
/// it only through the bridge; `gamma/` and the root include nothing. `alpha` and
/// `beta` each carry their own, different `files.include` and `files.exclude`.
/// `alpha/skip.md` opts out of `shared_tone` with a whole-file directive. Every
/// agent batches one rule per judge call, so a plan and a run show each rule's
/// files on their own.
fn fixture() -> Project {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        "version: 1\nagents:\n  default: { batch_size: 1 }\n",
    );
    p.write(
        "rulesets/shared.yml",
        &format!(
            "agents:\n  shared_judge: {{ batch_size: 1 }}\n\
             rules:\n  \
             - {{ name: shared_tone, agent: shared_judge, description: \"{RULE}\" }}\n  \
             - {{ name: shared_layout, agent: shared_judge, description: \"{RULE}\", \
                  files: {{ include: [\"**/*.md\"] }} }}\n"
        ),
    );
    p.write("rulesets/bridge.yml", "plugins: [\"./shared.yml\"]\n");
    p.write(
        "alpha/llmlint.yml",
        &format!(
            "files:\n  include: [\"**/*.md\"]\n  exclude: [\"drafts/**\"]\n\
             plugins: [\"../rulesets/shared.yml\", \"../rulesets/bridge.yml\"]\n\
             rules:\n  - {{ name: alpha_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "beta/llmlint.yml",
        &format!(
            "files:\n  include: [\"docs/**\"]\n  exclude: [\"docs/old/**\"]\n\
             plugins: [\"../rulesets/bridge.yml\"]\n\
             rules:\n  - {{ name: beta_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "gamma/llmlint.yml",
        &format!("rules:\n  - {{ name: gamma_rule, description: \"{RULE}\" }}\n"),
    );
    for f in ALL_FILES {
        p.write(f, "content\n");
    }
    p.write(
        "alpha/skip.md",
        &format!("<!-- llmlint: ignore-file[shared_tone] {SKIP_REASON} -->\ncontent\n"),
    );
    p
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|s| (*s).to_string()).collect()
}

/// Where each rule applies over the whole fixture: the shared rules under
/// `alpha/` and `beta/` only, each subtree's own filter rooted at that subtree.
fn expected() -> RuleFiles {
    BTreeMap::from([
        (
            "shared_tone".to_string(),
            // alpha: `*.md` less drafts, less the opted-out skip.md; beta: docs/**
            // less docs/old/**.
            set(&[
                "alpha/page.md",
                "beta/docs/drafts/wip.md",
                "beta/docs/guide.md",
            ]),
        ),
        (
            "shared_layout".to_string(),
            // Its own `**/*.md` rooted at each subtree, under that subtree's
            // exclusions: alpha's drafts/** holds in alpha only, beta's
            // docs/old/** in beta only.
            set(&[
                "alpha/page.md",
                "alpha/skip.md",
                "beta/docs/drafts/wip.md",
                "beta/docs/guide.md",
                "beta/readme.md",
            ]),
        ),
        (
            "alpha_rule".to_string(),
            set(&["alpha/page.md", "alpha/skip.md"]),
        ),
        (
            "beta_rule".to_string(),
            set(&["beta/docs/drafts/wip.md", "beta/docs/guide.md"]),
        ),
        ("gamma_rule".to_string(), set(&["gamma/page.md"])),
    ])
}

/// `llmlint rules --files <files>` as rule → paths.
fn rules_for(p: &Project, files: &[&str]) -> RuleFiles {
    let out = p
        .bare()
        .arg("rules")
        .arg("--files")
        .args(files)
        .args(["--format", "json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rules failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let paths = r["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_str().unwrap().replace('\\', "/"))
                .collect();
            (r["name"].as_str().unwrap().to_string(), paths)
        })
        .collect()
}

/// `llmlint --plan-only <files>` as rule → the files its batches judge. Every
/// fixture agent batches one rule per call, so each batch's files are its rule's.
fn plan_for(p: &Project, files: &[&str]) -> RuleFiles {
    let out = p.lint().arg("--plan-only").args(files).output().unwrap();
    assert!(
        out.status.success(),
        "--plan-only failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let mut map = RuleFiles::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("batch ") {
            let names = rest.split_once(": [").unwrap().1.trim_end_matches(']');
            current = names.split(", ").map(str::to_string).collect();
            assert_eq!(current.len(), 1, "one rule per batch: {line}");
            continue;
        }
        let listed = if let Some(one) = line.strip_prefix("file: ") {
            vec![one]
        } else if let Some((count, many)) = line.split_once(" files: ") {
            assert!(count.parse::<usize>().is_ok(), "{line}");
            many.split(", ").collect()
        } else {
            continue;
        };
        for rule in &current {
            map.entry(rule.clone())
                .or_default()
                .extend(listed.iter().map(|f| f.replace('\\', "/")));
        }
    }
    map
}

/// Invert rule → files into file → rules.
fn by_file(map: &RuleFiles) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (rule, files) in map {
        for f in files {
            out.entry(f.clone()).or_default().insert(rule.clone());
        }
    }
    out
}

/// The `- path` entries of a rendered prompt's `## Target files` section.
fn prompt_targets(system: &str) -> BTreeSet<String> {
    let section = system.split("## Target files").nth(1).unwrap();
    let section = section.split("\n## ").next().unwrap();
    section
        .lines()
        .filter_map(|l| l.strip_prefix("- "))
        .map(|f| f.trim().replace('\\', "/"))
        .collect()
}

#[test]
fn a_rule_set_two_subtrees_include_applies_under_both_and_nowhere_else() {
    let p = fixture();

    // `rules --files` over every file: the shared rules list the files of both
    // including folders, and no file of gamma/ or the root.
    assert_eq!(rules_for(&p, &ALL_FILES), expected());

    // `lint --plan-only` plans exactly the same files for every rule; skip.md is
    // named as dropped from shared_tone by its directive.
    assert_eq!(plan_for(&p, &ALL_FILES), expected());
    let plan = p
        .lint()
        .arg("--plan-only")
        .args(ALL_FILES)
        .output()
        .unwrap();
    let plan = String::from_utf8_lossy(&plan.stdout).replace('\\', "/");
    assert!(
        plan.contains("excluded alpha/skip.md: ignored (ignore-file) by shared_tone"),
        "{plan}"
    );

    // `lint`: each shared rule is one judge call over the files of both folders.
    let prompts = p.path().join("prompts");
    let runs = p.path().join("runs");
    fs::create_dir_all(&prompts).unwrap();
    fs::create_dir_all(&runs).unwrap();
    let verdicts = p.write_verdicts(
        r#"{"shared_tone": true, "shared_layout": true, "alpha_rule": true,
            "beta_rule": true, "gamma_rule": true}"#,
    );
    let out = p
        .lint()
        .args(["--format", "json", "--max-parallel", "1"])
        .args(ALL_FILES)
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_PROMPTLOG", &prompts)
        .env("LLMLINT_MOCK_RUNLOG", &runs)
        .output()
        .unwrap();
    assert_eq!(
        lint_rule_names(&out),
        [
            "alpha_rule",
            "beta_rule",
            "gamma_rule",
            "shared_layout",
            "shared_tone"
        ],
        "each shared rule is reported once"
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["summary"]["passed"], 5, "{report}");

    // One run per rule (batch_size 1): each shared rule judged exactly once.
    let run_rules: Vec<String> = fs::read_dir(&runs)
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    for rule in ["shared_tone", "shared_layout"] {
        let calls = run_rules
            .iter()
            .filter(|r| r.trim().split(',').any(|n| n == rule))
            .count();
        assert_eq!(calls, 1, "{rule} judged once: {run_rules:?}");
    }

    // The judge of each shared rule was handed exactly its files in both folders.
    let mut handed = RuleFiles::new();
    for entry in fs::read_dir(&prompts).unwrap() {
        let v: Value =
            serde_json::from_str(&fs::read_to_string(entry.unwrap().path()).unwrap()).unwrap();
        let system = v["system"].as_str().unwrap();
        let rule = ["shared_tone", "shared_layout"]
            .into_iter()
            .find(|r| system.contains(&format!("### {r}\n")));
        if let Some(rule) = rule {
            let previous = handed.insert(rule.to_string(), prompt_targets(system));
            assert!(previous.is_none(), "{rule} sent to a judge twice");
        }
    }
    let want = expected();
    assert_eq!(handed["shared_tone"], want["shared_tone"]);
    assert_eq!(handed["shared_layout"], want["shared_layout"]);
}

#[test]
fn linting_the_including_folders_together_matches_linting_each_alone() {
    let p = fixture();
    let under = |dir: &str| -> Vec<&str> {
        ALL_FILES
            .iter()
            .copied()
            .filter(|f| f.starts_with(dir))
            .collect()
    };
    let alpha = under("alpha/");
    let beta = under("beta/");
    let both: Vec<&str> = alpha.iter().chain(&beta).copied().collect();

    for (what, run) in [
        (
            "rules --files",
            rules_for as fn(&Project, &[&str]) -> RuleFiles,
        ),
        ("--plan-only", plan_for),
    ] {
        let alone_alpha = by_file(&run(&p, &alpha));
        let alone_beta = by_file(&run(&p, &beta));
        let together = by_file(&run(&p, &both));
        let mut alone = alone_alpha.clone();
        alone.extend(alone_beta.clone());
        assert_eq!(together, alone, "{what}: together vs each alone");
        // And the shared rules really are in play in each folder on its own.
        assert!(
            alone_alpha["alpha/page.md"].contains("shared_tone"),
            "{what}: {alone_alpha:?}"
        );
        assert!(
            alone_beta["beta/docs/guide.md"].contains("shared_tone"),
            "{what}: {alone_beta:?}"
        );
    }
}

#[test]
fn check_ignores_scans_the_files_the_shared_rules_reach() {
    // Which files `rules --files` maps to any rule, on the clean fixture.
    let p = fixture();
    let reached: BTreeSet<String> = by_file(&rules_for(&p, &ALL_FILES)).into_keys().collect();

    // Now give every file a malformed directive (no reason). `check-ignores`
    // scans exactly the files some rule reaches, so it must flag exactly those —
    // beta's included only because the shared rules reach them.
    for f in ALL_FILES {
        p.write(f, "<!-- llmlint: ignore-file[shared_tone] -->\ncontent\n");
    }
    let out = p.check_ignores().args(ALL_FILES).output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stderr = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
    let flagged: BTreeSet<String> = stderr
        .lines()
        .filter_map(|l| l.trim().split_once(":1:"))
        .map(|(path, _)| path.to_string())
        .collect();
    assert_eq!(flagged, reached, "stderr: {stderr}");
    assert!(flagged.contains("beta/readme.md"), "{flagged:?}");
    assert!(!flagged.contains("top.md") && !flagged.contains("beta/notes.txt"));
}

#[test]
fn one_rule_name_from_two_rule_sets_in_sibling_folders_is_still_a_duplicate() {
    let p = Project::new();
    p.write("llmlint.yml", "version: 1\n");
    for (set_file, folder) in [("one.yml", "alpha"), ("two.yml", "beta")] {
        p.write(
            &format!("rulesets/{set_file}"),
            &format!("rules:\n  - {{ name: same_name, description: \"{RULE}\" }}\n"),
        );
        p.write(
            &format!("{folder}/llmlint.yml"),
            &format!("plugins: [\"../rulesets/{set_file}\"]\n"),
        );
        p.write(&format!("{folder}/page.md"), "content\n");
    }

    // Either folder alone loads its one declaration and runs.
    assert_eq!(rules_for(&p, &["alpha/page.md"]).len(), 1);
    assert_eq!(rules_for(&p, &["beta/page.md"]).len(), 1);

    // Together, the two declarations clash: exit 2, before any judge call.
    let verdicts = p.write_verdicts(r#"{"same_name": true}"#);
    let runs = p.path().join("runs");
    fs::create_dir_all(&runs).unwrap();
    let out = p
        .lint()
        .args(["alpha/page.md", "beta/page.md"])
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_RUNLOG", &runs)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("duplicate rule name \"same_name\""),
        "stderr: {stderr}"
    );
    assert_eq!(fs::read_dir(&runs).unwrap().count(), 0, "no judge ran");
}

#[test]
fn config_sources_trace_a_shared_rule_set_once() {
    // Two folders reach `rulesets/shared.yml` (one through the bridge, one also
    // directly): its rules trace to it, and each reference naming it is listed
    // once in `local_files`, however many folders walk through it.
    let p = fixture();
    let out = p.bare().args(["config", "--sources"]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let src = |val: &Value| val.as_str().unwrap_or_default().replace('\\', "/");
    for rule in ["shared_tone", "shared_layout"] {
        let source = src(&v["sources"]["rules"][rule]["source"]);
        assert!(source.ends_with("rulesets/shared.yml"), "{rule}: {source}");
    }
    let references: Vec<(String, String)> = v["local_files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "plugin")
        .map(|f| (src(&f["path"]), src(&f["referenced_by"])))
        .collect();
    let unique: BTreeSet<&(String, String)> = references.iter().collect();
    assert_eq!(unique.len(), references.len(), "{references:?}");
    let bridged = references
        .iter()
        .filter(|(path, by)| path.ends_with("rulesets/shared.yml") && by.ends_with("bridge.yml"))
        .count();
    assert_eq!(bridged, 1, "{references:?}");
}

#[test]
fn fingerprint_changes_when_another_folder_includes_the_shared_set() {
    // Where a shared rule applies can change its verdict, so a second including
    // folder must reach `llmlint fingerprint`'s material: dropping beta's include
    // (everything else unchanged) moves the digest, and restoring it moves it back.
    let p = fixture();
    let fingerprint = || {
        let mut c = p.bare();
        c.arg("fingerprint")
            .arg("--oneharness-bin")
            .arg(mock_path());
        super::fingerprint::digest(&mut c)
    };
    let both = fingerprint();
    let beta = fs::read_to_string(p.path().join("beta/llmlint.yml")).unwrap();
    p.write(
        "beta/llmlint.yml",
        &beta.replace("plugins: [\"../rulesets/bridge.yml\"]\n", ""),
    );
    let alpha_only = fingerprint();
    assert_ne!(both, alpha_only);
    p.write("beta/llmlint.yml", &beta);
    assert_eq!(fingerprint(), both);
}

#[test]
fn diff_runs_apply_the_shared_rules_to_the_changed_files_of_both_folders() {
    // `rules --diff` and `lint --diff --plan-only` judge the changed files the
    // full runs would, so the shared rules reach a changed file in each
    // including folder and not one in gamma/ or at the root.
    let p = fixture();
    init_repo(p.path());
    git(p.path(), &["add", "."]);
    git(p.path(), &["commit", "-q", "-m", "baseline"]);
    for f in [
        "alpha/page.md",
        "beta/docs/guide.md",
        "gamma/page.md",
        "top.md",
    ] {
        p.write(f, "changed\n");
    }

    let listed = |args: &[&str]| -> RuleFiles {
        let out = p.bare().arg("rules").args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        v["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let paths = r["paths"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p.as_str().unwrap().replace('\\', "/"))
                    .collect();
                (r["name"].as_str().unwrap().to_string(), paths)
            })
            .collect()
    };
    let diffed = listed(&["--diff", "--format", "json"]);
    let both = set(&["alpha/page.md", "beta/docs/guide.md"]);
    assert_eq!(diffed["shared_tone"], both);
    assert_eq!(diffed["shared_layout"], both);
    assert_eq!(diffed["gamma_rule"], set(&["gamma/page.md"]));

    let plan = p.lint().args(["--diff", "--plan-only"]).output().unwrap();
    assert!(plan.status.success());
    let plan = String::from_utf8_lossy(&plan.stdout).replace('\\', "/");
    let shared_batch = plan
        .split("batch ")
        .find(|b| b.contains("[shared_tone]"))
        .unwrap_or_else(|| panic!("{plan}"));
    assert!(
        shared_batch.contains("2 files: alpha/page.md, beta/docs/guide.md"),
        "{plan}"
    );
}

#[test]
fn a_shared_sets_settings_trace_to_it_when_a_subtree_reaches_it_first() {
    // The run cwd sits two levels under the project config, so a subtree one level
    // down is loaded before the project config — and both include the same set,
    // whose `rationales` setting reaches the session through the project config.
    // That setting is in effect and traces to the set.
    let p = Project::new();
    p.write("rulesets/shared.yml", "rationales: false\n");
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nplugins: [\"./rulesets/shared.yml\"]\n\
             rules:\n  - {{ name: top_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "area/inner/sub/llmlint.yml",
        "plugins: [\"../../../rulesets/shared.yml\"]\n",
    );
    let cwd = p.path().join("area/inner");
    let config = p
        .bare()
        .args(["config", "--cwd"])
        .arg(&cwd)
        .output()
        .unwrap();
    assert!(config.status.success());
    let v: Value = serde_json::from_slice(&config.stdout).unwrap();
    assert_eq!(v["config"]["rationales"], false, "{v}");
    let out = p
        .bare()
        .args(["where", "rationales", "--cwd"])
        .arg(&cwd)
        .output()
        .unwrap();
    let source = String::from_utf8_lossy(&out.stdout).replace('\\', "/");
    assert!(
        out.status.success() && source.trim().ends_with("rulesets/shared.yml"),
        "stdout: {source}\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn an_override_in_one_including_folder_extends_the_one_shared_rule() {
    // The shared rule stays one rule, so alpha's `override: true` changes it for
    // every file it reaches — beta's too — while each folder's own filter still
    // decides which of its files those are.
    let p = fixture();
    let alpha = fs::read_to_string(p.path().join("alpha/llmlint.yml")).unwrap();
    p.write(
        "alpha/llmlint.yml",
        &format!(
            "{alpha}  - {{ name: shared_tone, override: true, \
             description: \"Overridden in alpha.\" }}\n"
        ),
    );
    assert_eq!(rules_for(&p, &ALL_FILES), expected());

    let out = p
        .bare()
        .args(["rules", "--format", "json", "--files"])
        .args(ALL_FILES)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let tone: Vec<&Value> = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["name"] == "shared_tone")
        .collect();
    assert_eq!(tone.len(), 1, "one merged rule: {v}");
    assert_eq!(tone[0]["description"], "Overridden in alpha.", "{v}");
}

/// Twenty lines unique to `tag`, so git pairs each moved file with its own
/// origin and an edit-free move is a 100% rename.
fn body(tag: &str) -> String {
    (0..20).map(|i| format!("{tag} line {i}\n")).collect()
}

#[test]
fn a_move_between_including_folders_stays_a_rename_under_diff() {
    // A shared rule judges both of a move's paths when both folders include it,
    // so the judge sees the move as a rename; a file moving in from a folder
    // that does not include it is new to the rule and is reviewed whole.
    let p = Project::new();
    p.write("llmlint.yml", "version: 1\n");
    p.write(
        "rulesets/shared.yml",
        &format!("rules:\n  - {{ name: shared_tone, description: \"{RULE}\" }}\n"),
    );
    for folder in ["alpha", "beta"] {
        p.write(
            &format!("{folder}/llmlint.yml"),
            "plugins: [\"../rulesets/shared.yml\"]\n",
        );
    }
    p.write("alpha/old.md", &body("alpha"));
    p.write("gamma/old.md", &body("gamma"));
    init_repo(p.path());
    git(p.path(), &["add", "."]);
    git(p.path(), &["commit", "-q", "-m", "baseline"]);
    git(p.path(), &["checkout", "-q", "-b", "feature"]);
    git(p.path(), &["mv", "alpha/old.md", "beta/moved.md"]);
    git(p.path(), &["mv", "gamma/old.md", "beta/arrived.md"]);
    git(p.path(), &["commit", "-qm", "move"]);

    let system = rename_prompt(&p, Some("main"));
    assert!(
        system.contains("rename from alpha/old.md\nrename to beta/moved.md"),
        "{system}"
    );
    assert!(system.contains("new file mode"), "{system}");
    assert!(!system.contains("deleted file mode"), "{system}");
    let changes = content_changes(&system);
    assert_eq!(changes.len(), 20, "{system}");
    assert!(
        changes.iter().all(|l| l.starts_with("+gamma line")),
        "{system}"
    );
}

#[test]
fn a_shared_rule_on_an_agent_only_one_including_folder_defines_is_refused() {
    // The shared rule names an agent alpha's config defines. Under alpha alone
    // that agent is in scope; once beta also includes the set, the rule would
    // judge beta's files with alpha's agent — the subtree-agent leak, refused
    // with exit 2 before any judge call.
    let p = Project::new();
    p.write("llmlint.yml", "version: 1\n");
    p.write(
        "rulesets/shared.yml",
        &format!(
            "rules:\n  - {{ name: shared_tone, agent: alpha_judge, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "alpha/llmlint.yml",
        "agents:\n  alpha_judge: { batch_size: 1 }\nplugins: [\"../rulesets/shared.yml\"]\n",
    );
    p.write(
        "beta/llmlint.yml",
        "plugins: [\"../rulesets/shared.yml\"]\n",
    );
    p.write("alpha/page.md", "content\n");
    p.write("beta/page.md", "content\n");

    assert_eq!(
        rules_for(&p, &["alpha/page.md"]),
        BTreeMap::from([("shared_tone".to_string(), set(&["alpha/page.md"]))])
    );

    let verdicts = p.write_verdicts(r#"{"shared_tone": true}"#);
    let runs = p.path().join("runs");
    fs::create_dir_all(&runs).unwrap();
    let out = p
        .lint()
        .args(["alpha/page.md", "beta/page.md"])
        .env("LLMLINT_MOCK_VERDICTS", &verdicts)
        .env("LLMLINT_MOCK_RUNLOG", &runs)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "rule \"shared_tone\" uses agent \"alpha_judge\" defined in the subtree config"
        ),
        "stderr: {stderr}"
    );
    assert_eq!(fs::read_dir(&runs).unwrap().count(), 0, "no judge ran");
}
