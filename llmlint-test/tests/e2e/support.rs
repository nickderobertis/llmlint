//! What every journey shares: a real git repository in a temporary directory
//! (built with the git CLI, as a user's history is), and the built
//! `llmlint-test` run in it against the built `llmlint` and the mock harness,
//! with nothing from the ambient environment steering either.

// llmlint: ignore-file[e2e_not_mocked] every journey runs the built llmlint-test and the built llmlint as subprocesses over real git repositories; the one stand-in is the repository's mock-oneharness fixture for the oneharness subprocess, the paid model boundary, which AGENTS.md makes the only thing the e2e suites stand in, and the llmlint-test-live project drives the real oneharness and a real judge

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use llmlint_test::settings::env_name;
use llmlint_test::{ExamplesRequest, Options, RegisterRequest, Request, SuiteRequest};
use serde_json::Value;
use tempfile::TempDir;

/// The variable naming where the binaries llmlint-test drives (llmlint, the
/// mock harness) were built, when not beside this test: the coverage target
/// builds llmlint-test into a target directory of its own.
pub const DRIVEN_BIN_DIR: &str = "LLMLINT_E2E_BIN_DIR";

/// A binary in the target directory this test was built into
/// (`<target>/debug/deps/<test>` -> `<target>/debug/<name>`), or, for a binary
/// llmlint-test drives, in `LLMLINT_E2E_BIN_DIR` when that is set.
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

/// A temporary home for one journey: the repository, a private temporary
/// directory and `HOME`, and the mock harness's inputs and logs, all outside
/// the repository so none of them is carried or diffed.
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

    /// The private temporary directory every command gets.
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
        // `TMPDIR` is the temporary directory on Unix, `TMP`/`TEMP` on Windows;
        // no system git config (Git for Windows' turns on `core.autocrlf`).
        cmd.env("TMPDIR", self.tmp())
            .env("TMP", self.tmp())
            .env("TEMP", self.tmp())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", base.join("home"))
            // The home directory on Windows.
            .env("USERPROFILE", base.join("home"))
            .env("XDG_CONFIG_HOME", base.join("home/.config"))
            .env("XDG_DATA_HOME", base.join("home/.local/share"))
            .env(env_name("llmlint.bin"), built("llmlint"))
            .env(env_name("judge.oneharness_bin"), &mock)
            .env("LLMLINT_ONEHARNESS_BIN", &mock)
            .env("LLMLINT_HISTORY_DIR", base.join("history"))
            .env("LLMLINT_MOCK_VERDICTS", base.join("verdicts.json"))
            .env("LLMLINT_MOCK_TREELOG", base.join("trees"))
            .env("LLMLINT_MOCK_PROMPTLOG", base.join("prompts"))
            .env("LLMLINT_MOCK_RUNLOG", base.join("runs"));
    }

    /// Run `llmlint-test` with `args` and `--format json`; its exit code and
    /// the JSON it printed. A `register`, `check`, `run` or `examples` is driven through
    /// the public SDK too, on this same repository, first: see
    /// [`Sandbox::json_env`].
    pub fn json(&self, args: &[&str]) -> (i32, Value) {
        self.json_env(args, &[])
    }

    /// [`Sandbox::json`] with `env` set over the wiring.
    ///
    /// Every journey's `register`, `check`, `run` and `examples` is held to SDK parity
    /// here, rather than in a suite of its own: the typed SDK request the
    /// arguments mean runs first, in this process with the same environment,
    /// and everything it left in the sandbox (the case file `register`
    /// writes, the mock's logs, llmlint's history, the refs a fetch wrote in the
    /// clone) is put back before the binary runs, so the journey's own assertions read the binary's run
    /// alone. The two must give the same exit code, the same JSON (timings
    /// aside: wall-clock) and the same changes to the repository.
    pub fn json_env(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, Value) {
        self.json_in_env(&self.root(), args, env)
    }

    /// [`Sandbox::json`] run in `dir` (another clone in the sandbox).
    pub fn json_in(&self, dir: &Path, args: &[&str]) -> (i32, Value) {
        self.json_in_env(dir, args, &[])
    }

    fn json_in_env(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, Value) {
        let clone = dir
            .strip_prefix(self.base())
            .expect("a clone in the sandbox");
        let sdk = sdk_request(dir, args).map(|request| {
            let before = tree_state(self.base());
            let refs = refs(dir);
            let (code, value) = self.with_wired_env(env, || match request.execute() {
                Ok(response) => (
                    i32::from(response.exit_code()),
                    serde_json::to_value(&response).expect("a response is JSON"),
                ),
                Err(llmlint_test::Error::Refused(refusal)) => {
                    (1, serde_json::json!({ "refusal": refusal }))
                }
                Err(e) => panic!("the SDK errored on {args:?}: {e}"),
            });
            let changed = repo_changes(clone, &before, &tree_state(self.base()));
            restore(self.base(), &before);
            restore_refs(dir, &refs);
            (code, value, changed)
        });
        let before = tree_state(self.base());
        let (code, cli) = self.cli_json(dir, args, env);
        if let Some((sdk_code, sdk, sdk_changed)) = sdk {
            assert_eq!(sdk_code, code, "SDK vs CLI exit code for {args:?}");
            assert_eq!(
                without_timings(sdk),
                without_timings(cli.clone()),
                "SDK vs CLI result for {args:?}"
            );
            let changed = repo_changes(clone, &before, &tree_state(self.base()));
            assert_eq!(
                sdk_changed, changed,
                "SDK vs CLI changes to the repository for {args:?}"
            );
        }
        (code, cli)
    }

    /// The binary alone with `args`, `--format json` and `env`.
    fn cli_json(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, Value) {
        let mut all = args.to_vec();
        all.extend(["--format", "json"]);
        let mut cmd = self.cmd_in(dir, &all);
        cmd.envs(env.iter().copied());
        let out = cmd.output().expect("llmlint-test runs");
        (code(&out), parse(&out))
    }

    /// Run `f` in this process with exactly the environment the binary gets
    /// ([`Sandbox::wire`] plus `extra`), then put the process's back.
    pub fn with_wired_env<T>(&self, extra: &[(&str, &str)], f: impl FnOnce() -> T) -> T {
        let saved: Vec<_> = std::env::vars_os().collect();
        let mut probe = Command::new("unused");
        self.wire(&mut probe);
        probe.envs(extra.iter().copied());
        for (name, _) in &saved {
            let key = name.to_string_lossy();
            if STEERING_PREFIXES.iter().any(|p| key.starts_with(p)) {
                std::env::remove_var(name);
            }
        }
        for (key, value) in probe.get_envs() {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let result = f();
        for (name, _) in std::env::vars_os() {
            std::env::remove_var(name);
        }
        for (name, value) in saved {
            std::env::set_var(name, value);
        }
        result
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
        let mut files = listed(&dir);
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
    // As every wired command: no system config, so Git for Windows'
    // `core.autocrlf` never rewrites a checkout's line endings.
    cmd.env("GIT_CONFIG_NOSYSTEM", "1");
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

/// Whether a judged name is llmlint-test's own rationale judge's (`e1`, ...),
/// not an llmlint rule.
pub fn is_expectation_id(name: &str) -> bool {
    llmlint_test::names::ExpectationId::try_from(name).is_ok()
}

/// The call ordinal a mock log file's name ends in (`tree-3` -> 3).
fn ordinal(path: &Path) -> u64 {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit('-').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{} is no mock log file (`<kind>-<n>`)", path.display()))
}

/// The files in a mock log directory: none before the mock's first call
/// creates it, and any other failure to list it is the journey's to see.
fn listed(dir: &Path) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|entry| entry.expect("list a mock log").path())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => panic!("list {}: {e}", dir.display()),
    }
}

