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

// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] GitHub's evaluator (@actions/expressions) is a JavaScript library this Rust suite cannot call; this three-valued model answers only "may this job run for this event", and github-workflows' graph proof (.github/tests/graph.test.mjs, "npm publishing self-activates on NPM_TOKEN…" among them) evaluates the same workflows' conditions with that real evaluator for release events, so the two are reconciled there
/// What starts a run: a published GitHub Release of a tag, or a manual
/// `workflow_dispatch` naming a tag as its `tag` input.
#[derive(Debug, Clone, Copy)]
enum Event<'a> {
    Release(&'a str),
    Dispatch(&'a str),
}

/// A value of GitHub's expression language, or one this model cannot know
/// (a secret's presence, a repository variable, a job's output).
#[derive(Debug, Clone, PartialEq)]
enum V {
    Str(String),
    Bool(bool),
    Null,
    Unknown,
}

impl V {
    /// GitHub's truthiness, in three values: `None` is "may be either".
    fn truth(&self) -> Option<bool> {
        match self {
            V::Bool(b) => Some(*b),
            V::Str(s) => Some(!s.is_empty()),
            V::Null => Some(false),
            V::Unknown => None,
        }
    }

    fn text(&self) -> Option<String> {
        match self {
            V::Str(s) => Some(s.to_lowercase()),
            V::Null => Some(String::new()),
            V::Bool(b) => Some(b.to_string()),
            V::Unknown => None,
        }
    }
}

fn three(value: Option<bool>) -> V {
    value.map_or(V::Unknown, V::Bool)
}

/// One job's `if:`, evaluated as GitHub evaluates it for `event`, over the
/// jobs of its workflow.
struct Condition<'a> {
    tokens: Vec<String>,
    at: usize,
    job: &'a str,
    jobs: &'a serde_json::Map<String, Value>,
    event: Event<'a>,
}

fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '\'' {
            let mut literal = String::from("'");
            i += 1;
            loop {
                assert!(i < chars.len(), "an unterminated string in `{text}`");
                if chars[i] == '\'' && chars.get(i + 1) == Some(&'\'') {
                    literal.push('\'');
                    i += 2;
                } else if chars[i] == '\'' {
                    i += 1;
                    break;
                } else {
                    literal.push(chars[i]);
                    i += 1;
                }
            }
            tokens.push(literal);
        } else if ["&&", "||", "==", "!="].contains(
            &chars[i..(i + 2).min(chars.len())]
                .iter()
                .collect::<String>()
                .as_str(),
        ) {
            tokens.push(chars[i..i + 2].iter().collect());
            i += 2;
        } else if "!(),".contains(c) {
            tokens.push(c.to_string());
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || "_.-".contains(chars[i]))
            {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else {
            panic!("`{text}` uses `{c}`, which this model does not read; model it here first");
        }
    }
    tokens
}

