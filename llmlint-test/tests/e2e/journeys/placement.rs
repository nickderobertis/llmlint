//! Today's instruction files and llmlint configs, laid over each commit's
//! parent at their historical places: followed through renames, warned about
//! when they have no single place, steered by `instructions.map` and
//! `instructions.ignore` at both levels, and read from the working tree
//! (uncommitted and untracked files included; an instruction file git ignores
//! is not discovered, while a file a config names is carried either way).

use std::fs;

use serde_json::{json, Value};

use crate::support::*;

/// `run` the suite, expecting success; the named case's report and the tree
/// llmlint's judge read for it. Every rule is judged (`--all-rules`), so the
/// root rule `r`, covering every file, reads each case's tree whatever the
/// case expects.
fn run(s: &Sandbox, name: &str) -> (Value, Value) {
    let (code, report) = s.json(&["run", name, "--all-rules"]); // llmlint: ignore[e2e_not_mocked] the built llmlint-test drives the built llmlint over a real repository; only the oneharness model boundary is stood in, by the repository's mock-oneharness fixture, as the root AGENTS.md's invariants require of every journey
    assert_eq!(code, 0, "{report:#}");
    let case = case(&report, name).clone();
    let tree = s
        .trees()
        .into_iter()
        .find(|t| {
            t["rules"]
                .as_array()
                .is_some_and(|r| r.iter().any(|n| n == "r"))
        })
        .expect("llmlint judged the case")["files"]
        .clone();
    (case, tree)
}

/// `check` the suite; its exit code and the named case's report.
fn check(s: &Sandbox, name: &str, extra: &[&str]) -> (i32, Value) {
    let mut args = vec!["check", name];
    args.extend(extra);
    let (code, report) = s.json(&args);
    (code, case(&report, name).clone())
}

const NESTED: &str = "version: 1\nfiles:\n  include: [\"**\"]\nplugins:\n  - ./rules.yml\n";
const NESTED_RULES: &str =
    "rules:\n  - { name: svc_rule, description: \"Service code logs errors.\" }\n";

/// `service/` (with its AGENTS.md, a nested config and the rules file it
/// loads) is renamed `svc/` after the cases' commits.
fn renamed_service() -> (Sandbox, String, String) {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n")
        .write("service/AGENTS.md", "Service rules, as they were.\n")
        .write("service/llmlint.yml", NESTED)
        .write("service/rules.yml", NESTED_RULES)
        .write("service/x.rs", "fn x() {}\n");
    s.commit("chore: start");
    s.write("service/x.rs", "fn x() { log(); }\n");
    let in_service = s.commit("feat: log in x");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let at_root = s.commit("feat: add b");
    s.git(&["mv", "service", "svc"]);
    s.commit("refactor: rename service to svc");
    s.write("svc/AGENTS.md", "Service rules, today.\n").write(
        "svc/rules.yml",
        &NESTED_RULES.replace("logs errors", "logs every error"),
    );
    s.commit("docs: today's service rules");
    s.cases(&format!(
        "{}{}",
        case_yaml(
            &s,
            "in-service",
            &in_service,
            "    expect:\n      - { rule: svc_rule, relevant: true }\n"
        ),
        case_yaml(
            &s,
            "at-root",
            &at_root,
            "    expect:\n      - { rule: svc_rule, relevant: false }\n"
        ),
    ));
    s.verdicts(r#"{"r": true, "svc_rule": true}"#);
    (s, in_service, at_root)
}

#[test]
fn a_renamed_directorys_files_go_to_its_historical_place_and_scope_its_changes() {
    let (s, _, _) = renamed_service();
    let (case, tree) = run(&s, "in-service");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    for (current, at) in [
        ("svc/AGENTS.md", "service/AGENTS.md"),
        ("svc/llmlint.yml", "service/llmlint.yml"),
        ("svc/rules.yml", "service/rules.yml"),
    ] {
        assert_eq!(placed_at(&case, current).as_deref(), Some(at), "{case:#}");
    }
    assert!(case["commits_walked"].as_u64().unwrap() >= 1, "{case:#}");
    assert_eq!(tree["service/AGENTS.md"], "Service rules, today.\n");
    assert!(tree["service/rules.yml"]
        .as_str()
        .unwrap()
        .contains("logs every error"));
    assert!(tree.get("svc/AGENTS.md").is_none(), "{tree:#}");
    // The nested config's rule, from today's rules file, judged the service change.
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(
        prompt.contains("Service code logs every error."),
        "{prompt}"
    );

    // Nested scope: a change outside the directory is not the nested rule's.
    s.clear_logs();
    let (case, _) = run(&s, "at-root");
    assert_eq!(case["status"], "passed", "{case:#}");
}

/// Today's `newdir/AGENTS.md` sits in a directory added after the case's
/// commit, so it has no historical place.
fn no_counterpart() -> Sandbox {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write("newdir/AGENTS.md", "New rules.\n")
        .write("newdir/n.rs", "fn n() {}\n");
    s.commit("feat: newdir");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    s
}

#[test]
fn a_file_with_no_historical_place_is_not_carried_with_a_warning() {
    let s = no_counterpart();
    let (code, case) = check(&s, "add-b", &[]);
    assert_eq!(code, 0, "a warning alone passes: {case:#}");
    assert_eq!(
        warning_keys(&case),
        ["instruction-not-placed:newdir/AGENTS.md"]
    );
    let message = case["warnings"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("has no historical counterpart"),
        "{message}"
    );
    assert!(message.contains("instructions.map") && message.contains("instructions.ignore"));
    assert_eq!(placed_at(&case, "newdir/AGENTS.md"), None);
    let (code, _) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 1, "--deny-warnings fails on it");
}