fn logged(dir: &Path) -> Vec<Value> {
    let mut files = listed(dir);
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

/// A JSON value without what no two runs share: its wall-clock fields and the id a
/// suite run is kept under.
pub fn without_timings(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                for key in ["timings", "seconds", "setup_seconds", "history_id"] {
                    map.remove(key);
                }
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut value);
    value
}

/// The typed SDK request a `register`, `check`, `run` or `examples` command
/// line means, run in `dir`, built field by field (not through the CLI's parser, so a parser slip
/// shows as a difference); `None` for any other command, or a `--name` no
/// [`llmlint_test::names::CaseName`] can hold.
pub fn sdk_request(dir: &Path, args: &[&str]) -> Option<Request> {
    let (&command, rest) = args.split_first()?;
    if !["register", "check", "run", "examples"].contains(&command) {
        return None;
    }
    let mut options = Options {
        cwd: Some(dir.to_path_buf()),
        ..Options::default()
    };
    let (mut positional, mut deny_warnings, mut all_rules) = (vec![], false, false);
    let (mut name, mut file, mut pull_request) = (None, None, None);
    let mut rule = vec![];
    let mut rest = rest.iter();
    while let Some(&arg) = rest.next() {
        let mut value = || {
            rest.next()
                .unwrap_or_else(|| panic!("{arg} takes a value"))
                .to_string()
        };
        match arg {
            "--deny-warnings" => deny_warnings = true,
            "--all-rules" => all_rules = true,
            "--set" => options.set.push(value()),
            "--config" => options.config = Some(value().into()),
            "--cwd" => options.cwd = Some(dir.join(value())),
            // A name the type refuses has no typed twin: the CLI's parser
            // refuses it, which the e2e rows check on their own.
            "--name" => name = Some(llmlint_test::names::CaseName::try_from(value()).ok()?),
            "--file" => file = Some(value().into()),
            "--rule" => rule.push(value().as_str().try_into().expect("a rule's name")),
            "--pull-request" => {
                pull_request = Some(value().parse().expect("a pull request number"))
            }
            flag if flag.starts_with("--") => panic!("no SDK field for {flag}"),
            _ => positional.push(arg.to_string()),
        }
    }
    let suite = |options, cases| SuiteRequest {
        options,
        cases,
        deny_warnings,
        all_rules,
    };
    Some(match command {
        "register" => {
            assert_eq!(positional.len(), 1, "register takes one commit: {args:?}");
            Request::Register(RegisterRequest {
                options,
                commit: positional.remove(0),
                pull_request,
                name,
                file,
            })
        }
        "examples" => Request::Examples(ExamplesRequest {
            options,
            cases: positional,
            rule,
        }),
        "check" => Request::Check(suite(options, positional)),
        _ => Request::Run(suite(options, positional)),
    })
}