impl Condition<'_> {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn next(&mut self) -> String {
        let token = self
            .tokens
            .get(self.at)
            .cloned()
            .expect("a complete expression");
        self.at += 1;
        token
    }

    fn expect(&mut self, token: &str) {
        let found = self.next();
        assert_eq!(found, token, "a malformed `if:` on job `{}`", self.job);
    }

    fn or(&mut self) -> V {
        let mut value = self.and();
        while self.peek() == Some("||") {
            self.next();
            let right = self.and();
            value = match (value.truth(), right.truth()) {
                (Some(true), _) | (_, Some(true)) => V::Bool(true),
                (Some(false), Some(false)) => V::Bool(false),
                _ => V::Unknown,
            };
        }
        value
    }

    fn and(&mut self) -> V {
        let mut value = self.unary();
        while self.peek() == Some("&&") {
            self.next();
            let right = self.unary();
            value = match (value.truth(), right.truth()) {
                (Some(false), _) | (_, Some(false)) => V::Bool(false),
                (Some(true), Some(true)) => V::Bool(true),
                _ => V::Unknown,
            };
        }
        value
    }

    fn unary(&mut self) -> V {
        if self.peek() == Some("!") {
            self.next();
            return three(self.unary().truth().map(|b| !b));
        }
        let left = self.primary();
        match self.peek() {
            Some(op @ ("==" | "!=")) => {
                let negate = op == "!=";
                self.next();
                let right = self.primary();
                match (left.text(), right.text()) {
                    (Some(a), Some(b)) => V::Bool((a == b) != negate),
                    _ => V::Unknown,
                }
            }
            _ => left,
        }
    }

    fn primary(&mut self) -> V {
        let token = self.next();
        if token == "(" {
            let value = self.or();
            self.expect(")");
            return value;
        }
        if let Some(literal) = token.strip_prefix('\'') {
            return V::Str(literal.to_string());
        }
        if self.peek() == Some("(") {
            self.next();
            let mut args = Vec::new();
            while self.peek() != Some(")") {
                args.push(self.or());
                if self.peek() == Some(",") {
                    self.next();
                }
            }
            self.expect(")");
            return self.call(&token, &args);
        }
        self.context(&token)
    }

    fn call(&self, function: &str, args: &[V]) -> V {
        match (function, args) {
            ("startsWith", [haystack, needle]) => match (haystack.text(), needle.text()) {
                (Some(h), Some(n)) => V::Bool(h.starts_with(&n)),
                _ => V::Unknown,
            },
            // A run in which nothing is cancelled and nothing fails: what
            // `runnable` asks is which jobs that run reaches.
            ("cancelled" | "failure", []) => V::Bool(false),
            ("always", []) => V::Bool(true),
            ("success", []) => V::Bool(ancestors_run(self.jobs, self.job, self.event)),
            _ => panic!(
                "job `{}` calls {function}{args:?}, which this model does not read",
                self.job
            ),
        }
    }

    fn context(&self, path: &str) -> V {
        let need = |name: &str| {
            assert!(
                needs(&self.jobs[self.job]).iter().any(|n| n == name),
                "job `{}` reads needs.{name} without needing it",
                self.job
            );
        };
        match (path, self.event) {
            ("github.event_name", Event::Release(_)) => V::Str("release".into()),
            ("github.event_name", Event::Dispatch(_)) => V::Str("workflow_dispatch".into()),
            ("github.event.release.tag_name", Event::Release(tag)) => V::Str(tag.into()),
            ("inputs.tag", Event::Dispatch(tag)) => V::Str(tag.into()),
            ("github.event.release.tag_name", _) | ("inputs.tag", _) => V::Null,
            _ => {
                let parts: Vec<&str> = path.split('.').collect();
                match parts[..] {
                    ["needs", name, "result"] => {
                        need(name);
                        V::Str(if may_run(self.jobs, name, self.event) { "success" } else { "skipped" }.into())
                    }
                    // A job that never ran set no output: it reads empty.
                    ["needs", name, "outputs", _] => {
                        need(name);
                        if may_run(self.jobs, name, self.event) {
                            V::Unknown
                        } else {
                            V::Null
                        }
                    }
                    ["vars", _] => V::Unknown,
                    _ => panic!("job `{}` reads `{path}`, which this model does not read; model it here first", self.job),
                }
            }
        }
    }
}

/// Whether every job `job` needs, directly or through the jobs it needs, may
/// run: what a job's implicit `success()` asks (a skipped ancestor skips it).
fn ancestors_run(jobs: &serde_json::Map<String, Value>, job: &str, event: Event) -> bool {
    needs(&jobs[job])
        .iter()
        .all(|n| may_run(jobs, n, event) && ancestors_run(jobs, n, event))
}

/// Whether `job` may run for `event`, as GitHub decides it: its `if:` (with
/// the implicit `success()` unless the condition calls a status function)
/// must be able to hold.
fn may_run(jobs: &serde_json::Map<String, Value>, job: &str, event: Event) -> bool {
    let condition = jobs[job]["if"].as_str().map(bare).unwrap_or("");
    let status = ["success()", "failure()", "cancelled()", "always()"]
        .iter()
        .any(|f| condition.contains(f));
    if !status && !ancestors_run(jobs, job, event) {
        return false;
    }
    if condition.is_empty() {
        return true;
    }
    let mut parsed = Condition {
        tokens: tokenize(condition),
        at: 0,
        job,
        jobs,
        event,
    };
    let value = parsed.or();
    assert_eq!(
        parsed.at,
        parsed.tokens.len(),
        "job `{job}`: trailing tokens in `{condition}`"
    );
    value.truth() != Some(false)
}

/// The jobs of `doc` `event` may run.
fn runnable(doc: &Value, event: Event) -> BTreeSet<String> {
    let jobs = jobs(doc);
    jobs.keys()
        .filter(|id| may_run(jobs, id, event))
        .cloned()
        .collect()
}

// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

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
/// other workflow runs on a release. A dispatch of release-llmlint-test.yml
/// for an `llmlint-test-v*` tag (release.yml's npm recovery) runs only its tag
/// guard, its npm build, publish and verify jobs, and what builds the SDKs and puts
/// the npm one there; release.yml takes no dispatch.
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
            runnable(&workflows["release.yml"], Event::Release(tag)),
            all("release.yml"),
            "{tag}"
        );
        assert!(
            runnable(&workflows["release-llmlint-test.yml"], Event::Release(tag)).is_empty(),
            "{tag}"
        );
    }
    for tag in ["llmlint-test-v0.1.0", "llmlint-test-v0.2.0"] {
        assert!(
            runnable(&workflows["release.yml"], Event::Release(tag)).is_empty(),
            "{tag}"
        );
        assert_eq!(
            runnable(&workflows["release-llmlint-test.yml"], Event::Release(tag)),
            all("release-llmlint-test.yml"),
            "{tag}"
        );
        assert_eq!(
            runnable(&workflows["release-llmlint-test.yml"], Event::Dispatch(tag)),
            BTreeSet::from(
                [
                    "guard",
                    "build-npm",
                    "publish-npm",
                    "verify-npm",
                    "build-sdks",
                    "publish-sdk-npm",
                    "verify-sdk-npm"
                ]
                .map(String::from)
            ),
            "a dispatch for {tag}"
        );
    }
    // A dispatch naming another package's tag runs nothing.
    assert!(runnable(
        &workflows["release-llmlint-test.yml"],
        Event::Dispatch("v0.4.16")
    )
    .is_empty());
    assert!(workflows["release.yml"]["on"]
        .get("workflow_dispatch")
        .is_none());
    assert_eq!(
        workflows["release-llmlint-test.yml"]["on"]["workflow_dispatch"]["inputs"]["tag"],
        serde_json::json!({
            "description": "The llmlint-test-v<version> release whose npm packages to build, publish and verify",
            "required": true,
            "type": "string"
        })
    );
}

/// release.yml's jobs, their `needs` and their conditions as llmlint's
/// release ran them before llmlint-test was released beside it, the tag
/// guard on its two root jobs aside: a `v*` release still runs every build,
/// publish and verification job, under the same conditions, beside the npm
/// and SDK jobs added since.
#[test]
fn a_v_release_still_runs_every_job_llmlints_release_ran_under_the_same_conditions() {
    const TAG_GUARD: &str = "startsWith(github.event.release.tag_name, 'v')";
    // The UI's jobs are its own, which no job here may need.
    let of_the_ui = |id: &str| id == "llmlint-published" || id.split('-').any(|word| word == "ui");
    let before: [(&str, &[&str], Option<&str>); 20] = [
        ("build-sdks", &["verdict"], None),
        (
            "publish-sdk-npm",
            &["build-sdks", "publish-npm", "verify-npm"],
            Some("needs.publish-npm.outputs.published == 'true'"),
        ),
        (
            "publish-sdk-pypi",
            &["build-sdks", "guard", "publish-pypi", "verify-pypi"],
            Some("needs.guard.outputs.sdk-pypi == 'true'"),
        ),
        ("verify-sdk-npm", &["publish-sdk-npm"], None),
        ("verify-sdk-pypi", &["publish-sdk-pypi"], None),
        ("build-npm", &["upload", "upload-darwin"], None),
        (
            "dispatch-test-npm",
            &["publish-npm", "verify-npm"],
            Some("needs.publish-npm.outputs.published == 'true'"),
        ),
        (
            "publish-npm",
            &["build-npm", "darwin", "guard", "verdict"],
            Some("needs.guard.outputs.npm == 'true'"),
        ),
        (
            "verify-npm",
            &["publish-npm"],
            Some("needs.publish-npm.outputs.published == 'true'"),
        ),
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
        .filter(|(id, _)| !of_the_ui(id))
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
    let mut expected: Vec<(String, Vec<String>, Option<String>)> = before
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
    expected.sort();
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

    // The SDK's wheel goes by token (`each_sdk_is_published_after_the_program_it_runs…`).
    let pypi_job = publishing_job(&doc, |s| {
        s["with"].get("password").is_none()
            && s["uses"]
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
            "bash .github/scripts/pypi-install.sh llmlint-test-cli \"${GITHUB_REF_NAME#llmlint-test-v}\"",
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
        // The install and the run may be one step or consecutive ones.
        let runs: Vec<&str> = job["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["run"].as_str())
            .collect();
        let installed = runs.iter().position(|r| r.contains(installs));
        assert!(
            installed.is_some_and(|i| runs[i..].iter().any(|r| r.contains("--version"))),
            "{verify} installs the published version and runs it"
        );
    }
}

/// Each workflow, the key of the npm package it builds, publishes and
/// verifies, and the key of the other package, whose npm names it must never touch.
const NPM: [(&str, &str, &str); 2] = [
    ("release.yml", "cli", "test"),
    ("release-llmlint-test.yml", "test", "cli"),
];

fn steps_of<'a>(doc: &'a Value, job: &str) -> &'a [Value] {
    doc["jobs"][job]["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("job `{job}` has no steps"))
}

/// The one step of `job` whose `run` contains `needle`, or whose `uses` starts with it.
fn step<'a>(doc: &'a Value, job: &str, needle: &str) -> &'a Value {
    let found: Vec<&Value> = steps_of(doc, job)
        .iter()
        .filter(|s| {
            s["run"].as_str().is_some_and(|r| r.contains(needle))
                || s["uses"].as_str().is_some_and(|u| u.starts_with(needle))
        })
        .collect();
    assert_eq!(found.len(), 1, "job `{job}`: steps matching {needle:?}");
    found[0]
}

