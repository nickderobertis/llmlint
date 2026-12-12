//! The two packages' release paths, held apart: llmlint (release.yml, the root
//! release-plz.toml, tags `v*`) and llmlint-test (release-llmlint-test.yml,
//! llmlint-test/release-plz.toml, tags `llmlint-test-v*`).
//!
//! GitHub is the only thing that runs the workflows, so their files are the
//! interface under test, read as GitHub evaluates them: a release event runs a
//! job when its `if:` holds and every job it needs ran. What the workflows run
//! is run for real wherever it can be: release-plz.yml's baseline and
//! auto-merge steps in a scratch repository (GitHub's API answered by a
//! stand-in `gh`) and the guard that self-activates the crate publish. The
//! pinned release-plz itself, run over each package's configuration, is the
//! `release-plz` project's (`tests/release-plz/`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::process::Output;

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate lives one level below the repository root")
        .to_path_buf()
}

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

fn workflow(name: &str) -> Value {
    serde_saphyr::from_str(&read(&format!(".github/workflows/{name}"))).unwrap()
}

fn toml_doc(path: &str) -> toml::Value {
    toml::from_str(&read(path)).unwrap_or_else(|e| panic!("{path} is not TOML: {e}"))
}

fn jobs(doc: &Value) -> &serde_json::Map<String, Value> {
    doc["jobs"].as_object().expect("a workflow has jobs")
}

fn needs(job: &Value) -> Vec<String> {
    match &job["needs"] {
        Value::String(n) => vec![n.clone()],
        Value::Array(ns) => ns.iter().map(|n| n.as_str().unwrap().to_string()).collect(),
        _ => vec![],
    }
}

/// An `if:` without its `${{ }}`.
fn bare(condition: &str) -> &str {
    let c = condition.trim();
    c.strip_prefix("${{")
        .and_then(|c| c.strip_suffix("}}"))
        .unwrap_or(c)
        .trim()
}

/// Whether a job's `if:` can hold for a release of `tag`. Its tag guard
/// (`startsWith(github.event.release.tag_name, '…')`, case-insensitive as
/// GitHub's is) is decided; any other condition (a secret's presence, a
/// repository variable) may hold. A condition this does not model fails the
/// test rather than being guessed.
fn condition_may_hold(condition: &str, tag: &str) -> bool {
    let c = bare(condition);
    for status in ["always()", "failure()", "cancelled()", "success()", "||"] {
        assert!(
            !c.contains(status),
            "`{c}` overrides how a skipped need propagates; model it here first"
        );
    }
    c.split("&&").all(|part| {
        let part = part.trim();
        match part
            .strip_prefix("startsWith(github.event.release.tag_name, '")
            .and_then(|p| p.strip_suffix("')"))
        {
            Some(prefix) => tag.to_lowercase().starts_with(&prefix.to_lowercase()),
            None => {
                assert!(
                    !part.contains("tag_name") && !part.contains("github.ref"),
                    "`{part}` reads the tag in a form not modelled here"
                );
                true
            }
        }
    })
}

/// The jobs of `doc` a release of `tag` may run: each whose `if:` may hold
/// and whose every need may run (a skipped need skips its dependents).
fn runnable(doc: &Value, tag: &str) -> BTreeSet<String> {
    fn may_run(jobs: &serde_json::Map<String, Value>, id: &str, tag: &str) -> bool {
        let job = &jobs[id];
        job["if"]
            .as_str()
            .is_none_or(|c| condition_may_hold(c, tag))
            && needs(job).iter().all(|n| may_run(jobs, n, tag))
    }
    let jobs = jobs(doc);
    jobs.keys()
        .filter(|id| may_run(jobs, id, tag))
        .cloned()
        .collect()
}

/// Every workflow a published GitHub Release triggers.
fn release_workflows() -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(repo_root().join(".github/workflows")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let doc: Value = serde_saphyr::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if doc["on"].get("release").is_some() {
            out.insert(name, doc);
        }
    }
    out
}