#[test]
fn map_and_ignore_at_either_level_reach_zero_warnings() {
    let s = no_counterpart();
    // The settings' map places it.
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  map:\n    newdir/AGENTS.md: src\n",
    );
    let (code, case) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 0, "{case:#}");
    assert_eq!(
        placed_at(&case, "newdir/AGENTS.md").as_deref(),
        Some("src/AGENTS.md")
    );

    // A case's map wins over the settings'.
    let commit = case["commit"].as_str().unwrap().to_string();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    instructions:\n      map:\n        newdir/AGENTS.md: .\n",
    ));
    let (code, case) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 0, "{case:#}");
    assert_eq!(
        placed_at(&case, "newdir/AGENTS.md").as_deref(),
        Some("AGENTS.md")
    );

    // The settings' ignore leaves it out, silently.
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  ignore: [\"newdir/**\"]\n",
    );
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    let (code, case) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 0, "{case:#}");
    assert_eq!(placed_at(&case, "newdir/AGENTS.md"), None);

    // So does a case's.
    s.remove("llmlint-test.yaml");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    instructions:\n      ignore: [newdir/AGENTS.md]\n",
    ));
    let (code, case) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 0, "{case:#}");
    assert!(case["warnings"].as_array().unwrap().is_empty());
}

/// Today's `lib/` gathers `a/one.rs` and `b/two.rs`, after the case's commit
/// (which changes `a/one.rs`); `lib/AGENTS.md` is split across `a/` and `b/`.
/// Returns the sandbox and the case's commit.
fn split_history() -> (Sandbox, String) {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("a/one.rs", "fn one() {}\n")
        .write("b/two.rs", "fn two() {}\n");
    s.commit("chore: start");
    s.write("a/one.rs", "fn one() { 1 }\n");
    let commit = s.commit("feat: one returns 1");
    std::fs::create_dir_all(s.root().join("lib")).unwrap();
    s.git(&["mv", "a/one.rs", "lib/one.rs"]);
    s.git(&["mv", "b/two.rs", "lib/two.rs"]);
    s.write("lib/AGENTS.md", "Library rules.\n");
    s.commit("refactor: gather a and b into lib");
    s.cases(&case_yaml(&s, "one", &commit, ""));
    s.verdicts(r#"{"r": true}"#);
    (s, commit)
}

#[test]
fn a_directory_gathered_from_several_is_split_and_not_carried() {
    let (s, _) = split_history();
    let (_, case) = check(&s, "one", &[]);
    assert_eq!(
        warning_keys(&case),
        ["instruction-not-placed:lib/AGENTS.md"]
    );
    let message = case["warnings"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("a/") && message.contains("b/"),
        "{message}"
    );
}

#[test]
fn map_and_ignore_at_either_level_bring_a_split_directory_to_zero_warnings() {
    let (s, commit) = split_history();
    // The split's warning fails `--deny-warnings` until a variant clears it.
    let (code, case) = check(&s, "one", &["--deny-warnings"]);
    assert_eq!(code, 1, "{case:#}");
    assert_eq!(
        warning_keys(&case),
        ["instruction-not-placed:lib/AGENTS.md"]
    );

    // Each variant on its own: (settings file, the case's own block, where
    // lib/AGENTS.md lands in the judged tree, or None when it is ignored).
    let variants: [(Option<&str>, &str, Option<&str>); 4] = [
        (
            Some("instructions:\n  map:\n    lib/AGENTS.md: a\n"),
            "",
            Some("a/AGENTS.md"),
        ),
        (
            None,
            "    instructions:\n      map:\n        lib/AGENTS.md: b/\n",
            Some("b/AGENTS.md"),
        ),
        (Some("instructions:\n  ignore: [\"lib/**\"]\n"), "", None),
        (
            None,
            "    instructions:\n      ignore: [lib/AGENTS.md]\n",
            None,
        ),
    ];
    for (settings, block, at) in variants {
        let label = format!("settings {settings:?}, case {block:?}");
        match settings {
            Some(text) => s.write("llmlint-test.yaml", text),
            None => s.write("llmlint-test.yaml", "{}\n"),
        };
        s.cases(&case_yaml(&s, "one", &commit, block));

        let (code, case) = check(&s, "one", &["--deny-warnings"]);
        assert_eq!(code, 0, "{label}: {case:#}");
        assert!(
            case["warnings"].as_array().unwrap().is_empty(),
            "{label}: {case:#}"
        );
        assert_eq!(
            placed_at(&case, "lib/AGENTS.md").as_deref(),
            at,
            "{label}: {case:#}"
        );

        // The judged tree agrees: today's file at the mapped place, or at none.
        s.clear_logs();
        let (code, report) = s.json(&["run", "one", "--deny-warnings"]);
        assert_eq!(code, 0, "{label}: {report:#}");
        let ran = crate::support::case(&report, "one");
        assert_eq!(ran["status"], "passed", "{label}: {ran:#}");
        assert!(
            ran["warnings"].as_array().unwrap().is_empty(),
            "{label}: {ran:#}"
        );
        let tree = &s
            .trees()
            .into_iter()
            .find(|t| {
                t["rules"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|n| n == "r"))
            })
            .expect("llmlint judged the case")["files"];
        for path in ["a/AGENTS.md", "b/AGENTS.md", "lib/AGENTS.md", "AGENTS.md"] {
            if Some(path) == at {
                assert_eq!(tree[path], "Library rules.\n", "{label}: {tree:#}");
            } else {
                assert!(tree.get(path).is_none(), "{label}: {path} in {tree:#}");
            }
        }
    }
}