/// Every job `job` needs, directly or through the jobs it needs.
fn closure(doc: &Value, job: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = needs(&doc["jobs"][job]);
    while let Some(next) = todo.pop() {
        if seen.insert(next.clone()) {
            todo.extend(needs(&doc["jobs"][&next]));
        }
    }
    seen
}

/// The release targets npm/packages.mjs maps to npm platforms (`TARGETS`).
fn npm_targets() -> BTreeSet<String> {
    let source = read("npm/packages.mjs");
    let table = source
        .split_once("export const TARGETS = {")
        .and_then(|(_, rest)| rest.split_once("};"))
        .expect("npm/packages.mjs declares TARGETS")
        .0;
    table
        .lines()
        .filter_map(|l| l.trim().strip_prefix('\''))
        .map(|l| l.split('\'').next().unwrap().to_string())
        .collect()
}

/// Each workflow builds its own package's npm packages from the archives of
/// the release it runs for — every one of the four targets', attached by the
/// jobs build-npm needs — and publishes exactly what that build produced;
/// neither workflow builds, publishes or verifies the other package's.
#[test]
fn each_workflow_builds_and_publishes_only_its_own_npm_packages_from_its_releases_archives() {
    let targets = npm_targets();
    assert_eq!(targets.len(), 4, "{targets:?}");
    for (name, key, other) in NPM {
        let doc = workflow(name);
        let build = publishing_job(&doc, |s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains(&format!("npm/build.mjs {key} ")))
        });
        assert_eq!(build, "build-npm", "{name}");
        // The four archives: the upload matrix's targets and the Mac job's.
        let deps = needs(&doc["jobs"]["build-npm"]);
        for job in ["upload", "upload-darwin"] {
            assert!(
                deps.contains(&job.to_string()),
                "{name}: build-npm needs {job}"
            );
        }
        let mut attached: BTreeSet<String> = doc["jobs"]["upload"]["strategy"]["matrix"]["include"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["target"].as_str().unwrap().to_string())
            .collect();
        attached.insert("aarch64-apple-darwin".into());
        assert_eq!(attached, targets, "{name}");
        assert_eq!(needs(&doc["jobs"]["upload-darwin"]), ["darwin"], "{name}");

        // The release the run is for: its ref, or for a dispatch the guard's tag.
        let tag = if key == "cli" {
            "\"$GITHUB_REF_NAME\""
        } else {
            "\"$TAG\""
        };
        let download = step(&doc, "build-npm", "gh release download");
        assert_eq!(
            download["run"].as_str().unwrap(),
            format!("gh release download {tag} --repo \"$GITHUB_REPOSITORY\" --dir archives"),
            "{name}"
        );
        if key == "test" {
            assert_eq!(
                download["env"]["TAG"].as_str(),
                Some("${{ needs.guard.outputs.tag }}")
            );
            for job in ["build-npm", "publish-npm", "verify-npm"] {
                assert_eq!(
                    step(&doc, job, "actions/checkout@")["with"]["ref"].as_str(),
                    Some("${{ needs.guard.outputs.tag }}"),
                    "{name} {job} checks out the release's tag"
                );
            }
        }
        assert_eq!(
            step(&doc, "build-npm", "npm/build.mjs")["run"].as_str(),
            Some(format!("node npm/build.mjs {key} --archives archives --out npm-dist").as_str())
        );
        let artifact = format!("npm-{key}");
        let uploaded = step(&doc, "build-npm", "actions/upload-artifact@");
        assert_eq!(uploaded["with"]["name"].as_str(), Some(artifact.as_str()));
        assert_eq!(uploaded["with"]["path"].as_str(), Some("npm-dist/*.tgz"));

        let publish = publishing_job(&doc, |s| {
            s["run"]
                .as_str()
                .is_some_and(|r| r.contains(&format!("npm/publish.mjs {key} ")))
        });
        assert_eq!(publish, "publish-npm");
        assert!(needs(&doc["jobs"]["publish-npm"]).contains(&"build-npm".to_string()));
        let downloaded = step(&doc, "publish-npm", "actions/download-artifact@");
        assert_eq!(downloaded["with"]["name"].as_str(), Some(artifact.as_str()));
        assert_eq!(downloaded["with"]["path"].as_str(), Some("npm-dist"));
        assert_eq!(
            step(&doc, "publish-npm", "npm/publish.mjs")["run"].as_str(),
            Some(format!("node npm/publish.mjs {key} --dist npm-dist").as_str())
        );

        // Nothing of the other package's npm names.
        for (job, body) in jobs(&doc) {
            for s in body["steps"].as_array().into_iter().flatten() {
                let run = s["run"].as_str().unwrap_or_default();
                for script in ["build", "publish", "verify"] {
                    assert!(
                        !run.contains(&format!("npm/{script}.mjs {other}")),
                        "{name} job `{job}` runs npm/{script}.mjs for {other}"
                    );
                }
                assert!(
                    !run.contains(&format!("@llmlint/{other}")),
                    "{name} job `{job}`: {run}"
                );
            }
        }
    }
}