/// A `v*` release runs release.yml's jobs and none of
/// release-llmlint-test.yml's; an `llmlint-test-v*` release the reverse. No
/// other workflow runs on a release.
#[test]
fn each_package_release_runs_only_its_own_release_workflow() {
    let workflows = release_workflows();
    assert_eq!(
        workflows.keys().collect::<Vec<_>>(),
        ["release-llmlint-test.yml", "release.yml"],
        "a workflow added on `release` must say whose release it runs"
    );
    for doc in workflows.values() {
        assert_eq!(
            doc["on"]["release"]["types"],
            serde_json::json!(["published"])
        );
    }
    let all = |name: &str| -> BTreeSet<String> { jobs(&workflows[name]).keys().cloned().collect() };
    for tag in ["v0.4.15", "v1.0.0"] {
        assert_eq!(
            runnable(&workflows["release.yml"], tag),
            all("release.yml"),
            "{tag}"
        );
        assert!(
            runnable(&workflows["release-llmlint-test.yml"], tag).is_empty(),
            "{tag}"
        );
    }
    for tag in ["llmlint-test-v0.1.0", "llmlint-test-v0.2.0"] {
        assert!(runnable(&workflows["release.yml"], tag).is_empty(), "{tag}");
        assert_eq!(
            runnable(&workflows["release-llmlint-test.yml"], tag),
            all("release-llmlint-test.yml"),
            "{tag}"
        );
    }
}

/// release.yml's jobs, their `needs` and their conditions as llmlint's
/// release ran them before llmlint-test was released beside it, the tag
/// guard on its two root jobs aside: a `v*` release still runs every build,
/// publish and verification job, under the same conditions.
#[test]
fn a_v_release_still_runs_every_job_llmlints_release_ran_under_the_same_conditions() {
    const TAG_GUARD: &str = "startsWith(github.event.release.tag_name, 'v')";
    let before: [(&str, &[&str], Option<&str>); 11] = [
        ("build-wheels", &["verdict"], None),
        ("darwin", &["verdict"], None),
        ("guard", &[], None),
        (
            "publish-crate",
            &["darwin", "guard", "verdict"],
            Some("needs.guard.outputs.publish == 'true'"),
        ),
        (
            "publish-pypi",
            &["build-wheels", "darwin"],
            Some("vars.PYPI_PUBLISH == 'true'"),
        ),
        ("upload", &["darwin", "verdict"], None),
        ("upload-darwin", &["darwin"], None),
        ("verdict", &[], None),
        ("verify-attestation", &["upload", "upload-darwin"], None),
        (
            "verify-crate",
            &["guard", "publish-crate"],
            Some("needs.guard.outputs.publish == 'true'"),
        ),
        (
            "verify-pypi",
            &["publish-pypi"],
            Some("vars.PYPI_PUBLISH == 'true'"),
        ),
    ];
    let doc = workflow("release.yml");
    let mut now: Vec<(String, Vec<String>, Option<String>)> = jobs(&doc)
        .iter()
        .map(|(id, job)| {
            let mut n = needs(job);
            n.sort();
            (
                id.clone(),
                n,
                job["if"].as_str().map(|c| bare(c).to_string()),
            )
        })
        .collect();
    now.sort();
    let expected: Vec<(String, Vec<String>, Option<String>)> = before
        .iter()
        .map(|(id, n, c)| {
            let guarded = n.is_empty().then_some(TAG_GUARD);
            (
                id.to_string(),
                n.iter().map(|s| s.to_string()).collect(),
                c.or(guarded).map(str::to_string),
            )
        })
        .collect();
    assert_eq!(now, expected);
}

