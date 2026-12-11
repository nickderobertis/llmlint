//! llmlint judges exactly the commit's change: whatever `diff_base` today's
//! config or the environment names, for an added file, a root commit, and
//! never a carried file.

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