/// Each npm publish runs only when the guard reports NPM_TOKEN present (the
/// guard's own step run with and without it), authenticates with the token,
/// publishes with provenance under `id-token: write`, and waits for every job
/// its workflow's PyPI publish waits for but the wheel build it replaces.
#[test]
fn each_npm_publish_self_activates_on_npm_token_with_provenance_after_the_pypi_gates() {
    for (name, _, _) in NPM {
        let doc = workflow(name);
        let job = &doc["jobs"]["publish-npm"];
        let condition = bare(job["if"].as_str().unwrap()).to_string();
        let expected = if name == "release.yml" {
            "needs.guard.outputs.npm == 'true'"
        } else {
            "!cancelled() && !failure() && needs.guard.outputs.npm == 'true' && needs.build-npm.result == 'success'"
        };
        assert_eq!(condition, expected, "{name}");
        assert_eq!(
            job["permissions"]["id-token"].as_str(),
            Some("write"),
            "{name}"
        );
        let gates: BTreeSet<String> = closure(&doc, "publish-pypi")
            .into_iter()
            .filter(|j| j != "build-wheels")
            .collect();
        let waits = closure(&doc, "publish-npm");
        assert!(
            gates.is_subset(&waits),
            "{name}: publish-npm waits for {waits:?}, not all of {gates:?}"
        );
        assert!(
            waits.contains("darwin") && waits.contains("guard"),
            "{name}: {waits:?}"
        );
        if name == "release.yml" {
            assert!(waits.contains("verdict"));
        }

        let publish = step(&doc, "publish-npm", "npm/publish.mjs");
        assert_eq!(publish["id"].as_str(), Some("publish"));
        assert_eq!(
            publish["env"]["NODE_AUTH_TOKEN"].as_str(),
            Some("${{ secrets.NPM_TOKEN }}")
        );
        assert_eq!(
            publish["env"]["NPM_CONFIG_PROVENANCE"].as_str(),
            Some("true")
        );
        assert_eq!(
            step(&doc, "publish-npm", "actions/setup-node@")["with"]["registry-url"].as_str(),
            Some("https://registry.npmjs.org")
        );
        assert_eq!(
            job["outputs"]["published"].as_str(),
            Some("${{ steps.publish.outputs.published }}")
        );

        let guard = &doc["jobs"]["guard"];
        assert_eq!(
            guard["outputs"]["npm"].as_str(),
            Some("${{ steps.npm.outputs.publish }}")
        );
        let check = guard["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"].as_str() == Some("npm"))
            .expect("guard's npm step");
        assert_eq!(
            check["env"]["TOKEN"].as_str(),
            Some("${{ secrets.NPM_TOKEN }}")
        );
        let scratch = tempfile::tempdir().unwrap();
        for (token, publish) in [("", "false"), ("npm_token", "true")] {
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
                format!("publish={publish}\n"),
                "{name}"
            );
        }
    }
}

/// Each verify job needs its publish job, runs when that published, on both
/// ubuntu-latest and windows-latest, and runs the shared verifier for its own
/// package and version, which fails the job when it fails: the verifier's
/// dependency chain is `llmlint doctor` (llmlint running oneharness) for
/// @llmlint/cli and `llmlint-test check` (llmlint-test running llmlint, which
/// runs oneharness) for @llmlint/test.
#[test]
fn each_npm_verify_runs_the_shared_verifiers_dependency_chain_on_linux_and_windows() {
    for (name, key, _) in NPM {
        let doc = workflow(name);
        let job = &doc["jobs"]["verify-npm"];
        assert!(needs(job).contains(&"publish-npm".to_string()), "{name}");
        assert!(
            bare(job["if"].as_str().unwrap())
                .ends_with("needs.publish-npm.outputs.published == 'true'"),
            "{name}"
        );
        assert_eq!(
            job["strategy"]["matrix"]["os"],
            serde_json::json!(["ubuntu-latest", "windows-latest"]),
            "{name}"
        );
        assert_eq!(job["runs-on"].as_str(), Some("${{ matrix.os }}"));
        assert!(job.get("continue-on-error").is_none(), "{name}");
        let verify = step(&doc, "verify-npm", "npm/verify.mjs");
        assert!(verify.get("continue-on-error").is_none(), "{name}");
        assert_eq!(verify["shell"].as_str(), Some("bash"));
        let expected = if key == "cli" {
            "node npm/verify.mjs cli \"${GITHUB_REF_NAME#v}\"".to_string()
        } else {
            assert_eq!(
                verify["env"]["VERSION"].as_str(),
                Some("${{ needs.guard.outputs.version }}")
            );
            "node npm/verify.mjs test \"$VERSION\"".to_string()
        };
        assert_eq!(verify["run"].as_str(), Some(expected.as_str()), "{name}");
    }
    let verifier = read("npm/verify.mjs");
    let branch = verifier
        .split_once("if (pkg.key === 'cli') {")
        .and_then(|(_, rest)| rest.split_once("} else {"))
        .expect("npm/verify.mjs branches on the package");
    assert!(branch.0.contains("run(['doctor'], work);"), "{}", branch.0);
    assert!(branch.1.contains("run(['check'], work);"), "{}", branch.1);
}