#[test]
fn historical_instruction_files_give_way_to_todays_even_where_none_existed() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n")
        .write("old/AGENTS.md", "Old rules.\n")
        .write("old/o.rs", "fn o() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    std::fs::remove_dir_all(s.root().join("old")).unwrap();
    s.write("AGENTS.md", "Root rules, today.\n");
    s.commit("chore: drop old, add root rules");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    let (case, tree) = run(&s, "add-b");
    assert_eq!(placed_at(&case, "AGENTS.md").as_deref(), Some("AGENTS.md"));
    assert_eq!(tree["AGENTS.md"], "Root rules, today.\n");
    assert!(tree.get("old/AGENTS.md").is_none(), "{tree:#}");
    assert_eq!(tree["old/o.rs"], "fn o() {}\n");
}

#[test]
fn an_instruction_file_the_commit_changes_keeps_the_commits_version_with_a_notice() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("AGENTS.md", "Rules v1.\n")
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("AGENTS.md", "Rules v2.\n")
        .write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b and its rule");
    s.write("AGENTS.md", "Rules v3, today.\n");
    s.commit("docs: v3");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    let (case, tree) = run(&s, "add-b");
    assert_eq!(tree["AGENTS.md"], "Rules v2.\n");
    assert_eq!(
        case["notices"][0]["key"], "instruction-changed:AGENTS.md",
        "{case:#}"
    );
    assert!(
        warning_keys(&case).is_empty(),
        "a notice is no warning: {case:#}"
    );
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(
        prompt.contains("+Rules v2."),
        "the commit's own change: {prompt}"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_claude_md_is_carried_as_a_symlink() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write("AGENTS.md", "Shared rules.\n")
        .symlink("CLAUDE.md", "AGENTS.md");
    s.commit("docs: shared rules");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    let (_, tree) = run(&s, "add-b");
    assert_eq!(tree["CLAUDE.md"], json!({"symlink": "AGENTS.md"}));
    assert_eq!(tree["AGENTS.md"], "Shared rules.\n");
}

/// A discovered config that is a symlink keeps its discovered name and stays
/// a symlink, and the file it links to is carried beside it, so llmlint finds
/// the config in the snapshot and reads today's rules through the link.
#[cfg(unix)]
#[test]
fn a_symlinked_config_is_carried_as_a_symlink_to_todays_rules() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.remove("llmlint.yml")
        .write(
            "configs/shared.yml",
            &ROOT_CONFIG.replace("Functions are small.", "Functions are short."),
        )
        .symlink("llmlint.yml", "configs/shared.yml");
    s.commit("chore: share the config");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (case, tree) = run(&s, "add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert_eq!(
        tree["llmlint.yml"],
        json!({"symlink": "configs/shared.yml"})
    );
    assert!(
        tree["configs/shared.yml"]
            .as_str()
            .is_some_and(|text| text.contains("Functions are short.")),
        "{tree:#}"
    );
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Functions are short."), "{prompt}");

    // A link by an absolute path is read where it leads, with no warning.
    let outside = s.base().join("shared.yml");
    std::fs::write(
        &outside,
        ROOT_CONFIG.replace("Functions are small.", "Functions are tiny."),
    )
    .unwrap();
    s.remove("llmlint.yml")
        .symlink("llmlint.yml", outside.to_str().unwrap());
    s.clear_logs();
    let (case, tree) = run(&s, "add-b");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert_eq!(
        tree["llmlint.yml"],
        json!({"symlink": outside.to_str().unwrap()})
    );
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Functions are tiny."), "{prompt}");

    // One by a relative path that leaves the repository cannot lead there
    // from a snapshot: a warning names it.
    s.remove("llmlint.yml")
        .symlink("llmlint.yml", "../shared.yml");
    let (code, case) = check(&s, "add-b", &[]);
    assert_eq!(code, 0, "{case:#}");
    let keys = warning_keys(&case);
    assert_eq!(keys.len(), 1, "{case:#}");
    assert!(
        warning(&case, &keys[0]).contains("by the relative path \"../shared.yml\""),
        "{case:#}"
    );
}

#[test]
fn rules_added_reworded_or_edited_uncommitted_since_the_commit_are_todays() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write(
        "llmlint.yml",
        &format!(
            "{}  - {{ name: added, description: \"Names are clear.\" }}\n",
            ROOT_CONFIG.replace("Functions are small.", "Functions are short.")
        ),
    );
    s.commit("feat: add a rule, reword r");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      - { rule: added, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true, "added": true}"#);
    let (case, _) = run(&s, "add-b");
    assert_eq!(case["expectations"][0]["outcome"], "met", "{case:#}");
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Functions are short.") && prompt.contains("Names are clear."));

    // An uncommitted edit is today's too.
    let text = std::fs::read_to_string(s.root().join("llmlint.yml")).unwrap();
    s.write(
        "llmlint.yml",
        &text.replace("Functions are short.", "Functions are tiny."),
    );
    s.clear_logs();
    run(&s, "add-b");
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Functions are tiny."), "{prompt}");
}