/// Every ref of the repository at `dir`, with the object it names.
fn refs(dir: &Path) -> std::collections::BTreeMap<String, String> {
    git_in(dir, &["for-each-ref", "--format=%(refname) %(objectname)"])
        .lines()
        .map(|line| {
            let (name, id) = line.split_once(' ').expect("a ref and its object");
            (name.to_string(), id.to_string())
        })
        .collect()
}

/// Put the refs of the repository at `dir` back as `before` holds them.
fn restore_refs(dir: &Path, before: &std::collections::BTreeMap<String, String>) {
    let now = refs(dir);
    for name in now.keys().filter(|name| !before.contains_key(*name)) {
        git_in(dir, &["update-ref", "-d", name]);
    }
    for (name, id) in before
        .iter()
        .filter(|(name, id)| now.get(*name) != Some(id))
    {
        git_in(dir, &["update-ref", name, id]);
    }
}

/// One entry of a directory tree: a file's bytes, a symlink's target, or a
/// directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    File(Vec<u8>),
    Link(PathBuf),
    Dir,
}

/// Everything under `dir` by relative path, but a repository's `.git`.
pub fn tree_state(dir: &Path) -> std::collections::BTreeMap<PathBuf, Entry> {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, Entry>) {
        let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("list {}: {e}", dir.display()));
        for entry in entries {
            let path = entry.expect("list an entry").path();
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            let rel = path.strip_prefix(root).expect("under root").to_path_buf();
            let meta = fs::symlink_metadata(&path).expect("stat");
            if meta.file_type().is_symlink() {
                out.insert(rel, Entry::Link(fs::read_link(&path).expect("readlink")));
            } else if meta.is_dir() {
                out.insert(rel, Entry::Dir);
                walk(root, &path, out);
            } else {
                out.insert(rel, Entry::File(fs::read(&path).expect("read")));
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

type Changes = Vec<(PathBuf, Option<Entry>)>;

/// What changed under the clone at `clone` (relative to the sandbox)
/// between two states.
fn repo_changes(
    clone: &Path,
    before: &std::collections::BTreeMap<PathBuf, Entry>,
    after: &std::collections::BTreeMap<PathBuf, Entry>,
) -> Changes {
    let mut paths: Vec<&PathBuf> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter(|p| p.starts_with(clone) && before.get(*p) != after.get(*p))
        .map(|p| (p.clone(), after.get(p).cloned()))
        .collect()
}

/// Put the tree under `dir` back as `state` holds it.
fn restore(dir: &Path, state: &std::collections::BTreeMap<PathBuf, Entry>) {
    let now = tree_state(dir);
    // Deepest first, so a directory is empty when it goes.
    for (rel, entry) in now.iter().rev() {
        if state.get(rel) != Some(entry) {
            let path = dir.join(rel);
            match entry {
                Entry::Dir if state.get(rel).is_none() => {
                    fs::remove_dir_all(&path).expect("remove dir")
                }
                Entry::Dir => {}
                _ => fs::remove_file(&path).expect("remove"),
            }
        }
    }
    for (rel, entry) in state {
        let path = dir.join(rel);
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        match entry {
            Entry::Dir => fs::create_dir_all(&path).expect("create"),
            Entry::File(bytes) => fs::write(&path, bytes).expect("write"),
            #[cfg(unix)]
            Entry::Link(target) => std::os::unix::fs::symlink(target, &path).expect("symlink"),
            #[cfg(not(unix))]
            Entry::Link(_) => panic!("no symlinks here"),
        }
    }
}