/// What one release workflow publishes its tool's two SDKs from and as.
struct Sdks {
    workflow: &'static str,
    /// The job `build-sdks` waits for.
    after: &'static str,
    build: &'static str,
    /// The artifact and the npm/packages.mjs key of the npm one.
    npm: (&'static str, &'static str),
    /// The artifact and the distribution of the PyPI one.
    wheel: (&'static str, &'static str),
    /// When the npm one is published and verified: a release alone reaches llmlint's, a
    /// recovery dispatch, whose Mac and upload jobs are skipped, llmlint-test's too.
    published: &'static str,
    verified: Option<&'static str>,
    version: &'static str,
    prefix: &'static str,
    asks: &'static str,
}

const SDKS: [Sdks; 2] = [
    Sdks {
        workflow: "release.yml",
        after: "verdict",
        build: "just build-sdks",
        npm: ("npm-sdk", "sdk"),
        wheel: ("sdk-wheel", "llmlint-sdk"),
        published: "needs.publish-npm.outputs.published == 'true'",
        verified: None,
        version: "\"${GITHUB_REF_NAME#v}\"",
        prefix: "v",
        asks: "python .github/scripts/ask_sdk.py",
    },
    Sdks {
        workflow: "release-llmlint-test.yml",
        after: "guard",
        build: "just build-sdks llmlint-test-sdk-typescript,llmlint-test-sdk-python",
        npm: ("npm-test-sdk", "test-sdk"),
        wheel: ("test-sdk-wheel", "llmlint-test-sdk"),
        published: "!cancelled() && !failure() && needs.publish-npm.outputs.published == 'true' && needs.verify-npm.result == 'success' && needs.build-sdks.result == 'success'",
        verified: Some("!cancelled() && !failure() && needs.publish-sdk-npm.result == 'success'"),
        version: "\"$VERSION\"",
        prefix: "llmlint-test-v",
        asks: "python .github/scripts/ask_test_sdk.py",
    },
];