#[test]
fn a_local_rules_file_goes_where_its_config_names_it_whether_or_not_it_existed() {
    let s = Sandbox::new();
    let extra = |text: &str| format!("rules:\n  - {{ name: extra, description: \"{text}\" }}\n");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("rules:\n", "plugins:\n  - ./rules/extra.yml\nrules:\n"),
    )
    .write("rules/extra.yml", &extra("Extra, at first."))
    .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let before = s.commit("feat: add b");
    s.write("rules/extra.yml", &extra("Extra, changed."))
        .write("src/lib.rs", "fn a() {}\nfn b() {}\nfn c() {}\n");
    let changes_it = s.commit("feat: add c, reword extra");
    s.write("rules/extra.yml", &extra("Extra, today."))
        .write(
            "team/more.yml",
            "rules:\n  - { name: more, description: \"More, today.\" }\n",
        )
        .write(
            "llmlint.yml",
            &ROOT_CONFIG.replace(
                "rules:\n",
                "plugins:\n  - ./rules/extra.yml\n  - ./team/more.yml\nrules:\n",
            ),
        );
    s.commit("feat: team rules");
    let expect = "    expect:\n      - { rule: extra, result: pass }\n      \
                  - { rule: more, result: pass }\n";
    s.cases(&format!(
        "{}{}",
        case_yaml(&s, "add-b", &before, expect),
        case_yaml(&s, "add-c", &changes_it, expect),
    ));
    s.verdicts(r#"{"r": true, "extra": true, "more": true}"#);

    // `team/` did not exist at the commit: the file goes where the config,
    // placed at the root, names it.
    let (case, tree) = run(&s, "add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    for path in ["rules/extra.yml", "team/more.yml"] {
        assert_eq!(placed_at(&case, path).as_deref(), Some(path), "{case:#}");
    }
    assert!(tree["team/more.yml"]
        .as_str()
        .unwrap()
        .contains("More, today."));
    assert!(tree["rules/extra.yml"]
        .as_str()
        .unwrap()
        .contains("Extra, today."));
    assert!(warning_keys(&case).is_empty(), "{case:#}");

    // A commit changing the file: today's stays, out of the diff, with a
    // warning.
    s.clear_logs();
    let (case, tree) = run(&s, "add-c");
    assert_eq!(
        warning_keys(&case),
        ["config-changed:rules/extra.yml"],
        "{case:#}"
    );
    assert!(tree["rules/extra.yml"]
        .as_str()
        .unwrap()
        .contains("Extra, today."));
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("+fn c() {}"), "{prompt}");
    assert!(!prompt.contains("Extra, changed."), "{prompt}");
}

#[test]
fn untracked_files_are_carried_and_left_as_they_were_and_gitignored_ones_are_not_discovered() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write(".gitignore", "docs/AGENTS.md\ntarget/\n")
        .write("docs/guide.md", "Guide.\n")
        .write("svc/x.rs", "fn x() {}\n");
    s.commit("chore: start");
    s.write("svc/x.rs", "fn x() { log(); }\n");
    let commit = s.commit("feat: log in x");
    // Never committed: a nested config, the rules file it loads, an
    // AGENTS.md in a directory with a historical counterpart; a gitignored
    // AGENTS.md; one in a gitignored directory.
    let untracked = [
        ("svc/llmlint.yml", NESTED),
        ("svc/rules.yml", NESTED_RULES),
        ("svc/AGENTS.md", "Service rules, untracked.\n"),
    ];
    for (path, text) in untracked {
        s.write(path, text);
    }
    s.write("docs/AGENTS.md", "Docs rules, gitignored.\n")
        .write("target/AGENTS.md", "Build output.\n");
    s.cases(&case_yaml(
        &s,
        "log-x",
        &commit,
        "    expect:\n      - { rule: svc_rule, relevant: true }\n",
    ));
    s.verdicts(r#"{"r": true, "svc_rule": true}"#);
    let (case, tree) = run(&s, "log-x");
    assert_eq!(case["status"], "passed", "{case:#}");
    // Each reached the judge with today's contents, at today's place, so the
    // nested config scopes `svc/` as it does today.
    for (path, text) in untracked {
        assert_eq!(placed_at(&case, path).as_deref(), Some(path), "{case:#}");
        assert_eq!(tree[path], text, "{path}: {tree:#}");
    }
    // Gitignored instruction files are neither carried nor warned about.
    for path in ["docs/AGENTS.md", "target/AGENTS.md"] {
        assert_eq!(placed_at(&case, path), None, "{case:#}");
        assert!(tree.get(path).is_none(), "{path}: {tree:#}");
        assert!(
            !case["warnings"].to_string().contains(path),
            "{path}: {case:#}"
        );
    }
    // In the user's checkout they are still untracked, and unchanged.
    let status = s.git(&["status", "--porcelain", "--untracked-files=all"]);
    for (path, text) in untracked {
        assert!(status.contains(&format!("?? {path}")), "{path}: {status}");
        assert_eq!(fs::read_to_string(s.root().join(path)).unwrap(), text);
    }
}