/// llmlint-test's manifest allows publishing to crates.io, its own
/// release-plz configuration releases it, and the two packages carry
/// distinct tag names and changelogs. The root configuration names no
/// llmlint-test package (release-plz refuses an override outside the
/// workspace it reads; `release_plz_versions_each_package_…` runs it).
#[test]
fn llmlint_test_is_published_and_released_under_its_own_tag_and_changelog() {
    let manifest = toml_doc("llmlint-test/Cargo.toml");
    assert_eq!(manifest["package"]["name"].as_str(), Some("llmlint-test"));
    assert_ne!(
        manifest["package"]
            .get("publish")
            .and_then(toml::Value::as_bool),
        Some(false),
        "llmlint-test/Cargo.toml must allow publishing"
    );
    assert!(
        manifest["package"]
            .get("publish")
            .is_none_or(|p| p.as_bool() == Some(true)),
        "publish names registries: {:?}",
        manifest["package"].get("publish")
    );

    let root = toml_doc("release-plz.toml");
    let test = toml_doc("llmlint-test/release-plz.toml");
    let packages = |doc: &toml::Value| -> Vec<(String, Option<bool>)> {
        doc.get("package")
            .and_then(toml::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|p| {
                (
                    p["name"].as_str().unwrap().to_string(),
                    p.get("release").and_then(toml::Value::as_bool),
                )
            })
            .collect()
    };
    assert!(
        !packages(&root)
            .iter()
            .any(|(n, _)| n.starts_with("llmlint-test")),
        "the root release-plz.toml names an llmlint-test package"
    );
    let released: Vec<String> = packages(&test)
        .into_iter()
        .filter(|(_, release)| *release != Some(false))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(released, ["llmlint-test"]);
    assert_ne!(
        test["workspace"]
            .get("release")
            .and_then(toml::Value::as_bool),
        Some(false)
    );

    let field = |doc: &toml::Value, key: &str| {
        doc["workspace"]
            .get(key)
            .and_then(toml::Value::as_str)
            .map(str::to_string)
    };
    assert_eq!(
        field(&root, "git_tag_name").as_deref(),
        Some("v{{ version }}")
    );
    assert_eq!(
        field(&test, "git_tag_name").as_deref(),
        Some("llmlint-test-v{{ version }}")
    );
    assert_eq!(
        field(&test, "git_release_name").as_deref(),
        Some("llmlint-test-v{{ version }}")
    );
    // Neither sets changelog_path, so each package's changelog is the one
    // beside its own Cargo.toml: CHANGELOG.md and llmlint-test/CHANGELOG.md.
    for doc in [&root, &test] {
        assert!(doc["workspace"].get("changelog_path").is_none());
        for (_, package) in doc
            .get("package")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
        {
            assert!(package.get("changelog_path").is_none());
        }
    }
    assert!(repo_root().join("CHANGELOG.md").is_file());
    assert!(repo_root().join("llmlint-test/CHANGELOG.md").is_file());
}

/// An llmlint-test release is never the repository's latest: llmlint's
/// scripts/install.sh installs `releases/latest`, and its copies already in
/// use cannot change. llmlint's own releases stay latest.
#[test]
fn an_llmlint_test_release_is_never_the_repositorys_latest() {
    let test = toml_doc("llmlint-test/release-plz.toml");
    assert_eq!(
        test["workspace"]
            .get("git_release_latest")
            .and_then(toml::Value::as_bool),
        Some(false)
    );
    for (_, package) in test
        .get("package")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        assert_ne!(
            package
                .get("git_release_latest")
                .and_then(toml::Value::as_bool),
            Some(true)
        );
    }
    let root = toml_doc("release-plz.toml");
    assert_ne!(
        root["workspace"]
            .get("git_release_latest")
            .and_then(toml::Value::as_bool),
        Some(false)
    );
    assert!(read("scripts/install.sh").contains("/releases/latest"));
}

/// A step's `run` from release-plz.yml's `release-plz` job, by name.
fn plz_step(name: &str) -> Value {
    let doc = workflow("release-plz.yml");
    doc["jobs"]["release-plz"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("release-plz.yml has no step {name:?}"))
        .clone()
}

/// Whether a step runs on a push whose head commit is `message`, as GitHub
/// evaluates the `!startsWith(github.event.head_commit.message, '…')` guard.
fn step_runs_on(step: &Value, message: &str) -> bool {
    let Some(condition) = step["if"].as_str() else {
        return true;
    };
    let prefix = bare(condition)
        .strip_prefix("!startsWith(github.event.head_commit.message, '")
        .and_then(|p| p.strip_suffix("')"))
        .unwrap_or_else(|| panic!("an `if:` not modelled here: {condition}"));
    !message.to_lowercase().starts_with(&prefix.to_lowercase())
}

