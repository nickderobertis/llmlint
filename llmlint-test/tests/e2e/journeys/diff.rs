//! llmlint judges exactly the commit's change: whatever `diff_base` today's
//! config or the environment names, for an added file, a root commit, and
//! never a carried file.

use serde_json::json;

use super::basics::two_commits;
use crate::support::*;

fn system_prompts(s: &Sandbox) -> Vec<String> {
    s.prompts()
        .iter()
        .map(|p| p["system"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_diff_is_the_commits_own_whatever_diff_base_config_or_environment_name() {
    let (s, root, _) = two_commits();
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\nfn c() {}\n");
    let third = s.commit("feat: add c");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("version: 1\n", &format!("version: 1\ndiff_base: {root}\n")),
    );
    s.commit("chore: pin the diff base");
    s.cases(&case_yaml(
        &s,
        "add-c",
        &third,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let judged_alone = |env: &[(&str, &str)]| {
        s.clear_logs();
        let (code, report) = s.json_env(&["run"], env);
        assert_eq!(code, 0, "{env:?}: {report:#}");
        let prompts = system_prompts(&s);
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert!(prompts[0].contains("+fn c() {}"), "{env:?}: {}", prompts[0]);
        assert!(
            !prompts[0].contains("+fn b() {}"),
            "{env:?}: b was the parent's: {}",
            prompts[0]
        );
    };
    // Today's config names the root as its diff base.
    judged_alone(&[]);
    // The environment does, with today's config (uncommitted) naming none.
    s.write("llmlint.yml", ROOT_CONFIG);
    judged_alone(&[("LLMLINT_DIFF_BASE", root.as_str())]);
}

#[test]
fn an_llmlint_arg_that_moves_the_diff_or_its_base_is_refused_by_name() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    for (args, named) in [
        (r#"llmlint.args=["--diff-base", "HEAD~3"]"#, "`--diff-base`"),
        (
            r#"llmlint.args=["--diff-base=HEAD~3"]"#,
            "`--diff-base=HEAD~3`",
        ),
        (r#"llmlint.args=["--config", "x.yml"]"#, "`--config`"),
        (r#"llmlint.args=["--format", "human"]"#, "`--format`"),
        (r#"llmlint.args=["src/lib.rs"]"#, "src/lib.rs"),
        // clap's attached and clustered short spellings of `--config`.
        (r#"llmlint.args=["-cother.yml"]"#, "`-cother.yml`"),
        (r#"llmlint.args=["-vc", "other.yml"]"#, "`-vc`"),
        // An option llmlint lint does not have is never passed on.
        (r#"llmlint.args=["--confg", "x.yml"]"#, "`--confg`"),
        // An option missing its value, and a flag given one.
        (r#"llmlint.args=["--model"]"#, "`--model` needs a value"),
        (
            r#"llmlint.args=["--rationales=yes"]"#,
            "`--rationales=yes`: `--rationales` takes no value",
        ),
    ] {
        let out = s.cmd(&["run", "--set", args]).output().unwrap();
        assert_eq!(code(&out), 2, "{args}: {out:?}");
        let err = stderr(&out);
        assert!(
            err.contains("llmlint.args") && err.contains(named),
            "{args}: {err}"
        );
    }
    assert!(s.judge_calls().is_empty());
}

#[test]
fn an_added_file_is_judged_as_its_full_patch() {
    let (s, _, _) = two_commits();
    s.write("src/new.rs", "fn one() {}\nfn two() {}\n");
    let added = s.commit("feat: add new.rs");
    s.cases(&case_yaml(
        &s,
        "add-new",
        &added,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
    let prompt = &system_prompts(&s)[0];
    assert!(prompt.contains("+fn one() {}\n+fn two() {}"), "{prompt}");
    assert!(!prompt.contains("+fn b() {}"), "{prompt}");
}

#[test]
fn a_root_commit_is_judged_against_the_empty_tree() {
    let (s, root, _) = two_commits();
    s.cases(&case_yaml(
        &s,
        "start",
        &root,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    let text = std::fs::read_to_string(s.root().join("llmlint-tests/cases.yaml")).unwrap();
    assert!(text.contains("base: null"), "{text}");
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
    let prompt = &system_prompts(&s)[0];
    assert!(prompt.contains("+fn a() {}"), "{prompt}");
    // The root commit adds the config: today's stays, out of the diff, with a
    // warning; the AGENTS.md it adds is its own change, judged, with a notice.
    assert!(!prompt.contains("+version: 1"), "{prompt}");
    assert!(prompt.contains("+Keep functions small."), "{prompt}");
    let case = case(&report, "start");
    assert_eq!(
        warning_keys(case),
        ["config-changed:llmlint.yml"],
        "{case:#}"
    );
    assert_eq!(
        case["notices"][0]["key"], "instruction-changed:AGENTS.md",
        "{case:#}"
    );
}

#[test]
fn carried_files_today_differ_from_history_yet_never_enter_the_diff() {
    let (s, _, second) = two_commits();
    s.write("AGENTS.md", "Keep functions tiny, today.\n");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("Functions are small.", "Functions are tiny."),
    );
    s.commit("docs: tighten the rules");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
    let prompt = &system_prompts(&s)[0];
    assert!(
        prompt.contains("Functions are tiny."),
        "today's rule: {prompt}"
    );
    assert!(!prompt.contains("+Keep functions tiny"), "{prompt}");
    assert!(!prompt.contains("+version: 1"), "{prompt}");
    // The judge's tree holds today's AGENTS.md.
    let tree = &s.trees()[0]["files"];
    assert_eq!(
        tree["AGENTS.md"], "Keep functions tiny, today.\n",
        "{tree:#}"
    );
}

/// A commit that deletes one file, renames another and turns a third into a
/// symlink is judged as exactly that change: the judge's tree is the commit's
/// after-state, and the diff it reads carries the deletion, the rename and the
/// type change, none of them a later commit's.
#[cfg(unix)]
#[test]
fn a_commit_that_deletes_renames_and_retypes_files_is_judged_as_that_change() {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("AGENTS.md", "Keep functions small.\n")
        .write("src/lib.rs", "fn a() {}\n")
        .write("src/gone.rs", "fn gone() {}\n")
        .write(
            "src/old.rs",
            "fn kept_one() {}\nfn kept_two() {}\nfn kept_three() {}\n",
        )
        .write("src/link.rs", "fn was_a_file() {}\n");
    s.commit("chore: start");
    s.git(&["rm", "-q", "src/gone.rs"]);
    s.git(&["mv", "src/old.rs", "src/moved.rs"]);
    s.remove("src/link.rs").symlink("src/link.rs", "lib.rs");
    let commit = s.commit("refactor: drop gone, move old, link lib");
    s.write("src/later.rs", "fn later() {}\n");
    s.commit("feat: a later change");
    s.cases(&case_yaml(
        &s,
        "reshape",
        &commit,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(case(&report, "reshape")["status"], "passed", "{report:#}");

    let tree = &s.trees()[0]["files"];
    assert!(tree.get("src/gone.rs").is_none(), "deleted: {tree:#}");
    assert!(tree.get("src/old.rs").is_none(), "moved away: {tree:#}");
    assert_eq!(
        tree["src/moved.rs"], "fn kept_one() {}\nfn kept_two() {}\nfn kept_three() {}\n",
        "{tree:#}"
    );
    assert_eq!(
        tree["src/link.rs"],
        json!({"symlink": "lib.rs"}),
        "{tree:#}"
    );
    assert!(
        tree.get("src/later.rs").is_none(),
        "a later commit's: {tree:#}"
    );

    // llmlint reviews the files the change leaves (a deleted file and a
    // symlink are not target files), so the rename is what its diff shows:
    // a rename, not an addition, because the commit's change was applied as
    // its own diff over its parent.
    let prompt = &system_prompts(&s)[0];
    assert!(
        prompt.contains("rename from src/old.rs\nrename to src/moved.rs"),
        "the rename: {prompt}"
    );
    assert!(!prompt.contains("+fn kept_one() {}"), "{prompt}");
    assert!(!prompt.contains("fn later()"), "{prompt}");
    assert!(!prompt.contains("+Keep functions small."), "{prompt}");
}