#[test]
fn oneharness_configs_named_by_a_config_and_beside_it_are_carried() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace(
            "version: 1\n",
            "version: 1\noneharness:\n  config: [harness/named.toml]\n",
        ),
    )
    .write("harness/base.toml", "model = \"base-model\"\n")
    .write("harness/named.toml", "extends = \"base.toml\"\n")
    .write("oneharness.toml", "model = \"beside\"\n");
    s.commit("chore: harness configs");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    let (case, tree) = run(&s, "add-b");
    for path in ["harness/named.toml", "harness/base.toml", "oneharness.toml"] {
        assert_eq!(placed_at(&case, path).as_deref(), Some(path), "{case:#}");
        assert!(tree.get(path).is_some(), "{path}: {tree:#}");
    }
    assert!(warning_keys(&case).is_empty(), "{case:#}");
}

#[test]
fn a_rules_file_outside_the_repository_is_used_where_it_is() {
    let s = Sandbox::new();
    let shared = s.base().join("shared.yml");
    std::fs::write(
        &shared,
        "rules:\n  - { name: shared, description: \"Shared rule.\" }\n",
    )
    .unwrap();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace(
            "rules:\n",
            &format!("plugins:\n  - {}\nrules:\n", shared.display()),
        ),
    );
    s.commit("chore: shared rules");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      - { rule: shared, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true, "shared": true}"#);
    let (case, _) = run(&s, "add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");

    // A remote plugin may load a local file by its absolute path: llmlint
    // reports that file as named by the remote plugin's URL, not a config's
    // path, and it too is used where it is.
    let remote = s.base().join("remote.yml");
    std::fs::write(
        &remote,
        format!("version: 1\nplugins:\n  - {}\n", shared.display()),
    )
    .unwrap();
    let url = remote.display().to_string().replace('\\', "/");
    let url = format!(
        "file://{}{url}",
        if url.starts_with('/') { "" } else { "/" }
    );
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("rules:\n", &format!("plugins:\n  - \"{url}@1\"\nrules:\n")),
    );
    let (case, _) = run(&s, "add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
}

#[test]
fn a_config_the_commit_changes_warns_until_acknowledged() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("llmlint.yml", &ROOT_CONFIG.replace("small", "smallish"))
        .write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b, loosen r");
    s.cases(&case_yaml(&s, "add-b", &commit, ""));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-b");
    assert_eq!(warning_keys(case), ["config-changed:llmlint.yml"]);
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(
        !prompt.contains("+version: 1") && !prompt.contains("smallish\""),
        "{prompt}"
    );

    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    acknowledge: [\"config-changed:llmlint.yml\"]\n",
    ));
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(case_ack(&report), json!(true));
}

fn case_ack(report: &Value) -> Value {
    case(report, "add-b")["warnings"][0]["acknowledged"].clone()
}

#[test]
fn a_config_and_its_rules_file_with_no_place_warn_that_the_config_wont_load_as_today() {
    let s = no_counterpart();
    s.write("newdir/llmlint.yml", NESTED)
        .write("newdir/rules.yml", NESTED_RULES);
    let (_, case) = check(&s, "add-b", &[]);
    let keys = warning_keys(&case);
    assert!(
        keys.contains(&"carried-not-placed:newdir/llmlint.yml".to_string()),
        "{case:#}"
    );
    assert!(
        keys.contains(&"carried-not-placed:newdir/rules.yml".to_string()),
        "{case:#}"
    );
    let rules = case["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["key"] == "carried-not-placed:newdir/rules.yml")
        .unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(rules.contains("will not load as today"), "{rules}");
    assert!(
        rules.contains("(newdir/llmlint.yml) is not carried"),
        "{rules}"
    );

    // Leaving the config out takes its rules file with it, silently.
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  ignore: [newdir/llmlint.yml, newdir/AGENTS.md]\n",
    );
    let (code, case) = check(&s, "add-b", &["--deny-warnings"]);
    assert_eq!(code, 0, "{case:#}");
}

/// A file long enough for git to see it renamed while edited.
const BODY: &str = "fn x() -> u32 {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n    \
                    let d = 4;\n    a + b + c + d + RET\n}\n";

#[test]
fn a_commit_merged_in_from_a_side_branch_has_its_directory_followed_forward() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("service/x.rs", &BODY.replace("RET", "0"));
    s.commit("chore: start");
    // On a side branch: the case's commit, then `service/` renamed `api/`.
    s.git(&["checkout", "-q", "-b", "side"]);
    s.write("service/x.rs", &BODY.replace("RET", "1"));
    let commit = s.commit("feat: x returns 1");
    s.git(&["mv", "service", "api"]);
    s.commit("refactor: service is api");
    s.git(&["checkout", "-q", "main"]);
    s.write("src/lib.rs", "fn a() {}\n");
    s.commit("feat: a on main");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    s.write("api/AGENTS.md", "API rules.\n");
    s.commit("docs: api rules");
    s.cases(&case_yaml(&s, "x", &commit, ""));
    let (_, case) = check(&s, "x", &["--deny-warnings"]);
    assert_eq!(
        placed_at(&case, "api/AGENTS.md").as_deref(),
        Some("service/AGENTS.md"),
        "{case:#}"
    );
}

#[test]
fn a_directory_holding_only_subdirectories_is_followed_by_their_files() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("pkg/inner/x.rs", "fn x() {}\n");
    s.commit("chore: start");
    s.write("pkg/inner/x.rs", "fn x() { 1 }\n");
    let commit = s.commit("feat: x returns 1");
    s.git(&["mv", "pkg", "lib"]);
    s.commit("refactor: pkg is lib");
    // Untracked, so the directory's tracked files are all below it.
    s.write("lib/AGENTS.md", "Library rules.\n");
    s.cases(&case_yaml(&s, "x", &commit, ""));
    let (_, case) = check(&s, "x", &["--deny-warnings"]);
    assert_eq!(
        placed_at(&case, "lib/AGENTS.md").as_deref(),
        Some("pkg/AGENTS.md"),
        "{case:#}"
    );
}