const RELEASE_PR: &str = "Open or update the release PR";
const TEST_RELEASE_PR: &str = "Open or update llmlint-test's release PR";
const AUTO_MERGE: &str = "Auto-merge the release PR when the gate is green";
const TEST_AUTO_MERGE: &str = "Auto-merge llmlint-test's release PR when the gate is green";

/// Merging one package's release commit opens no other release PR for that
/// package, and never stops the other's from being opened, updated or
/// auto-merged; each package's step runs release-plz on its own workspace.
/// The squash subject a release commit lands with is its PR's title, which
/// llmlint-test's release-plz.toml sets to what its guard matches.
#[test]
fn a_release_commit_skips_only_its_own_packages_release_pr() {
    let llmlint_release = "chore: release v0.4.15 (#282)";
    let test_release = "chore(llmlint-test): release v0.1.1 (#300)";
    let ordinary = "feat(llmlint-test): register commits by subject (#301)";
    for (message, llmlint_runs, test_runs) in [
        (llmlint_release, false, true),
        (test_release, true, false),
        (ordinary, true, true),
    ] {
        for (step, runs) in [
            (RELEASE_PR, llmlint_runs),
            (AUTO_MERGE, llmlint_runs),
            (TEST_RELEASE_PR, test_runs),
            (TEST_AUTO_MERGE, test_runs),
        ] {
            assert_eq!(
                step_runs_on(&plz_step(step), message),
                runs,
                "{step} on {message:?}"
            );
        }
    }
    let pr_name = toml_doc("llmlint-test/release-plz.toml")["workspace"]["pr_name"]
        .as_str()
        .unwrap()
        .replace("{{ version }}", "0.1.1");
    assert!(test_release.starts_with(&pr_name), "{pr_name}");
    // llmlint's title is release-plz's default (`chore: release v…`).
    assert!(toml_doc("release-plz.toml")["workspace"]
        .get("pr_name")
        .is_none());

    let run = |name: &str| plz_step(name)["run"].as_str().unwrap().to_string();
    let test_config =
        "--manifest-path llmlint-test/Cargo.toml --config llmlint-test/release-plz.toml";
    for step in [
        "Tag and publish a merged llmlint-test version bump",
        TEST_RELEASE_PR,
    ] {
        assert!(run(step).contains(test_config), "{step}: {}", run(step));
    }
    assert!(run(TEST_RELEASE_PR).contains("steps.test-baseline.outputs.arg"));
    for step in ["Tag and publish a merged version bump", RELEASE_PR] {
        assert!(!run(step).contains("llmlint-test"), "{step}: {}", run(step));
    }
    assert!(run(RELEASE_PR).contains("steps.baseline.outputs.arg"));
}