/// Both SDKs of each tool are built whatever is published, from what one job uploads and
/// the other downloads; each is published only once the program it runs is on the same
/// registry and verified, takes a registry that already has it for done, and is then
/// installed and asked. Without PYPI_TOKEN the wheel's publish is skipped with a
/// word, and the release goes on.
#[test]
fn each_sdk_is_published_after_the_program_it_runs_and_a_re_run_completes_it() {
    for sdks in &SDKS {
        let doc = workflow(sdks.workflow);
        let build = &doc["jobs"]["build-sdks"];
        assert!(build.get("if").is_none(), "{build:#}");
        assert_eq!(needs(build), [sdks.after]);
        let ran = step(&doc, "build-sdks", "just build-sdks");
        assert_eq!(ran["run"].as_str(), Some(sdks.build));
        let (npm_artifact, key) = sdks.npm;
        let (wheel_artifact, distribution) = sdks.wheel;
        let packed = step(&doc, "build-sdks", "npm/build.mjs");
        assert_eq!(
            packed["run"].as_str(),
            Some(format!("node npm/build.mjs {key} --out npm-sdk-dist").as_str())
        );
        let uploads: Vec<(&str, &str)> = steps_of(&doc, "build-sdks")
            .iter()
            .filter(|s| {
                s["uses"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("actions/upload-artifact@"))
            })
            .map(|s| {
                (
                    s["with"]["name"].as_str().unwrap(),
                    s["with"]["path"].as_str().unwrap(),
                )
            })
            .collect();
        let wheel_path = format!("dist/python/{distribution}/*.whl");
        assert_eq!(
            uploads,
            [
                (npm_artifact, "npm-sdk-dist/*.tgz"),
                (wheel_artifact, wheel_path.as_str())
            ]
        );
        // What publish-pypi and publish-npm download is never an SDK's.
        let wheels = step(&doc, "publish-pypi", "actions/download-artifact@");
        assert_eq!(wheels["with"]["pattern"].as_str(), Some("wheels-*"));

        for (publish, verify, after) in [
            (
                "publish-sdk-npm",
                "verify-sdk-npm",
                ["publish-npm", "verify-npm"],
            ),
            (
                "publish-sdk-pypi",
                "verify-sdk-pypi",
                ["publish-pypi", "verify-pypi"],
            ),
        ] {
            let waits = needs(&doc["jobs"][publish]);
            for job in ["build-sdks"].iter().chain(&after) {
                assert!(
                    waits.contains(&job.to_string()),
                    "{publish} needs {job}: {waits:?}"
                );
            }
            assert!(needs(&doc["jobs"][verify]).contains(&publish.to_string()));
            assert_eq!(
                doc["jobs"][verify]["strategy"]["matrix"]["os"],
                serde_json::json!(["ubuntu-latest", "windows-latest"])
            );
        }
        // Where no status function stands, a job that failed or was skipped before it
        // stops it; where one does, each it needs is asked for by name.
        let condition = |job: &str| doc["jobs"][job]["if"].as_str().map(bare);
        assert_eq!(condition("publish-sdk-npm"), Some(sdks.published));
        assert_eq!(condition("verify-sdk-npm"), sdks.verified);
        assert_eq!(
            condition("publish-sdk-pypi"),
            Some("needs.guard.outputs.sdk-pypi == 'true'")
        );
        assert_eq!(condition("verify-sdk-pypi"), None);

        let npm = step(&doc, "publish-sdk-npm", "npm/publish.mjs");
        assert_eq!(
            npm["run"].as_str(),
            Some(format!("node npm/publish.mjs {key} --dist npm-sdk-dist").as_str())
        );
        assert_eq!(
            npm["env"]["NODE_AUTH_TOKEN"].as_str(),
            Some("${{ secrets.NPM_TOKEN }}")
        );
        assert_eq!(npm["env"]["NPM_CONFIG_PROVENANCE"].as_str(), Some("true"));
        assert_eq!(
            doc["jobs"]["publish-sdk-npm"]["permissions"]["id-token"].as_str(),
            Some("write")
        );
        let given = |job| step(&doc, job, "actions/download-artifact@")["with"].clone();
        assert_eq!(
            given("publish-sdk-npm"),
            serde_json::json!({"name": npm_artifact, "path": "npm-sdk-dist"})
        );
        assert_eq!(
            given("publish-sdk-pypi"),
            serde_json::json!({"name": wheel_artifact, "path": "sdk-dist"})
        );
        let pypi = step(&doc, "publish-sdk-pypi", "pypa/gh-action-pypi-publish@");
        assert_eq!(
            pypi["with"],
            serde_json::json!({
                "packages-dir": "sdk-dist", "password": "${{ secrets.PYPI_TOKEN }}",
                "skip-existing": true, "attestations": false,
            })
        );
        assert_eq!(
            step(&doc, "verify-sdk-npm", "npm/verify.mjs")["run"].as_str(),
            Some(format!("node npm/verify.mjs {key} {}", sdks.version).as_str())
        );
        assert_eq!(
            step(&doc, "verify-sdk-pypi", "pypi-install.sh")["run"].as_str(),
            Some(
                format!(
                    "bash .github/scripts/pypi-install.sh {distribution} \"${{GITHUB_REF_NAME#{}}}\"",
                    sdks.prefix
                )
                .as_str()
            )
        );
        step(&doc, "verify-sdk-pypi", sdks.asks);

        let guard = &doc["jobs"]["guard"];
        assert_eq!(
            guard["outputs"]["sdk-pypi"].as_str(),
            Some("${{ steps.sdk-pypi.outputs.publish }}")
        );
        let skipped = format!("skipping the {distribution} publish");
        let check = step(&doc, "guard", &skipped);
        assert_eq!(check["id"].as_str(), Some("sdk-pypi"));
        assert_eq!(
            check["env"]["TOKEN"].as_str(),
            Some("${{ secrets.PYPI_TOKEN }}")
        );
        let scratch = tempfile::tempdir().unwrap();
        for (token, publish) in [("", "false"), ("pypi_token", "true")] {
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
            let said = String::from_utf8_lossy(&out.stdout);
            assert_eq!(said.contains(&skipped), token.is_empty(), "{said}");
        }
    }
    // The secret is declared, for whoever applies it to the repository.
    let secrets: Value = serde_json::from_str(&read("gh-secrets.json")).unwrap();
    let declared = secrets["secrets"].as_array().unwrap();
    assert!(declared.contains(&serde_json::json!({"name": "PYPI_TOKEN", "item": "PYPI_TOKEN"})));
}