#[test]
fn files_out_of_reach_or_colliding_are_not_carried_with_a_warning() {
    let s = no_counterpart();
    // A config above the repository, which llmlint finds by walking up, and a
    // rules file named by a relative path leaving the repository.
    std::fs::write(
        s.base().join("llmlint.yml"),
        "version: 1\nrules:\n  - { name: above, description: \"From above.\" }\n",
    )
    .unwrap();
    std::fs::write(
        s.base().join("shared.yml"),
        "rules:\n  - { name: shared, description: \"Shared.\" }\n",
    )
    .unwrap();
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("rules:\n", "plugins:\n  - ../shared.yml\nrules:\n"),
    );
    // Two files mapped to one place.
    s.write("docs/AGENTS.md", "Docs rules.\n");
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  map:\n    newdir/AGENTS.md: src\n    docs/AGENTS.md: src\n",
    );
    let (_, case) = check(&s, "add-b", &[]);
    let keys = warning_keys(&case);
    // A file outside the repository is named by its resolved path as a user
    // writes it: `/`-separated, and on Windows `C:/...`, never `//?/C:/...`.
    let outside = |name: &str| {
        let path = dunce::canonicalize(s.base().join(name)).unwrap();
        let path = path.to_str().unwrap();
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_string()
        };
        format!("carried-not-placed:{path}")
    };
    let (above, shared) = (outside("llmlint.yml"), outside("shared.yml"));
    assert!(keys.contains(&above), "{keys:?}");
    assert!(keys.contains(&shared), "{keys:?}");
    assert!(
        keys.contains(&"instruction-not-placed:newdir/AGENTS.md".to_string()),
        "{keys:?}"
    );
    let collision = case["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["key"] == "instruction-not-placed:newdir/AGENTS.md")
        .unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        collision.contains("docs/AGENTS.md is already placed at src/AGENTS.md"),
        "{collision}"
    );
}

#[test]
fn a_config_the_commit_changes_where_today_carries_none_is_left_out() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("old/llmlint.yml", "version: 1\nrules: []\n")
        .write("old/o.rs", "fn o() {}\n");
    s.commit("chore: start");
    s.write(
        "old/llmlint.yml",
        "version: 1\nrules:\n  - { name: gone, description: \"Gone.\" }\n",
    )
    .write("old/o.rs", "fn o() { 1 }\n");
    let commit = s.commit("feat: o returns 1, with its rule");
    std::fs::remove_dir_all(s.root().join("old")).unwrap();
    s.commit("chore: drop old");
    s.cases(&case_yaml(&s, "o", &commit, ""));
    let (case, tree) = run(&s, "o");
    assert_eq!(
        warning_keys(&case),
        ["config-changed:old/llmlint.yml"],
        "{case:#}"
    );
    assert!(tree.get("old/llmlint.yml").is_none(), "{tree:#}");
    assert_eq!(tree["old/o.rs"], "fn o() { 1 }\n");
}

/// A nested config at `today` (loading `shared/rules.yml` by `reference`),
/// renamed there from `then` after the case's commit; the root config loads
/// the same rules file when `root_loads` is set.
fn shared_rules(then: &str, today: &str, reference: &str, root_loads: bool) -> Sandbox {
    let s = Sandbox::new();
    let root = if root_loads {
        ROOT_CONFIG.replace("rules:\n", "plugins:\n  - ./shared/rules.yml\nrules:\n")
    } else {
        ROOT_CONFIG.to_string()
    };
    s.write("llmlint.yml", &root)
        .write("src/lib.rs", "fn a() {}\n")
        .write(&format!("{then}/x.rs"), "fn x() {}\n")
        .write("shared/rules.yml", NESTED_RULES);
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let second = s.commit("feat: add b");
    std::fs::create_dir_all(s.root().join(today).parent().unwrap()).unwrap();
    s.git(&["mv", then, today]);
    s.write(
        &format!("{today}/llmlint.yml"),
        &NESTED.replace("./rules.yml", reference),
    );
    s.commit("refactor: move the service, with its own config");
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    s
}

#[test]
fn a_rules_file_whose_configs_were_placed_apart_or_out_of_reach_is_not_carried() {
    // Today `svc/` sits beside `shared/`; then it was two levels down, so its
    // `../shared/rules.yml` would be `deep/shared/rules.yml` while the root
    // config's is `shared/rules.yml`.
    let s = shared_rules("deep/service", "svc", "../shared/rules.yml", true);
    let (_, case) = check(&s, "add-b", &[]);
    assert_eq!(
        placed_at(&case, "svc/llmlint.yml").as_deref(),
        Some("deep/service/llmlint.yml"),
        "{case:#}"
    );
    let message = warning(&case, "carried-not-placed:shared/rules.yml");
    assert!(
        message.contains("placed apart")
            && message.contains("deep/shared/rules.yml")
            && message.contains(", shared/rules.yml"),
        "{message}"
    );

    // Today `a/svc/` reaches `shared/` by `../../`; then it sat at the root's
    // `svc/`, from where that path leaves the repository.
    let s = shared_rules("svc", "a/svc", "../../shared/rules.yml", false);
    let (_, case) = check(&s, "add-b", &[]);
    assert_eq!(
        placed_at(&case, "a/svc/llmlint.yml").as_deref(),
        Some("svc/llmlint.yml"),
        "{case:#}"
    );
    let message = warning(&case, "carried-not-placed:shared/rules.yml");
    assert!(message.contains("leaves the repository"), "{message}");
}