/// llmlint-test's release PR branches never read as llmlint's: the prefix
/// ci-gate.sh (the full sweep), macos-policy.mjs (the Mac omission) and the
/// auto-merge step key on is `release-plz-`, which llmlint-test's does not
/// start with.
#[test]
fn llmlint_test_release_branches_never_carry_llmlints_prefix() {
    let prefix = toml_doc("llmlint-test/release-plz.toml")["workspace"]["pr_branch_prefix"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(prefix, "llmlint-test-release-");
    assert!(!prefix.starts_with("release-plz-"));
    assert!(toml_doc("release-plz.toml")["workspace"]
        .get("pr_branch_prefix")
        .is_none());
    assert!(
        read(".github/scripts/ci-gate.sh").contains("readonly RELEASE_PR_PREFIX=\"release-plz-\"")
    );
}

#[cfg(unix)]
fn git(dir: &Path, args: &[&str]) -> String {
    let out = clean(Command::new("git"))
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// No inherited git repository selection or Actions variable leaks into a
/// scratch run.
fn clean(mut cmd: Command) -> Command {
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy();
        if key.starts_with("GIT_") || key.starts_with("GITHUB_") || key == "RUNNER_TEMP" {
            cmd.env_remove(&name);
        }
    }
    cmd
}

/// The bash a GitHub `run:` step runs under. On Windows that is Git's own
/// (`<git>/bin/bash.exe`, found from `git --exec-path`, which is
/// `<git>/mingw64/libexec/git-core`), never the WSL launcher in System32 that
/// a bare `bash` resolves to first.
fn bash() -> Command {
    if cfg!(windows) {
        let out = clean(Command::new("git"))
            .arg("--exec-path")
            .output()
            .unwrap();
        assert!(out.status.success(), "git --exec-path: {out:?}");
        let exec_path = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
        let bash = exec_path
            .ancestors()
            .nth(3)
            .map(|git| git.join("bin").join("bash.exe"))
            .filter(|bash| bash.is_file())
            .unwrap_or_else(|| panic!("no Git Bash three levels above {exec_path:?}"));
        clean(Command::new(bash))
    } else {
        clean(Command::new("bash"))
    }
}

#[cfg(unix)]
fn bash_step(step: &Value, dir: &Path, env: &[(&str, &Path)]) -> Output {
    let mut cmd = bash();
    cmd.args(["-eo", "pipefail", "-c", step["run"].as_str().unwrap()])
        .current_dir(dir);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// With both packages tagged, each version-baseline step checks out its own
/// package's newest tag by version (not by date), and hands release-plz that
/// package's manifest in it.
#[cfg(unix)]
#[test]
fn the_version_baseline_steps_pick_each_packages_own_newest_tag() {
    let scratch = tempfile::tempdir().unwrap();
    let repo = scratch.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "t@t.t"]);
    git(&repo, &["config", "user.name", "t"]);
    let mut tagged = BTreeMap::new();
    for tag in [
        "v0.4.14",
        "llmlint-test-v0.1.10",
        "v0.4.15",
        "llmlint-test-v0.1.9",
        "v0.4.9",
    ] {
        fs::write(repo.join("marker"), tag).unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", tag]);
        git(&repo, &["tag", tag]);
        tagged.insert(tag, git(&repo, &["rev-parse", "HEAD"]));
    }
    let runner_temp = scratch.path().join("runner");
    fs::create_dir(&runner_temp).unwrap();
    for (step, dir, tag, manifest) in [
        (
            "Use the latest release tag as the version baseline",
            "release-baseline",
            "v0.4.15",
            "Cargo.toml",
        ),
        (
            "Use the latest llmlint-test release tag as its version baseline",
            "llmlint-test-release-baseline",
            "llmlint-test-v0.1.10",
            "llmlint-test/Cargo.toml",
        ),
    ] {
        let output = scratch.path().join(format!("{dir}.out"));
        let out = bash_step(
            &plz_step(step),
            &repo,
            &[("RUNNER_TEMP", &runner_temp), ("GITHUB_OUTPUT", &output)],
        );
        assert!(out.status.success(), "{step}: {out:?}");
        let checkout = runner_temp.join(dir);
        assert_eq!(
            git(&checkout, &["rev-parse", "HEAD"]),
            tagged[tag],
            "{step}"
        );
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            format!(
                "arg=--registry-manifest-path {}\n",
                checkout.join(manifest).display()
            ),
            "{step}"
        );
    }
}

/// Before a package's first release no tag of its own exists, though the
/// other package's do: its baseline step hands release-plz no baseline (an
/// empty `arg`, so the current version is released) and checks nothing out.
#[cfg(unix)]
#[test]
fn a_version_baseline_step_with_no_tag_of_its_own_releases_the_current_version() {
    let scratch = tempfile::tempdir().unwrap();
    let repo = scratch.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "t@t.t"]);
    git(&repo, &["config", "user.name", "t"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
    for (step, dir, tags) in [
        (
            "Use the latest llmlint-test release tag as its version baseline",
            "llmlint-test-release-baseline",
            "v0.4.15",
        ),
        (
            "Use the latest release tag as the version baseline",
            "release-baseline",
            "llmlint-test-v0.1.0",
        ),
    ] {
        for old in git(&repo, &["tag", "--list"]).lines() {
            git(&repo, &["tag", "-d", old]);
        }
        git(&repo, &["tag", tags]);
        let runner_temp = scratch.path().join(format!("{dir}-runner"));
        fs::create_dir(&runner_temp).unwrap();
        let output = scratch.path().join(format!("{dir}.out"));
        let out = bash_step(
            &plz_step(step),
            &repo,
            &[("RUNNER_TEMP", &runner_temp), ("GITHUB_OUTPUT", &output)],
        );
        assert!(out.status.success(), "{step}: {out:?}");
        assert_eq!(fs::read_to_string(&output).unwrap(), "arg=\n", "{step}");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("first release uses the current version"),
            "{step}: {out:?}"
        );
        assert_eq!(fs::read_dir(&runner_temp).unwrap().count(), 0, "{step}");
    }
}