/// After its npm verify job succeeds, release.yml dispatches
/// release-llmlint-test.yml for the newest llmlint-test release npm lacks
/// (npm/pending.mjs, under `actions: write`), and release-llmlint-test.yml
/// takes that dispatch's tag through its guard, which refuses anything but an
/// llmlint-test release tag before any job reads it.
#[cfg(unix)]
#[test]
fn release_yml_dispatches_the_npm_recovery_of_a_waiting_llmlint_test_release() {
    let release = workflow("release.yml");
    let job = &release["jobs"]["dispatch-test-npm"];
    assert!(needs(job).contains(&"verify-npm".to_string()));
    assert_eq!(job["permissions"]["actions"].as_str(), Some("write"));
    let dispatch = step(&release, "dispatch-test-npm", "npm/pending.mjs");
    assert_eq!(
        dispatch["run"].as_str(),
        Some("node npm/pending.mjs --repo \"$GITHUB_REPOSITORY\"")
    );
    assert_eq!(
        dispatch["env"]["GH_TOKEN"].as_str(),
        Some("${{ secrets.GITHUB_TOKEN }}")
    );
    let pending = read("npm/pending.mjs");
    assert!(pending.contains("const WORKFLOW = 'release-llmlint-test.yml';"));
    assert!(pending.contains("['workflow', 'run', WORKFLOW, '--repo', repo, '-f', `tag=${tag}`]"));

    let test = workflow("release-llmlint-test.yml");
    let guard = &test["jobs"]["guard"];
    for output in ["tag", "version"] {
        assert_eq!(
            guard["outputs"][output].as_str().map(str::to_string),
            Some(format!("${{{{ steps.tag.outputs.{output} }}}}"))
        );
    }
    let tag = guard["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"].as_str() == Some("tag"))
        .expect("guard's tag step");
    assert_eq!(
        tag["env"]["TAG"].as_str(),
        Some("${{ github.event.release.tag_name || inputs.tag }}")
    );
    let scratch = tempfile::tempdir().unwrap();
    for (input, accepted) in [
        ("llmlint-test-v0.1.2", Some("0.1.2")),
        ("llmlint-test-v10.0.0", Some("10.0.0")),
        ("v0.4.16", None),
        ("llmlint-test-v1.2", None),
        ("llmlint-test-v1.2.3-rc.1", None),
        ("llmlint-test-v1.2.3\"; echo pwned=1 #", None),
    ] {
        let output = scratch.path().join("out");
        let _ = fs::remove_file(&output);
        let out = bash()
            .args(["-eo", "pipefail", "-c", tag["run"].as_str().unwrap()])
            .env("TAG", input)
            .env("GITHUB_OUTPUT", &output)
            .output()
            .unwrap();
        match accepted {
            Some(version) => {
                assert!(out.status.success(), "{input}: {out:?}");
                assert_eq!(
                    fs::read_to_string(&output).unwrap(),
                    format!("tag={input}\nversion={version}\n")
                );
            }
            None => {
                assert!(!out.status.success(), "{input} was accepted");
                assert!(!output.exists(), "{input} set an output");
            }
        }
    }
}

/// llmlint's Mac job builds the UI's Mac wheel too, since a release takes one Mac job: only
/// after everything of llmlint's is uploaded, and with no step that can fail the job. The
/// job that publishes the wheels then refuses to with one missing.
#[test]
fn the_uis_mac_wheel_cannot_fail_llmlints_and_is_missed_where_it_is_published() {
    let doc = workflow("release.yml");
    let steps = steps_of(&doc, "darwin");
    let own = steps
        .iter()
        .rposition(|s| s["with"]["name"] == "wheels-darwin")
        .expect("llmlint's own Mac wheel is uploaded");
    assert!(!steps[..=own]
        .iter()
        .any(|s| s.to_string().contains("ui-") || s.get("continue-on-error").is_some()));
    let after = &steps[own + 1..];
    assert!(after
        .iter()
        .any(|s| s["run"]
            == "bash llmlint-ui/release/wheel.sh ui-dist --target aarch64-apple-darwin"));
    for step in after {
        assert_eq!(step["continue-on-error"], true, "{step:#}");
    }

    let count = step(&doc, "publish-ui-pypi", "of 4 llmlint-ui-cli wheels");
    let scratch = tempfile::tempdir().unwrap();
    let wheels = scratch.path().join("ui-dist");
    fs::create_dir(&wheels).unwrap();
    for built in 1..=4 {
        fs::write(wheels.join(format!("{built}.whl")), "").unwrap();
        let out = bash()
            .args(["-eo", "pipefail", "-c", count["run"].as_str().unwrap()])
            .current_dir(scratch.path())
            .output()
            .unwrap();
        assert_eq!(out.status.success(), built == 4, "{built}: {out:?}");
        if built < 4 {
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(said.contains(&format!("{built} of 4")), "{said}");
        }
    }
    let publish = step(&doc, "publish-ui-pypi", "pypa/gh-action-pypi-publish@");
    assert_eq!(
        publish["with"],
        serde_json::json!({
            "packages-dir": "ui-dist", "password": "${{ secrets.PYPI_TOKEN }}",
            "skip-existing": true, "attestations": false,
        })
    );
    // Without the secret it is skipped, with a word.
    let check = steps_of(&doc, "guard")
        .iter()
        .find(|s| s["id"] == "ui-pypi")
        .expect("the guard says whether llmlint-ui-cli can be published");
    for (token, publish) in [("", "false"), ("pypi_token", "true")] {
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
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(said.contains("skipping"), token.is_empty(), "{said}");
    }
}