/// The message of the case's warning keyed `key`.
fn warning(case: &Value, key: &str) -> String {
    case["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["key"] == key)
        .unwrap_or_else(|| panic!("no warning {key}: {case:#}"))["message"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `pkg/`'s config loads `./rules/base.yml`, which loads `./more/extra.yml`
/// in turn: each rules file is placed only once the file loading it is, from
/// where that one went.
const CHAIN_CONFIG: &str =
    "version: 1\nfiles:\n  include: [\"**\"]\nplugins:\n  - ./rules/base.yml\n";
const CHAIN_BASE: &str = "plugins:\n  - ./more/extra.yml\nrules:\n  \
     - { name: base_rule, description: \"Base, today.\" }\n";
const CHAIN_EXTRA: &str = "rules:\n  - { name: extra_rule, description: \"Extra, today.\" }\n";

#[test]
fn a_rules_file_another_rules_file_loads_goes_where_its_loader_went() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("pkg/llmlint.yml", CHAIN_CONFIG)
        .write(
            "pkg/rules/base.yml",
            "rules:\n  - { name: base_rule, description: \"Base, at first.\" }\n",
        )
        .write("pkg/x.rs", "fn x() {}\n");
    s.commit("chore: start");
    s.write("pkg/x.rs", "fn x() { y(); }\n");
    let in_pkg = s.commit("feat: call y");
    // After the commit: `pkg/` is renamed `lib/`, and the loaded rules file
    // gains a rules file of its own, which did not exist at the commit.
    s.git(&["mv", "pkg", "lib"]);
    s.write("lib/rules/base.yml", CHAIN_BASE)
        .write("lib/rules/more/extra.yml", CHAIN_EXTRA);
    s.commit("refactor: pkg is lib, with chained rules");
    s.cases(&case_yaml(
        &s,
        "in-pkg",
        &in_pkg,
        "    expect:\n      - { rule: base_rule, result: pass }\n      \
         - { rule: extra_rule, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true, "base_rule": true, "extra_rule": true}"#);

    let (case, tree) = run(&s, "in-pkg");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    for (current, at) in [
        ("lib/llmlint.yml", "pkg/llmlint.yml"),
        ("lib/rules/base.yml", "pkg/rules/base.yml"),
        ("lib/rules/more/extra.yml", "pkg/rules/more/extra.yml"),
    ] {
        assert_eq!(placed_at(&case, current).as_deref(), Some(at), "{case:#}");
    }
    assert_eq!(tree["pkg/rules/more/extra.yml"], CHAIN_EXTRA);
    assert_eq!(tree["pkg/rules/base.yml"], CHAIN_BASE);
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Extra, today."), "{prompt}");
    assert!(prompt.contains("Base, today."), "{prompt}");
    assert!(!prompt.contains("Base, at first."), "{prompt}");
    // The commit's own change, and none of the carried rules files.
    assert!(prompt.contains("+fn x() { y(); }"), "{prompt}");
    assert!(!prompt.contains("+  - ./more/extra.yml"), "{prompt}");

    // Leaving out a loader takes what it loads with it, without a warning.
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  ignore: [\"lib/llmlint.yml\"]\n",
    );
    let (_, case) = check(&s, "in-pkg", &[]);
    assert!(
        warning_keys(&case).is_empty(),
        "an ignored config takes the files it loads with it: {case:#}"
    );
    assert!(
        placed_at(&case, "lib/rules/more/extra.yml").is_none(),
        "{case:#}"
    );
    s.write(
        "llmlint-test.yaml",
        "instructions:\n  ignore: [\"lib/rules/base.yml\"]\n",
    );
    let (_, case) = check(&s, "in-pkg", &[]);
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert!(
        placed_at(&case, "lib/rules/more/extra.yml").is_none(),
        "{case:#}"
    );
    s.remove("llmlint-test.yaml");

    // A loader with no place leaves what it loads without one: each file down
    // the chain warns, naming the file that would have loaded it.
    let renamed = |text: &str| text.replace("_rule", "_new").replace("today", "new");
    s.write("newpkg/llmlint.yml", CHAIN_CONFIG)
        .write("newpkg/rules/base.yml", &renamed(CHAIN_BASE))
        .write("newpkg/rules/more/extra.yml", &renamed(CHAIN_EXTRA));
    s.commit("feat: newpkg, with chained rules of its own");
    let (_, case) = check(&s, "in-pkg", &[]);
    assert_eq!(
        warning_keys(&case),
        [
            "carried-not-placed:newpkg/llmlint.yml",
            "carried-not-placed:newpkg/rules/base.yml",
            "carried-not-placed:newpkg/rules/more/extra.yml",
        ],
        "{case:#}"
    );
    assert!(
        warning(&case, "carried-not-placed:newpkg/rules/more/extra.yml")
            .contains("the config that loads it (newpkg/rules/base.yml) is not carried"),
        "{case:#}"
    );
}

/// `instructions.names` decides which files are instruction files: one with a
/// custom name is discovered today, follows its directory's rename back, and
/// replaces the historical ones of that name, while a default-named file is
/// then neither carried nor removed. With the default names, the reverse.
#[test]
fn custom_instruction_names_decide_discovery_cleanup_and_placement() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("AGENTS.md", "Agents, as they were.\n")
        .write("docs/GUIDE.md", "Guide, as it was.\n")
        .write("old/GUIDE.md", "An old guide.\n")
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.git(&["mv", "docs", "handbook"]);
    s.git(&["rm", "-q", "old/GUIDE.md"]);
    s.commit("refactor: docs/ is handbook/, without the old guide");
    s.write("handbook/GUIDE.md", "Guide, today.\n")
        .write("AGENTS.md", "Agents, today.\n");
    s.commit("docs: today's guide");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);

    s.write("llmlint-test.yaml", "instructions:\n  names: [GUIDE.md]\n");
    let (case, tree) = run(&s, "add-b");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert_eq!(
        placed_at(&case, "handbook/GUIDE.md").as_deref(),
        Some("docs/GUIDE.md"),
        "{case:#}"
    );
    assert!(placed_at(&case, "AGENTS.md").is_none(), "{case:#}");
    assert_eq!(tree["docs/GUIDE.md"], "Guide, today.\n", "{tree:#}");
    assert!(tree.get("old/GUIDE.md").is_none(), "{tree:#}");
    assert!(tree.get("handbook/GUIDE.md").is_none(), "{tree:#}");
    assert_eq!(tree["AGENTS.md"], "Agents, as they were.\n", "{tree:#}");

    s.remove("llmlint-test.yaml");
    s.clear_logs();
    let (case, tree) = run(&s, "add-b");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert_eq!(
        placed_at(&case, "AGENTS.md").as_deref(),
        Some("AGENTS.md"),
        "{case:#}"
    );
    assert!(placed_at(&case, "handbook/GUIDE.md").is_none(), "{case:#}");
    assert_eq!(tree["AGENTS.md"], "Agents, today.\n", "{tree:#}");
    assert_eq!(tree["docs/GUIDE.md"], "Guide, as it was.\n", "{tree:#}");
    assert_eq!(tree["old/GUIDE.md"], "An old guide.\n", "{tree:#}");
}

/// Rules files that load one another in a loop (llmlint loads each once) are
/// all carried: the loop is entered where a config loads it. A reference from
/// inside the loop that would lead elsewhere from the historical places than
/// where its file was placed is named in a warning, not silently followed.
#[test]
fn rules_files_loading_one_another_in_a_loop_are_carried() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("src/lib.rs", "fn a() {}\n");
    s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let commit = s.commit("feat: add b");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("rules:\n", "plugins:\n  - ./rules/a.yml\nrules:\n"),
    )
    .write(
        "rules/a.yml",
        "plugins:\n  - ./b.yml\nrules:\n  - { name: a_rule, description: \"A holds.\" }\n",
    )
    .write(
        "rules/b.yml",
        "plugins:\n  - ./a.yml\nrules:\n  - { name: b_rule, description: \"B holds.\" }\n",
    );
    s.commit("chore: rules loading each other");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      - { rule: a_rule, result: pass }\n      - { rule: b_rule, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true, "a_rule": true, "b_rule": true}"#);
    let (case, tree) = run(&s, "add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert!(warning_keys(&case).is_empty(), "{case:#}");
    assert!(
        tree["rules/a.yml"]
            .as_str()
            .is_some_and(|t| t.contains("A holds.")),
        "{tree:#}"
    );
    assert!(
        tree["rules/b.yml"]
            .as_str()
            .is_some_and(|t| t.contains("B holds.")),
        "{tree:#}"
    );

    // Today `svc/a.yml` reaches `b.yml` by `../svc/b.yml`. Then `svc/` was
    // `old/`: `a.yml` goes to `old/a.yml`, its reference leads to `svc/b.yml`,
    // and from there `./a.yml` leads to `svc/a.yml`, not back to `old/a.yml`.
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("old/x.rs", "fn x() {}\n");
    s.commit("chore: start");
    s.write("old/x.rs", "fn x() { y(); }\n");
    let commit = s.commit("feat: call y");
    s.git(&["mv", "old", "svc"]);
    s.write("svc/llmlint.yml", &NESTED.replace("./rules.yml", "./a.yml"))
        .write(
            "svc/a.yml",
            "plugins:\n  - ../svc/b.yml\nrules:\n  - { name: a_rule, description: \"A holds.\" }\n",
        )
        .write(
            "svc/b.yml",
            "plugins:\n  - ./a.yml\nrules:\n  - { name: b_rule, description: \"B holds.\" }\n",
        );
    s.commit("refactor: rename old to svc, with looping rules");
    s.cases(&case_yaml(&s, "call-y", &commit, ""));
    let (_, case) = check(&s, "call-y", &[]);
    assert_eq!(
        placed_at(&case, "svc/llmlint.yml").as_deref(),
        Some("old/llmlint.yml"),
        "{case:#}"
    );
    assert_eq!(placed_at(&case, "svc/a.yml"), None, "{case:#}");
    let message = warning(&case, "carried-not-placed:svc/a.yml");
    assert!(
        message.contains("in a loop of rules files")
            && message.contains("\"./a.yml\"")
            && message.contains("to svc/a.yml, not to old/a.yml"),
        "{message}"
    );
}
