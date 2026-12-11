//! What every journey shares: a real git repository in a temporary directory
//! (built with the git CLI, as a user's history is), and the built
//! `llmlint-test` run in it against the built `llmlint` and the mock harness,
//! with nothing from the ambient environment steering either.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// The variable naming where the binaries llmlint-test drives (llmlint, the
/// mock harness) were built, when not beside this test: the coverage target
/// builds llmlint-test into a target directory of its own.
pub const DRIVEN_BIN_DIR: &str = "LLMLINT_TEST_E2E_BIN_DIR";

/// A binary in the target directory this test was built into
/// (`<target>/debug/deps/<test>` -> `<target>/debug/<name>`), or, for a binary
/// llmlint-test drives, in `LLMLINT_TEST_E2E_BIN_DIR` when that is set.
pub fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary knows its own path");
    let dir = match std::env::var_os(DRIVEN_BIN_DIR) {
        Some(dir) if name != "llmlint-test" => PathBuf::from(dir),
        _ => exe
            .parent()
            .and_then(|deps| deps.parent())
            .expect("a test binary sits in <target>/<profile>/deps")
            .to_path_buf(),
    };
    let bin = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        bin.is_file(),
        "{} is not built; run `bash scripts/nx run llmlint-test-e2e:test`, which builds it first",
        bin.display()
    );
    bin
}

/// Prefixes of variables that steer llmlint-test, llmlint, the mock or git.
const STEERING_PREFIXES: [&str; 4] = ["LLMLINT_", "ONEHARNESS_", "GIT_", "SKILLTEST_"];

/// A rule config at the root: `r` (judged, always relevant) and `scoped`
/// (relevant only when the judge says so), both with rationales on.
pub const ROOT_CONFIG: &str = "version: 1\nfiles:\n  include: [\"**\"]\nrules:\n  \
     - { name: r, description: \"Functions are small.\" }\n  \
     - { name: scoped, description: \"Docs are short.\", relevance: \"the change touches docs\" }\n";

/// A temporary home for one journey: the repository, a private `TMPDIR` and
/// `HOME`, and the mock harness's inputs and logs, all outside the repository
/// so none of them is carried or diffed.
pub struct Sandbox {
    dir: TempDir,
}

impl Default for Sandbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Sandbox {
    /// A sandbox holding an empty repository on branch `main`.
    pub fn new() -> Self {
        let sandbox = Sandbox {
            dir: TempDir::new().expect("a temp dir"),
        };
        for dir in ["repo", "tmp", "home", "trees", "prompts", "runs"] {
            fs::create_dir_all(sandbox.dir.path().join(dir)).expect("create");
        }
        sandbox.git(&["init", "-q", "-b", "main"]);
        sandbox.git(&["config", "user.email", "e2e@example.com"]);
        sandbox.git(&["config", "user.name", "e2e"]);
        sandbox.git(&["config", "commit.gpgsign", "false"]);
        sandbox
    }

    /// The sandbox's own directory.
    pub fn base(&self) -> &Path {
        self.dir.path()
    }

    /// The repository's root.
    pub fn root(&self) -> PathBuf {
        self.base().join("repo")
    }

    /// The private `TMPDIR` every command gets.
    pub fn tmp(&self) -> PathBuf {
        self.base().join("tmp")
    }

