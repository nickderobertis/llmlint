//! Register a commit, then run it: the case passes or fails on what llmlint
//! says about exactly that commit's change.

use serde_json::json;

use crate::support::*;

/// A repository with a root config and two commits: the root adds `a`, the
/// second (`feat: add b`) adds `b`.
pub fn two_commits() -> (Sandbox, String, String) {
    let s = Sandbox::new();
    s.write("llmlint.yml", ROOT_CONFIG)
        .write("AGENTS.md", "Keep functions small.\n")
        .write("src/lib.rs", "fn a() {}\n");
    let root = s.commit("chore: start");
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\n");
    let second = s.commit("feat: add b");
    (s, root, second)
}

#[test]
fn register_then_run_judges_the_commit_and_passes_its_expectations() {
    let (s, root, second) = two_commits();
    let (code, registered) = s.json(&["register", "HEAD"]);
    assert_eq!(code, 0, "{registered:#}");
    assert_eq!(registered["file"], "llmlint-tests/cases.yaml");
    assert_eq!(registered["selected"], true);
    assert_eq!(registered["case"]["name"], "feat-add-b");
    assert_eq!(registered["case"]["commit"], second.as_str());
    assert_eq!(registered["case"]["base"], root.as_str());
    assert_eq!(registered["case"]["subject"], "feat: add b");

    // The user writes the expectations under the registered case.
    let path = s.root().join("llmlint-tests/cases.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let text = text.replace("expect: []", "expect:\n  - rule: r\n    result: fail");
    assert!(text.contains("result: fail"), "{text}");
    std::fs::write(&path, text).unwrap();
    s.verdicts(r#"{"r": {"holds": false, "rationale": "b is new", "violations": []}}"#);
    // Today's instructions and rule differ from the commit's, uncommitted.
    s.write("AGENTS.md", "Keep functions small, today.\n")
        .write(
            "llmlint.yml",
            &ROOT_CONFIG.replace("Functions are small.", "Functions are small today."),
        );

    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 0, "{report:#}");
    let case = case(&report, "feat-add-b");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert_eq!(
        case["expectations"],
        json!([{"rule": "r", "expected": {"result": "fail"}, "outcome": "met", "actual": "fail"}])
    );
    // The judge's tree: the commit's after-state under today's instruction
    // file and config.
    let tree = &s.trees()[0]["files"];
    assert_eq!(tree["src/lib.rs"], "fn a() {}\nfn b() {}\n", "{tree:#}");
    assert_eq!(tree["AGENTS.md"], "Keep functions small, today.\n");
    assert!(
        tree["llmlint.yml"]
            .as_str()
            .unwrap()
            .contains("Functions are small today."),
        "{tree:#}"
    );
    // llmlint judged exactly the commit's change: `src/lib.rs`, with `b`
    // added, and neither laid-over file.
    let prompt = s.prompts()[0]["system"].as_str().unwrap().to_string();
    assert!(prompt.contains("Functions are small today."), "{prompt}");
    assert!(prompt.contains("+fn b() {}"), "{prompt}");
    assert!(prompt.contains("+++ b/src/lib.rs"), "{prompt}");
    for laid_over in ["AGENTS.md", "llmlint.yml"] {
        assert!(!prompt.contains(&format!("+++ b/{laid_over}")), "{prompt}");
    }
    assert!(!prompt.contains("+Keep functions small"), "{prompt}");
}

/// A commit id written in upper case names the same commit, and its base the
/// same parent, as git's lower-case spelling: the case checks ready.
#[test]
fn a_case_written_with_upper_case_ids_is_the_same_commit() {
    let (s, root, second) = two_commits();
    s.cases(&format!(
        "  - name: upper\n    commit: {}\n    base: {}\n",
        second.to_ascii_uppercase(),
        root.to_ascii_uppercase()
    ));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 0, "{report:#}");
    let case = case(&report, "upper");
    assert_eq!(case["status"], "ready", "{case:#}");
    assert_eq!(case["commit"], second.as_str(), "{case:#}");
}