/// With both packages' release PRs open, each auto-merge step enables
/// auto-merge on its own package's PR and never the other's; with only the
/// other's open, it merges nothing. When GitHub refuses the merge (auto-merge
/// already on, or the PR already merging) the step warns and still succeeds.
/// GitHub's API is a stand-in `gh` answering `pr list` through the step's own
/// `--jq` and recording `pr merge`, or refusing it under `MERGE_FAILS`.
#[cfg(unix)]
#[test]
fn each_auto_merge_step_merges_only_its_own_packages_release_pr() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = tempfile::tempdir().unwrap();
    let bin = scratch.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(
        &gh,
        "#!/usr/bin/env bash\nset -euo pipefail\ncase \"$1 $2\" in\n  'pr list')\n    while [ \"$1\" != --jq ]; do shift; done\n    jq -r \"$2\" \"$OPEN_PRS\" ;;\n  'pr merge')\n    if [ -n \"${MERGE_FAILS:-}\" ]; then echo 'auto-merge is already enabled' >&2; exit 1; fi\n    echo \"$3\" >>\"$MERGED\" ;;\n  *) echo \"gh stand-in: $*\" >&2; exit 1 ;;\nesac\n",
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let merged = scratch.path().join("merged");
    let open_prs = scratch.path().join("open.json");
    let run_with = |step: &str, open: &str, merge_fails: &str| -> (Vec<String>, String) {
        fs::write(&open_prs, open).unwrap();
        let _ = fs::remove_file(&merged);
        let out = bash()
            .args([
                "-eo",
                "pipefail",
                "-c",
                plz_step(step)["run"].as_str().unwrap(),
            ])
            .env("PATH", &path)
            .env("OPEN_PRS", &open_prs)
            .env("MERGED", &merged)
            .env("GITHUB_REPOSITORY", "owner/llmlint")
            .env("MERGE_FAILS", merge_fails)
            .output()
            .unwrap();
        assert!(out.status.success(), "{step}: {out:?}");
        let merged = fs::read_to_string(&merged)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        (merged, String::from_utf8(out.stdout).unwrap())
    };
    let run = |step: &str, open: &str| run_with(step, open, "").0;
    let both = r#"[{"number": 7, "headRefName": "feature/x"},
                   {"number": 8, "headRefName": "llmlint-test-release-2026-12-11T00-00-00Z"},
                   {"number": 9, "headRefName": "release-plz-2026-12-11T00-00-00Z"}]"#;
    assert_eq!(run(AUTO_MERGE, both), ["9"]);
    assert_eq!(run(TEST_AUTO_MERGE, both), ["8"]);
    let only_test =
        r#"[{"number": 8, "headRefName": "llmlint-test-release-2026-12-11T00-00-00Z"}]"#;
    assert!(run(AUTO_MERGE, only_test).is_empty());
    let only_llmlint = r#"[{"number": 9, "headRefName": "release-plz-2026-12-11T00-00-00Z"}]"#;
    assert!(run(TEST_AUTO_MERGE, only_llmlint).is_empty());

    for (step, pr) in [(AUTO_MERGE, "9"), (TEST_AUTO_MERGE, "8")] {
        let (merged, stdout) = run_with(step, both, "1");
        assert!(merged.is_empty(), "{step}: {merged:?}");
        assert!(
            stdout.contains(&format!("::warning::could not enable auto-merge on #{pr}")),
            "{step}: {stdout}"
        );
    }
}