    /// Write `contents` to `rel` in the repository.
    pub fn write(&self, rel: &str, contents: &str) -> &Self {
        let path = self.root().join(rel);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, contents).expect("write");
        self
    }

    /// Remove `rel` from the working tree.
    pub fn remove(&self, rel: &str) -> &Self {
        fs::remove_file(self.root().join(rel)).expect("remove");
        self
    }

    /// A symlink at `rel` pointing at `target` (as written).
    #[cfg(unix)]
    pub fn symlink(&self, rel: &str, target: &str) -> &Self {
        let path = self.root().join(rel);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::os::unix::fs::symlink(target, path).expect("symlink");
        self
    }

    /// Run git in the repository, returning its trimmed stdout.
    pub fn git(&self, args: &[&str]) -> String {
        git_in(&self.root(), args)
    }

    /// Stage everything and commit with `message`, returning the commit id.
    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.sha("HEAD")
    }

    /// The full id `rev` names.
    pub fn sha(&self, rev: &str) -> String {
        self.git(&["rev-parse", rev])
    }

    /// Write the mock's verdicts (rule or expectation id -> spec).
    pub fn verdicts(&self, json: &str) -> &Self {
        fs::write(self.base().join("verdicts.json"), json).expect("write verdicts");
        self
    }

    /// `llmlint-test` with `args`, run in the repository, wired to the built
    /// llmlint and the mock harness.
    pub fn cmd(&self, args: &[&str]) -> Command {
        self.cmd_in(&self.root(), args)
    }

    /// `llmlint-test` with `args`, run in `dir`.
    pub fn cmd_in(&self, dir: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(built("llmlint-test"));
        cmd.args(args).current_dir(dir);
        self.wire(&mut cmd);
        cmd
    }

    /// The environment every command here runs with.
    pub fn wire(&self, cmd: &mut Command) {
        for (name, _) in std::env::vars_os() {
            let key = name.to_string_lossy();
            if STEERING_PREFIXES.iter().any(|p| key.starts_with(p)) {
                cmd.env_remove(&name);
            }
        }
        let mock = built("llmlint-mock-oneharness");
        let base = self.base();
        cmd.env("TMPDIR", self.tmp())
            .env("HOME", base.join("home"))
            .env("XDG_CONFIG_HOME", base.join("home/.config"))
            .env("XDG_DATA_HOME", base.join("home/.local/share"))
            .env("LLMLINT_TEST_LLMLINT__BIN", built("llmlint"))
            .env("LLMLINT_TEST_JUDGE__ONEHARNESS_BIN", &mock)
            .env("LLMLINT_ONEHARNESS_BIN", &mock)
            .env("LLMLINT_HISTORY_DIR", base.join("history"))
            .env("LLMLINT_MOCK_VERDICTS", base.join("verdicts.json"))
            .env("LLMLINT_MOCK_TREELOG", base.join("trees"))
            .env("LLMLINT_MOCK_PROMPTLOG", base.join("prompts"))
            .env("LLMLINT_MOCK_RUNLOG", base.join("runs"));
    }

    /// Run `llmlint-test` with `args` and `--format json`; its exit code and
    /// the JSON it printed.
    pub fn json(&self, args: &[&str]) -> (i32, Value) {
        let mut all = args.to_vec();
        all.extend(["--format", "json"]);
        let out = self.cmd(&all).output().expect("llmlint-test runs");
        (code(&out), parse(&out))
    }

    /// [`Sandbox::json`] with `env` set over the wiring.
    pub fn json_env(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, Value) {
        let mut all = args.to_vec();
        all.extend(["--format", "json"]);
        let mut cmd = self.cmd(&all);
        cmd.envs(env.iter().copied());
        let out = cmd.output().expect("llmlint-test runs");
        (code(&out), parse(&out))
    }

    /// Every tree the mock's `run` calls saw, in call order.
    pub fn trees(&self) -> Vec<Value> {
        logged(&self.base().join("trees"))
    }

    /// Every prompt the mock's `run` calls received, in call order.
    pub fn prompts(&self) -> Vec<Value> {
        logged(&self.base().join("prompts"))
    }

    /// Every judge (`run`) call the mock answered, in call order, as the
    /// names its schema asked about: llmlint's rule names, or llmlint-test's
    /// own rationale judge's expectation ids (`e1`, ...).
    pub fn judge_calls(&self) -> Vec<Vec<String>> {
        let dir = self.base().join("runs");
        let mut files: Vec<PathBuf> = fs::read_dir(&dir)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort_by_key(|p| ordinal(p));
        files
            .iter()
            .map(|p| {
                fs::read_to_string(p)
                    .expect("read run log")
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .collect()
    }

    /// How many calls llmlint-test's own rationale judge made.
    pub fn rationale_judge_calls(&self) -> usize {
        self.judge_calls()
            .iter()
            .filter(|names| names.first().is_some_and(|n| is_expectation_id(n)))
            .count()
    }

    /// Forget every logged call.
    pub fn clear_logs(&self) {
        for dir in ["trees", "prompts", "runs"] {
            let path = self.base().join(dir);
            fs::remove_dir_all(&path).expect("clear");
            fs::create_dir_all(&path).expect("create");
        }
    }

    /// Write `llmlint-test.yaml` and a case file at
    /// `llmlint-tests/cases.yaml` holding `cases` (YAML list items).
    pub fn cases(&self, cases: &str) -> &Self {
        self.write(
            "llmlint-tests/cases.yaml",
            &format!("schema_version: 1\ncases:\n{cases}"),
        )
    }
}

/// Run git in `dir`, returning its trimmed stdout; a failure panics with its
/// stderr.
pub fn git_in(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&name);
        }
    }
    let out = cmd.output().expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A process's exit code (-1 for a signal).
pub fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// A process's stdout as JSON, panicking with both streams when it is not.
pub fn parse(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "not JSON ({e}):\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// A process's stderr.
pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn is_expectation_id(name: &str) -> bool {
    name.strip_prefix('e')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The call ordinal a mock log file's name ends in (`tree-3` -> 3).
fn ordinal(path: &Path) -> u64 {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit('-').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn logged(dir: &Path) -> Vec<Value> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort_by_key(|p| ordinal(p));
    files
        .iter()
        .map(|p| serde_json::from_str(&fs::read_to_string(p).expect("read log")).expect("JSON"))
        .collect()
}

/// The one case in a report named `name`.
pub fn case<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no case {name:?} in {report:#}"))
}

/// A case's warning keys.
pub fn warning_keys(case: &Value) -> Vec<String> {
    case["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|w| w["key"].as_str().expect("key").to_string())
        .collect()
}

/// Where a case placed the carried file `current`, if anywhere.
pub fn placed_at(case: &Value, current: &str) -> Option<String> {
    case["placements"]
        .as_array()
        .expect("placements")
        .iter()
        .find(|p| p["current"] == current)
        .map(|p| p["at"].as_str().expect("at").to_string())
}

/// A YAML case entry for `name` at `commit` (base read from the repository),
/// with `extra` YAML lines (indented four spaces) after its base.
pub fn case_yaml(sandbox: &Sandbox, name: &str, commit: &str, extra: &str) -> String {
    let parents = sandbox.git(&["rev-list", "--parents", "-n", "1", commit]);
    let base = parents
        .split_whitespace()
        .nth(1)
        .map_or("null".to_string(), str::to_string);
    format!("  - name: {name}\n    commit: {commit}\n    base: {base}\n{extra}")
}