/// release-llmlint-test.yml's archive targets, each with its `.sha256` and
/// `.sigstore.json`, are exactly release.yml's.
#[test]
fn llmlint_test_archives_ship_for_exactly_llmlints_targets_with_their_companions() {
    let matrix_targets = |doc: &Value, job: &str| -> BTreeSet<String> {
        doc["jobs"][job]["strategy"]["matrix"]["include"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["target"].as_str().unwrap().to_string())
            .collect()
    };
    let release = workflow("release.yml");
    let mut llmlint: BTreeSet<String> = matrix_targets(&release, "upload");
    // release.yml's darwin job runs scripts/release-darwin.sh, which names its targets.
    let darwin = read("scripts/release-darwin.sh");
    let line = darwin
        .lines()
        .find(|l| l.contains("scripts/release-packages.sh \"$out\""))
        .expect("release-darwin.sh runs release-packages.sh");
    llmlint.extend(
        line.split("\"$out\"")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .take_while(|w| *w != "||")
            .map(str::to_string),
    );

    let test = workflow("release-llmlint-test.yml");
    let mut shipped: BTreeSet<String> = matrix_targets(&test, "upload");
    let steps = |job: &str| test["jobs"][job]["steps"].as_array().unwrap().clone();
    let darwin_build = steps("darwin")
        .into_iter()
        .filter_map(|s| s["run"].as_str().map(str::to_string))
        .find(|r| r.contains("llmlint-test/release/package.sh"))
        .expect("the darwin job runs llmlint-test/release/package.sh");
    shipped.extend(
        darwin_build
            .split_whitespace()
            .skip_while(|w| *w != "dist")
            .skip(1)
            .map(str::to_string),
    );
    assert_eq!(shipped, llmlint);
    assert!(
        shipped.contains("aarch64-apple-darwin") && shipped.len() >= 4,
        "{shipped:?}"
    );

    // The matrix archives: taiki-e's action names them `$tag-$target`
    // (llmlint-test-v<version>-<target>) and writes their .sha256; the
    // attestation names the same file, and its bundle is uploaded beside it.
    let upload = steps("upload");
    let action = upload
        .iter()
        .find(|s| {
            s["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("taiki-e/upload-rust-binary-action@"))
        })
        .unwrap();
    assert_eq!(action["with"]["archive"].as_str(), Some("$tag-$target"));
    assert_eq!(action["with"]["checksum"].as_str(), Some("sha256"));
    assert_eq!(action["with"]["bin"].as_str(), Some("llmlint-test"));
    assert_eq!(
        action["with"]["manifest-path"].as_str(),
        Some("llmlint-test/Cargo.toml")
    );
    let attest = upload
        .iter()
        .find(|s| s["id"].as_str() == Some("attest"))
        .unwrap();
    assert_eq!(
        attest["with"]["subject-path"].as_str(),
        Some("${{ github.ref_name }}-${{ matrix.target }}.${{ matrix.ext }}")
    );
    assert!(upload.iter().any(|s| s["run"].as_str().is_some_and(|r| r
        .contains("bundle=\"${GITHUB_REF_NAME}-${{ matrix.target }}.sigstore.json\"")
        && r.contains("gh release upload"))));
    // Darwin: package.sh writes the archive and its .sha256 (the
    // llmlint-test-packaging journey checks both), the job stages the bundle
    // beside them, and upload-darwin uploads all three.
    let darwin = steps("darwin");
    assert!(darwin.iter().any(|s| {
        s["run"].as_str().is_some_and(|r| {
            r.contains("dist/${GITHUB_REF_NAME}-aarch64-apple-darwin.sigstore.json")
        })
    }));
    let staged = darwin
        .iter()
        .find(|s| s["with"]["name"].as_str() == Some("darwin-archives"))
        .unwrap()["with"]["path"]
        .as_str()
        .unwrap()
        .to_string();
    for pattern in ["dist/*.tar.gz", "dist/*.sha256", "dist/*.sigstore.json"] {
        assert!(staged.contains(pattern), "{staged}");
    }
    assert!(steps("upload-darwin").iter().any(|s| s["run"]
        .as_str()
        .is_some_and(|r| r.contains("gh release upload") && r.contains("dist/*"))));
}

/// The one job that runs a step matching `matches`.
fn publishing_job(doc: &Value, matches: impl Fn(&Value) -> bool) -> String {
    let found: Vec<&String> = jobs(doc)
        .iter()
        .filter(|(_, job)| job["steps"].as_array().into_iter().flatten().any(&matches))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].clone()
}

/// The crate publishes only with CARGO_REGISTRY_TOKEN present (the guard's
/// own step run with and without it), the wheels only with
/// LLMLINT_TEST_PYPI_PUBLISH set to `true`, and each publish has a
/// verification job after it that installs the published version.
#[test]
fn llmlint_test_publishes_self_activate_and_are_each_verified() {
    let doc = workflow("release-llmlint-test.yml");
    let crate_job = publishing_job(&doc, |s| {
        s["run"]
            .as_str()
            .is_some_and(|r| r.contains("publish-crate.sh") || r.contains("cargo publish"))
    });
    assert_eq!(crate_job, "publish-crate");
    let job = &doc["jobs"]["publish-crate"];
    assert_eq!(
        job["if"].as_str().map(bare),
        Some("needs.guard.outputs.publish == 'true'")
    );
    assert!(needs(job).contains(&"guard".to_string()));
    let step = job["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains("publish-crate.sh"))
        })
        .unwrap();
    assert_eq!(step["working-directory"].as_str(), Some("llmlint-test"));
    assert_eq!(
        step["env"]["CARGO_REGISTRY_TOKEN"].as_str(),
        Some("${{ secrets.CARGO_REGISTRY_TOKEN }}")
    );

    // The guard decides `publish` from the token alone.
    let guard = &doc["jobs"]["guard"];
    assert_eq!(
        guard["outputs"]["publish"].as_str(),
        Some("${{ steps.check.outputs.publish }}")
    );
    let check = &guard["steps"][0];
    assert_eq!(check["id"].as_str(), Some("check"));
    assert_eq!(
        check["env"]["TOKEN"].as_str(),
        Some("${{ secrets.CARGO_REGISTRY_TOKEN }}")
    );
    let scratch = tempfile::tempdir().unwrap();
    for (token, publish) in [("", "false"), ("cio_token", "true")] {
        let output = scratch.path().join(format!("out-{publish}"));
        let out = bash()
            .args(["-eo", "pipefail", "-c", check["run"].as_str().unwrap()])
            .env("TOKEN", token)
            .env("GITHUB_OUTPUT", &output)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            format!("publish={publish}\n")
        );
    }

    let pypi_job = publishing_job(&doc, |s| {
        s["uses"]
            .as_str()
            .is_some_and(|u| u.starts_with("pypa/gh-action-pypi-publish"))
    });
    assert_eq!(pypi_job, "publish-pypi");
    assert_eq!(
        doc["jobs"]["publish-pypi"]["if"].as_str().map(bare),
        Some("vars.LLMLINT_TEST_PYPI_PUBLISH == 'true'")
    );
    assert_eq!(
        doc["jobs"]["publish-pypi"]["permissions"]["id-token"].as_str(),
        Some("write")
    );
    assert!(
        doc["jobs"]["publish-pypi"].get("environment").is_none(),
        "Trusted Publishing names no environment"
    );

    for (verify, publish, installs) in [
        (
            "verify-crate",
            "publish-crate",
            "cargo install llmlint-test --version \"$ver\"",
        ),
        (
            "verify-pypi",
            "publish-pypi",
            "pip install \"llmlint-test-cli==${ver}\"",
        ),
    ] {
        let job = &doc["jobs"][verify];
        assert!(
            needs(job).contains(&publish.to_string()),
            "{verify} needs {publish}"
        );
        assert_eq!(
            job["if"], doc["jobs"][publish]["if"],
            "{verify} runs whenever {publish} does"
        );
        assert!(
            job["steps"].as_array().unwrap().iter().any(|s| s["run"]
                .as_str()
                .is_some_and(|r| r.contains(installs) && r.contains("--version"))),
            "{verify} installs the published version and runs it"
        );
    }
}
