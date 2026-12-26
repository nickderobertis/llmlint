//! The `oneharness` subprocess client: build the `run` invocation, spawn it
//! with a wall-clock timeout, and extract the validated `structured` verdict.
//!
//! This is the one genuinely-external boundary in llmlint. oneharness enforces
//! and validates the JSON Schema itself (`--schema`), so the client only has to
//! pass the schema/system/prompt and read the winning result's `structured`
//! verdict — for a fallback run, the harness named in `fallback.ran`, not
//! blindly `results[0]` (which may be a harness skipped as unavailable).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use wait_timeout::ChildExt;

use crate::domain::verdict::RuleVerdict;
use crate::errors::{io_err, Error, Result};
use crate::history::documents::{
    Directory, HarnessName, HistoryRecordId, ModelName, ProjectId, SessionId,
};

/// Default binary name, resolved on `PATH`.
pub const DEFAULT_BIN: &str = "oneharness";

/// Minimum oneharness version llmlint requires, as `(major, minor, patch)`.
/// `--system-file` — which lets llmlint pass its (potentially large) rendered
/// system prompt by file path instead of as an argv string that could trip the
/// OS `Argument list too long` limit — landed in oneharness 0.3.12. (Read-only
/// mode, `--mode read-only`, has been required since 0.3.0.) The named
/// `failure_kind: "tool_deferred"` that lets llmlint give a specific diagnostic
/// when a bridged/managed harness defers a builtin tool instead of running it
/// (issue #142) landed in 0.3.21. `run --format json` — which lets llmlint ask
/// for the machine-readable report explicitly instead of relying on JSON being
/// `run`'s default output — landed in 0.14.0, the current floor. An older
/// binary lacks these (and refuses `--format` as an unknown argument), so it is
/// rejected up front.
// llmlint: ignore[invalid_states_unrepresentable] every u64 (major, minor, patch) triple is a valid semver core, and tuple order is semver-core order
pub const MIN_VERSION: (u64, u64, u64) = (0, 14, 0);

/// Minimum oneharness version for forwarding **more than one** oneharness config
/// file. oneharness 0.18.0 made `--config` repeatable, layering the files in the
/// order given (each later file overriding the earlier ones per field); an older
/// binary refuses a second `--config`. Required only when llmlint resolves
/// several files — a single file still works down to [`MIN_VERSION`], which is
/// why `pyproject.toml`'s `oneharness-cli` floor stays at that one.
// llmlint: ignore[invalid_states_unrepresentable] every u64 (major, minor, patch) triple is a valid semver core, and tuple order is semver-core order
pub const LAYERED_CONFIG_MIN_VERSION: (u64, u64, u64) = (0, 18, 0);

/// The first oneharness release whose `config --format json` report carries
/// [`ANSWER_SETTINGS`], which `llmlint fingerprint --judgment` digests. Only that
/// mode needs it: it is checked by the report holding the entry, and this release
/// is the one the refusal names.
// llmlint: ignore[invalid_states_unrepresentable] every u64 (major, minor, patch) triple is a valid semver core, and tuple order is semver-core order
pub const ANSWER_SETTINGS_MIN_VERSION: (u64, u64, u64) = (0, 38, 2);

const HISTORY_LABELS_ENV: &str = "ONEHARNESS_HISTORY_LABELS";

/// Add llmlint's role to oneharness's comma-separated `key=value` environment
/// format, replacing an inherited role while retaining every other label.
///
/// Contract source (oneharness README and parser at commit 23393fe):
/// <https://github.com/nickderobertis/oneharness/blob/23393fefc7873c57d09c4fa0f05ee50b8e250583/README.md#L1226-L1236>
/// and
/// <https://github.com/nickderobertis/oneharness/blob/23393fefc7873c57d09c4fa0f05ee50b8e250583/crates/oneharness-core/src/domain/config.rs#L339-L341>.
fn llmlint_history_labels(inherited: Option<String>) -> String {
    let mut labels: Vec<&str> = inherited
        .as_deref()
        .into_iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|label| {
            !label.is_empty()
                && label
                    .split_once('=')
                    .is_some_and(|(key, _)| !key.trim().is_empty() && key.trim() != "role")
        })
        .collect();
    labels.push("role=llmlint");
    labels.join(",")
}

/// Render a `(major, minor, patch)` version as `major.minor.patch`.
pub fn format_version((major, minor, patch): (u64, u64, u64)) -> String {
    format!("{major}.{minor}.{patch}")
}

/// Extract `(major, minor, patch)` from a `oneharness --version` line such as
/// `oneharness 0.3.0` or `oneharness 0.3.1 (abc)`. The first whitespace token
/// that starts with a `major.minor[.patch]` numeric run wins; a missing patch
/// defaults to 0 and any pre-release/build suffix is ignored. Returns `None`
/// when no such token is present.
fn parse_semver(version_line: &str) -> Option<(u64, u64, u64)> {
    for token in version_line.split_whitespace() {
        // Tolerate a leading `v` (e.g. `v0.3.0`).
        let token = token.strip_prefix('v').unwrap_or(token);
        // Take the leading numeric-dotted run, dropping any suffix like `-rc1`.
        let core: String = token
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let parts: Vec<&str> = core.split('.').filter(|p| !p.is_empty()).collect();
        // Need at least `major.minor` to call it a version (so the bare program
        // name and stray single integers don't masquerade as one).
        if parts.len() < 2 {
            continue;
        }
        let nums: Option<Vec<u64>> = parts.iter().map(|p| p.parse().ok()).collect();
        if let Some(nums) = nums {
            return Some((nums[0], nums[1], nums.get(2).copied().unwrap_or(0)));
        }
    }
    None
}

/// A handle to the oneharness binary (existence is checked lazily on use).
pub struct Client {
    pub bin: PathBuf,
}

/// True when `name` resolves in one of `paths`' directories, mirroring the
/// lookup `Command::new` does for a bare program name. On Windows, also probe
/// `name.exe` — the one extension our release archives and wheels ship.
fn found_in_paths(paths: &std::ffi::OsStr, name: &str) -> bool {
    std::env::split_paths(paths).any(|dir| {
        !dir.as_os_str().is_empty()
            && (dir.join(name).is_file()
                || (cfg!(windows) && dir.join(format!("{name}.exe")).is_file()))
    })
}

/// The oneharness binary sitting in `dir`, if any.
fn sibling_in(dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "oneharness.exe"
    } else {
        "oneharness"
    };
    let candidate = dir.join(name);
    candidate.is_file().then_some(candidate)
}

/// Resolve a `oneharness` living NEXT TO the running llmlint executable.
/// Tool-isolating installers (`uv tool install`, `pipx`) install the
/// llmlint-cli wheel and its oneharness-cli dependency into one private venv
/// but link only llmlint's own executable onto PATH — oneharness ends up
/// beside the real llmlint binary, invisible to a PATH lookup. Probing that
/// sibling makes those installs work with zero flags. `current_exe` is
/// canonicalized so the probe happens in the real venv `bin/`, not next to the
/// launcher symlink.
fn sibling_oneharness() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    sibling_in(exe.parent()?)
}

/// A record of one oneharness invocation, for the `-v` debug view: the exact
/// command line and the raw subprocess result. Empty/`None` fields mean that
/// stage wasn't reached (e.g. the binary was not found, so there is no output).
#[derive(Debug, Default, Clone)]
pub struct RunTrace {
    /// The exact command line (program + args), shell-quoted for copy/paste.
    pub command: String,
    /// Process exit code, if the child ran to completion.
    pub exit_code: Option<i32>,
    /// Raw stdout (the oneharness JSON report).
    pub stdout: String,
    /// Raw stderr.
    pub stderr: String,
    /// The call as history keeps it, once oneharness reported on it.
    pub call: Option<JudgeCall>,
}

/// One call to a judge: which harness and model answered, and the session that
/// holds the conversation where oneharness's own history is on.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct JudgeCall {
    pub harness: Option<HarnessName>,
    pub model: Option<ModelName>,
    pub session: Option<Session>,
}

/// A session in oneharness's history, by what `oneharness history show` opens it
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub name: SessionId,
    pub project: ProjectId,
    pub history_dir: Directory,
    /// The ids of the records this call left in it.
    pub records: Vec<HistoryRecordId>,
}

impl Session {
    /// The session in `file`, which a report names as its `history_file`:
    /// `<history dir>/<project>/<session>.jsonl`, each record naming its project in
    /// full. A file whose records cannot be read (one sealed for a confidentiality
    /// domain) is still known by where it is, and `cwd` is then its project.
    fn in_file(file: &Path, cwd: &Path) -> Option<Session> {
        #[derive(Deserialize)]
        struct Record {
            history_id: HistoryRecordId,
            session: SessionId,
            project: ProjectId,
        }
        let records: Vec<Record> = std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let (name, project) = match records.first() {
            Some(record) => (record.session.clone(), record.project.clone()),
            None => {
                let project = std::path::absolute(cwd).ok()?.display().to_string();
                (
                    file.file_stem()?.to_str()?.to_string().try_into().ok()?,
                    project.try_into().ok()?,
                )
            }
        };
        let history_dir = file.parent()?.parent()?.display().to_string();
        Some(Session {
            name,
            project,
            history_dir: history_dir.try_into().ok()?,
            records: records.into_iter().map(|r| r.history_id).collect(),
        })
    }
}

/// What a report says of the call itself; `None` for output that is no report,
/// since no judge was then reached.
fn judge_call(stdout: &[u8], cwd: &Path) -> Option<JudgeCall> {
    let report: Report = serde_json::from_slice(stdout).ok()?;
    // With no winner, the last harness tried is the one the call ended on.
    let answered = select_winner_index(&report)
        .and_then(|i| report.results.get(i))
        .or(report.results.last());
    Some(JudgeCall {
        harness: answered.and_then(|r| r.harness.clone()?.try_into().ok()),
        model: answered.and_then(|r| r.observed_model.clone().or(r.model.clone())),
        session: report
            .history_file
            .as_deref()
            .and_then(|file| Session::in_file(file, cwd)),
    })
}

/// One judge invocation request.
pub struct RunRequest<'a> {
    /// Harness id to select, or `None` to omit `--harness` and let oneharness
    /// use its own configured default harness.
    pub harness: Option<&'a str>,
    pub model: Option<&'a str>,
    pub system: &'a str,
    pub prompt: &'a str,
    pub schema: &'a Value,
    pub schema_max_retries: Option<u32>,
    pub cwd: &'a Path,
    pub timeout_secs: u64,
    /// oneharness config files to forward, each as its own `--config`, lowest
    /// layer first (replaces oneharness's own discovery when non-empty). More
    /// than one needs [`LAYERED_CONFIG_MIN_VERSION`]; see
    /// [`Client::check_layered_config_version`].
    pub oneharness_config: &'a [PathBuf],
    /// Pass `--no-config` so oneharness ignores its own config discovery.
    pub no_config: bool,
}

#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    results: Vec<RunResult>,
    /// Present only when oneharness ran in **fallback** mode: it names the
    /// harness that actually produced the verdict (`ran`) and lists those that
    /// fell through before it. In fallback mode `results` holds every *attempted*
    /// harness in priority order, so `results[0]` may be one skipped as
    /// unavailable — this block is the authority on which entry is the winner.
    #[serde(default)]
    fallback: Option<Fallback>,
    /// The file oneharness's own history recorded the call in, when that is on.
    #[serde(default)]
    history_file: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Fallback {
    /// The harness oneharness fell through to and ran (`None` if the whole chain
    /// failed and nothing ran).
    #[serde(default)]
    ran: Option<String>,
}

#[derive(Deserialize)]
struct RunResult {
    /// The harness this result is for; used to match the fallback winner.
    #[serde(default)]
    harness: Option<String>,
    #[serde(default, deserialize_with = "model_name")]
    model: Option<ModelName>,
    /// The model the harness itself reported, over the one asked for.
    #[serde(default, deserialize_with = "model_name")]
    observed_model: Option<ModelName>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    structured: Option<Value>,
    #[serde(default)]
    schema_valid: Option<bool>,
    #[serde(default)]
    schema_error: Option<String>,
    /// A coarse, named reason a run failed (oneharness >= 0.3.21). The one kind
    /// llmlint acts on is `tool_deferred`: the harness exited cleanly but only
    /// *proposed* a builtin tool (Read/Bash/…) for a controller to run instead
    /// of executing it, so it produced no verdict — the bridged/managed-session
    /// trap (issue #142).
    #[serde(default)]
    failure_kind: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// A model's name, none for a blank one: history is no reason to refuse a verdict.
fn model_name<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<ModelName>, D::Error> {
    let name = Option::<String>::deserialize(deserializer)?;
    Ok(name.and_then(|name| name.try_into().ok()))
}

impl RunResult {
    /// True when this result produced a non-null structured verdict — i.e. the
    /// harness actually ran and answered, not skipped/timed-out.
    fn produced_output(&self) -> bool {
        self.structured.as_ref().is_some_and(|v| !v.is_null())
    }
}

impl Client {
    /// Build a client for the given binary override, or the default on `PATH`,
    /// or — when neither resolves — a `oneharness` sitting beside the llmlint
    /// executable (how `uv tool install` / `pipx` lay out the wheels). An
    /// explicit override is always taken as-is; with no override, `PATH` wins
    /// over the sibling so an environment's chosen oneharness is never shadowed
    /// by a bundled one. When nothing resolves, keep the bare default so the
    /// "oneharness not found" error reads the same as before.
    pub fn new(bin_override: Option<&str>) -> Client {
        let bin = match bin_override {
            Some(b) => PathBuf::from(b),
            None => {
                let on_path = std::env::var_os("PATH")
                    .is_some_and(|paths| found_in_paths(&paths, DEFAULT_BIN));
                if on_path {
                    PathBuf::from(DEFAULT_BIN)
                } else {
                    sibling_oneharness().unwrap_or_else(|| PathBuf::from(DEFAULT_BIN))
                }
            }
        };
        Client { bin }
    }

    /// Run `oneharness --version`, mapping a missing binary to a clear error.
    pub fn version(&self) -> Result<String> {
        let output = match Command::new(&self.bin).arg("--version").output() {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::OneharnessNotFound(self.bin.display().to_string()))
            }
            Err(e) => return Err(io_err("running oneharness --version", e)),
        };
        if !output.status.success() {
            return Err(Error::Oneharness(format!(
                "`{} --version` failed: {}",
                self.bin.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Confirm the installed oneharness satisfies [`MIN_VERSION`], returning its
    /// raw `--version` string on success. A binary older than the minimum (or
    /// one whose version can't be parsed) is rejected, since read-only mode —
    /// llmlint's guarantee that the harness never edits files — requires it.
    pub fn check_min_version(&self) -> Result<String> {
        let raw = self.version()?;
        match parse_semver(&raw) {
            Some(v) if v >= MIN_VERSION => Ok(raw),
            Some(_) => Err(Error::OneharnessTooOld {
                found: raw,
                required: format_version(MIN_VERSION),
            }),
            None => Err(Error::Oneharness(format!(
                "could not determine the oneharness version from {raw:?}; llmlint \
                 requires oneharness >= {} for read-only mode",
                format_version(MIN_VERSION)
            ))),
        }
    }

    /// Confirm oneharness can layer `files` config files, given the `--version`
    /// string [`Client::check_min_version`] returned. More than one file needs
    /// [`LAYERED_CONFIG_MIN_VERSION`] (repeatable `--config`); one file or none
    /// passes on any version `check_min_version` accepted. Never degrades to
    /// forwarding only the first file.
    pub fn check_layered_config_version(raw: &str, files: usize) -> Result<()> {
        if files <= 1 {
            return Ok(());
        }
        match parse_semver(raw) {
            Some(v) if v >= LAYERED_CONFIG_MIN_VERSION => Ok(()),
            _ => Err(Error::OneharnessTooOldForLayeredConfig {
                found: raw.to_string(),
                required: format_version(LAYERED_CONFIG_MIN_VERSION),
                files,
            }),
        }
    }

    /// The configuration oneharness would resolve for a judge run from `cwd`
    /// with `configs` forwarded as layered `--config`s: `oneharness config --cwd
    /// <cwd> [--config <file>]... --format json`, the effective layered config
    /// (discovered or named files, each `extends` chain, and the `ONEHARNESS_*`
    /// environment overrides) as `{value, source}` per field. Spawned with the
    /// same history-label environment a judge run gets, so it reports exactly what
    /// that run would see. llmlint never resolves oneharness's configuration
    /// itself; a refusal (an unreadable or invalid file) is oneharness's own
    /// message.
    pub fn resolved_config(&self, cwd: &Path, configs: &[PathBuf]) -> Result<Value> {
        let mut args: Vec<OsString> = vec![
            "config".into(),
            "--cwd".into(),
            cwd.as_os_str().to_os_string(),
            "--format".into(),
            "json".into(),
        ];
        // oneharness resolves a relative `--config` against its own working
        // directory, this process's, and reports the files it read by the
        // path it resolved, so a relative one comes back relative, its
        // `extends` parents too. Made absolute against that same directory,
        // each resolves to the same file and every reported path is absolute.
        for c in configs {
            let c = std::path::absolute(c)
                .map_err(|e| io_err(format!("resolving {}", c.display()), e))?;
            args.push("--config".into());
            args.push(c.into_os_string());
        }
        let output = match Command::new(&self.bin)
            .args(&args)
            .env(
                HISTORY_LABELS_ENV,
                llmlint_history_labels(std::env::var(HISTORY_LABELS_ENV).ok()),
            )
            .stdin(Stdio::null())
            .output()
        {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::OneharnessNotFound(self.bin.display().to_string()))
            }
            Err(e) => return Err(io_err("running oneharness config", e)),
        };
        if !output.status.success() {
            return Err(Error::HarnessConfig(format!(
                "`{}` could not resolve it (exit {:?}): {}; fix the oneharness config it \
                 names, or check the files oneharness discovers from {}",
                render_command(&self.bin, &args),
                output.status.code(),
                String::from_utf8_lossy(&output.stderr).trim(),
                cwd.display()
            )));
        }
        let report: Value = serde_json::from_slice(&output.stdout).map_err(|e| {
            Error::HarnessConfig(format!(
                "could not parse `oneharness config` output ({e}); stderr: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        })?;
        if let Err(problem) = config_report_problem(&report) {
            return Err(Error::HarnessConfig(format!(
                "`oneharness config` did not report a configuration ({problem}; got: {}); \
                 upgrade oneharness or check {}",
                truncate(&report.to_string(), 200),
                self.bin.display()
            )));
        }
        Ok(report)
    }

    /// Run one judge and return its per-rule verdicts. Convenience wrapper over
    /// [`Client::run_with_trace`] that discards the debug trace.
    pub fn run(&self, req: &RunRequest) -> Result<BTreeMap<String, RuleVerdict>> {
        self.run_with_trace(req).1
    }

    /// Run one judge, returning both a [`RunTrace`] (the exact command + raw
    /// result, for `-v` debug output) and the parsed per-rule verdicts. The
    /// trace is always returned — even when the run errors — so a failure can
    /// be inspected; its fields are best-effort and empty before the relevant
    /// stage is reached.
    pub fn run_with_trace(
        &self,
        req: &RunRequest,
    ) -> (RunTrace, Result<BTreeMap<String, RuleVerdict>>) {
        // A human-readable harness label for error messages; when unset, the
        // harness is whichever default oneharness resolves from its own config.
        let harness = req.harness.unwrap_or("oneharness default");
        let mut trace = RunTrace::default();

        let mut schema_file = match tempfile::Builder::new()
            .prefix("llmlint-schema-")
            .suffix(".json")
            .tempfile()
        {
            Ok(f) => f,
            Err(e) => return (trace, Err(io_err("creating schema temp file", e))),
        };
        match serde_json::to_vec(req.schema)
            .map_err(|e| Error::Io(e.to_string()))
            .and_then(|bytes| {
                schema_file
                    .write_all(&bytes)
                    .and_then(|_| schema_file.flush())
                    .map_err(|e| io_err("writing schema temp file", e))
            }) {
            Ok(()) => {}
            Err(e) => return (trace, Err(e)),
        }

        // The rendered system prompt carries the whole judge briefing — rules,
        // compact per-rule scope, and every changed file's inlined diff — so it
        // can be large. Passed inline as `--system <TEXT>` it trips the OS
        // single-argument limit and fails at spawn with `Argument list too long`
        // (E2BIG). Write it to a temp file and hand oneharness `--system-file`
        // instead, exactly as the schema is passed by path (requires oneharness
        // >= MIN_VERSION; checked up front).
        let mut system_file = match tempfile::Builder::new()
            .prefix("llmlint-system-")
            .suffix(".txt")
            .tempfile()
        {
            Ok(f) => f,
            Err(e) => return (trace, Err(io_err("creating system temp file", e))),
        };
        match system_file
            .write_all(req.system.as_bytes())
            .and_then(|_| system_file.flush())
            .map_err(|e| io_err("writing system temp file", e))
        {
            Ok(()) => {}
            Err(e) => return (trace, Err(e)),
        }

        // Build the arg vector once, so the spawned command and the displayed
        // trace command can never drift apart.
        let mut args: Vec<OsString> = vec![
            "run".into(),
            "--system-file".into(),
            system_file.path().as_os_str().to_os_string(),
            "--prompt".into(),
            req.prompt.into(),
            "--schema".into(),
            schema_file.path().as_os_str().to_os_string(),
            "--cwd".into(),
            req.cwd.as_os_str().to_os_string(),
            "--timeout".into(),
            req.timeout_secs.to_string().into(),
            // llmlint is a judge, never an editor: run the harness in read-only
            // mode so it may read target files but can't edit them or run
            // commands. (Requires oneharness >= MIN_VERSION; checked up front.)
            "--mode".into(),
            "read-only".into(),
            "--require-available".into(),
            // Ask for the JSON report llmlint parses rather than relying on it
            // being `run`'s default output (oneharness defaults to a human
            // text view). `--compact` keeps it on one line. (Requires
            // oneharness >= MIN_VERSION; checked up front.)
            "--format".into(),
            "json".into(),
            "--compact".into(),
        ];
        if let Some(h) = req.harness {
            args.push("--harness".into());
            args.push(h.into());
        }
        if let Some(m) = req.model {
            args.push("--model".into());
            args.push(m.into());
        }
        if let Some(n) = req.schema_max_retries {
            args.push("--schema-max-retries".into());
            args.push(n.to_string().into());
        }
        if req.no_config {
            args.push("--no-config".into());
        } else {
            for c in req.oneharness_config {
                args.push("--config".into());
                args.push(c.as_os_str().to_os_string());
            }
        }
        trace.command = render_command(&self.bin, &args);

        let mut cmd = Command::new(&self.bin);
        cmd.args(&args)
            .env(
                HISTORY_LABELS_ENV,
                llmlint_history_labels(std::env::var(HISTORY_LABELS_ENV).ok()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (
                    trace,
                    Err(Error::OneharnessNotFound(self.bin.display().to_string())),
                )
            }
            Err(e) => return (trace, Err(io_err("spawning oneharness", e))),
        };

        // Give oneharness its own timeout plus a margin before we hard-kill it,
        // so a clean per-harness `timeout` result can still come back as JSON.
        let wall = Duration::from_secs(req.timeout_secs.saturating_add(30));
        let capture = match wait_capture(child, wall) {
            Ok(Some(c)) => c,
            Ok(None) => {
                return (
                    trace,
                    Err(Error::Oneharness(format!(
                        "oneharness did not exit within {}s (harness {})",
                        wall.as_secs(),
                        harness
                    ))),
                )
            }
            Err(e) => return (trace, Err(e)),
        };
        trace.exit_code = capture.status.code();
        trace.stdout = String::from_utf8_lossy(&capture.stdout).into_owned();
        trace.stderr = String::from_utf8_lossy(&capture.stderr).into_owned();
        trace.call = judge_call(&capture.stdout, req.cwd);

        let verdicts = parse_verdicts(&capture, harness);
        (trace, verdicts)
    }

    /// Confirm the harness actually *executes* tools, not merely that its binary
    /// answers — the gap `doctor`'s version check can't see (issue #142). Writes
    /// a marker to a temp file and asks the harness to read it back with its
    /// file-reading tool; a deployment that runs tools inline returns a verdict
    /// ([`ProbeOutcome::Executed`]), while a bridged/managed one *defers* the
    /// Read to a controller and oneharness reports `tool_deferred`
    /// ([`ProbeOutcome::Deferred`]). Read is chosen because it is permitted in
    /// read-only mode and mirrors how the judge reads the files it reviews.
    ///
    /// Makes a real, billed model call, so it is opt-in (`doctor --probe`) and
    /// never on llmlint's default paths. Any error other than a deferral (auth,
    /// missing harness, timeout) propagates so the probe can't mask it.
    pub fn probe(
        &self,
        harness: Option<&str>,
        model: Option<&str>,
        timeout_secs: u64,
    ) -> Result<ProbeOutcome> {
        // A marker the harness can only report by actually reading the file, so
        // a deferring deployment is forced to defer the Read rather than guess.
        const MARKER: &str = "LLMLINT_PROBE_OK";
        let mut probe_file = tempfile::Builder::new()
            .prefix("llmlint-probe-")
            .suffix(".txt")
            .tempfile()
            .map_err(|e| io_err("creating probe temp file", e))?;
        probe_file
            .write_all(MARKER.as_bytes())
            .and_then(|_| probe_file.flush())
            .map_err(|e| io_err("writing probe temp file", e))?;
        let path = probe_file.path();
        let cwd = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let prompt = format!(
            "Use your file-reading tool to read the file at {} and report whether \
             its entire contents are exactly `{MARKER}`.",
            path.display()
        );
        let schema = json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "read_ok": { "type": "boolean" } },
            "required": ["read_ok"],
        });
        let req = RunRequest {
            harness,
            model,
            system: "You are a probe. Use your tools to answer; never guess.",
            prompt: &prompt,
            schema: &schema,
            schema_max_retries: None,
            cwd: &cwd,
            timeout_secs,
            oneharness_config: &[],
            no_config: false,
        };
        match self.run(&req) {
            Ok(_) => Ok(ProbeOutcome::Executed),
            Err(Error::ToolDeferred { detail, .. }) => Ok(ProbeOutcome::Deferred(detail)),
            Err(e) => Err(e),
        }
    }
}

/// The outcome of [`Client::probe`]: whether the harness runs tools inline.
#[derive(Debug)]
pub enum ProbeOutcome {
    /// The harness executed a tool and answered — tool-using runs work here.
    Executed,
    /// The harness deferred the tool instead of running it (a bridged/managed
    /// deployment). The string is oneharness's actionable detail (it names the
    /// deferred tool).
    Deferred(String),
}

/// Parse one captured oneharness run into its per-rule verdicts (the verdict
/// extraction split out so `run_with_trace` can keep the trace on every path).
fn parse_verdicts(capture: &Capture, harness: &str) -> Result<BTreeMap<String, RuleVerdict>> {
    let report: Report = serde_json::from_slice(&capture.stdout).map_err(|e| {
        Error::Oneharness(format!(
            "could not parse oneharness output ({e}); exit {:?}; stderr: {}",
            capture.status.code(),
            String::from_utf8_lossy(&capture.stderr).trim()
        ))
    })?;

    if report.results.is_empty() {
        return Err(Error::Oneharness(format!(
            "oneharness returned no results for harness {harness}"
        )));
    }

    // Pick which result carries the verdict. For a single-harness run that is
    // `results[0]`. In **fallback** mode oneharness runs harnesses in priority
    // order and names the one that actually ran in `fallback.ran`, while
    // `results` still lists every *attempted* harness (including any skipped as
    // unavailable) in that order — so `results[0]` can be a skipped entry, not
    // the winner (issue #146). Select the named winner; when the whole chain
    // failed with nothing to select, report the entire chain rather than a
    // single skipped harness's "no structured output".
    let winner = select_winner_index(&report);
    let result = match winner {
        Some(i) => report.results.into_iter().nth(i).expect("index in range"),
        None => return Err(fallback_chain_error(&report, harness)),
    };

    // A deferred builtin tool is a *named* failure (oneharness >= 0.3.21), not a
    // schema/output error: the harness proposed a tool (Read/Bash/…) for an
    // external controller to run and stopped, so there is no verdict. Check it
    // first — without this it would fall through to the schema-invalid or
    // no-structured-output branch below and read like a config bug, which is the
    // whole wall issue #142 describes. Surface oneharness's actionable `error`
    // (it names the tool) inside a specific, pointed diagnostic.
    if result.failure_kind.as_deref() == Some("tool_deferred") {
        return Err(Error::ToolDeferred {
            harness: harness.to_string(),
            detail: result
                .error
                .filter(|e| !e.trim().is_empty())
                .unwrap_or_else(|| {
                    "The harness deferred a builtin tool call to a controller.".into()
                }),
        });
    }

    if result.schema_valid == Some(false) {
        return Err(Error::Oneharness(format!(
            "harness {} produced output that failed schema validation: {}",
            harness,
            result
                .schema_error
                .unwrap_or_else(|| "unknown error".into())
        )));
    }

    let structured = match result.structured {
        Some(v) if !v.is_null() => v,
        _ => {
            return Err(Error::Oneharness(format!(
                "harness {} returned no structured output (status {:?}): {}",
                harness,
                result.status.as_deref().unwrap_or("?"),
                result.error.unwrap_or_else(|| "no error reported".into())
            )))
        }
    };

    serde_json::from_value(structured).map_err(|e| {
        Error::Oneharness(format!("invalid verdict shape from harness {harness}: {e}"))
    })
}

/// Choose the index of the `results` entry that carries the run's verdict.
///
/// - **Non-fallback run** (no `fallback` block): a single result, so index 0.
/// - **Fallback run:** oneharness names the harness it fell through to and ran
///   in `fallback.ran`; select that entry. If the name can't be matched (or is
///   absent), fall back to the first entry that actually produced structured
///   output — the equivalent signal. Returns `None` only when a fallback chain
///   left no successful harness, so the caller can report the whole chain.
fn select_winner_index(report: &Report) -> Option<usize> {
    let Some(fallback) = &report.fallback else {
        // Single-harness run: the sole result is the verdict.
        return (!report.results.is_empty()).then_some(0);
    };
    if let Some(ran) = fallback.ran.as_deref() {
        if let Some(i) = report
            .results
            .iter()
            .position(|r| r.harness.as_deref() == Some(ran))
        {
            return Some(i);
        }
    }
    // No usable `fallback.ran`: the winner is the first harness that answered.
    report.results.iter().position(RunResult::produced_output)
}

/// Build the error for a fallback run where no harness produced a verdict,
/// naming every attempted harness and why it failed (status + error) so the
/// message reflects the whole chain instead of a single skipped harness.
fn fallback_chain_error(report: &Report, harness: &str) -> Error {
    let chain: Vec<String> = report
        .results
        .iter()
        .map(|r| {
            let name = r.harness.as_deref().unwrap_or("?");
            let status = r.status.as_deref().unwrap_or("?");
            match r.error.as_deref() {
                Some(e) if !e.is_empty() => format!("{name} ({status}: {e})"),
                _ => format!("{name} ({status})"),
            }
        })
        .collect();
    Error::Oneharness(format!(
        "all harnesses in the fallback chain failed for {harness}: {}",
        chain.join(", ")
    ))
}

// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] the other side of this shape is the released oneharness's `config --format json` report, which publishes no schema to derive from or reconcile against offline; the reconciliation is `fingerprint_reads_the_real_harness_configuration` and `the_mock_reports_the_real_domain_entries` in the real-oneharness tier (`just test-oneharness`), which run this exact check against the released binary at the `oneharness-cli-report-version` pin, the same out-of-gate real-tool gate the mock-oneharness wire double relies on; in every gate, the oneharness-report project's `fingerprint_reads_the_report_release` runs it against that release's bootstrap install and `every_released_report_within_the_floor_resolves_the_same_judge` against reports captured from the floor, 0.38.0 and 0.38.2 (tests/fixtures/oneharness_config/)
/// The report's confidentiality-domain entries (oneharness >= 0.35.0): plain
/// values, not `{value, source}` settings — `domains` maps each declared domain's
/// name to its declaration, and `domain_replacements` lists each chain entry a
/// sealed run swapped for its cleared variant. The selected `domain` itself is an
/// ordinary setting.
pub const DOMAIN_ENTRIES: [&str; 2] = ["domains", "domain_replacements"];

/// The report's `answer_settings` entry (oneharness >= 0.38.2): a plain object,
/// not a `{value, source}` setting — `{"candidates": [{"harness", "model",
/// "settings"}, ...]}`, one per distinct candidate the selection reaches, each
/// holding only the settings that can change what the model is asked or how it
/// answers, deduplicated and sorted by oneharness.
pub const ANSWER_SETTINGS: &str = "answer_settings";

/// The `config_files` entry `oneharness config` lists for its `ONEHARNESS_*`
/// environment overrides, which are no file. The mock harness lists it from
/// here, and the real-oneharness tier holds the released oneharness to it.
pub const ENVIRONMENT_ENTRY: &str = "environment";

/// The settings oneharness has reported, from the multi-file floor through
/// 0.38.2: each must be a well-formed `{value, source}` setting (a leaf, or a
/// table of them). Any other entry is one a newer oneharness added (see
/// [`is_plain_entry`]), so a report is never refused for a field llmlint has not
/// met. `every_released_report_within_the_floor_resolves_the_same_judge` holds
/// this list to the captured reports.
pub const KNOWN_SETTINGS: [&str; 34] = [
    "all",
    "allowed_tools",
    "auto_compact_tokens",
    "bypass",
    "denied_tools",
    "domain",
    "env",
    "exclude",
    "harness",
    "harnesses",
    "history",
    "history_dir",
    "history_labels",
    "history_pointer_file",
    "hooks",
    "load_mcp",
    "load_skills",
    "max_parallel",
    "mode",
    "model",
    "models",
    "output_format",
    "reasoning",
    "replace_system",
    "require_available",
    "run_mode",
    "schema_file",
    "schema_max_retries",
    "server_overloaded_max_retries",
    "stream",
    "sync",
    "system",
    "timeout",
    "tool_set",
];

/// The report's metadata entries: what oneharness read and the report's shape
/// version, not settings of the run.
pub const METADATA_ENTRIES: [&str; 2] = ["config_files", "schema_version"];

/// Why `value` at `path` is not a `{value, source}` setting: a leaf whose
/// `source` is a path, label or `null`, or a table of settings nested to any
/// depth (e.g. `harness.<id>.model`, `history_labels.<key>`).
fn setting_problem(path: &str, value: &Value) -> std::result::Result<(), String> {
    let Some(map) = value.as_object() else {
        return Err(format!("`{path}` is not a {{value, source}} setting"));
    };
    let leaf = map.len() == 2 && map.contains_key("value") && map.contains_key("source");
    if leaf {
        return match &map["source"] {
            Value::String(_) | Value::Null => Ok(()),
            _ => Err(format!("`{path}.source` is not a source")),
        };
    }
    map.iter()
        .try_for_each(|(k, v)| setting_problem(&format!("{path}.{k}"), v))
}

/// Whether the report's top-level `key` is a plain value, hashed as reported,
/// rather than a `{value, source}` setting collapsed to its values: the
/// [`DOMAIN_ENTRIES`], [`ANSWER_SETTINGS`], and any entry a newer oneharness
/// added that is not shaped as a setting. A new field oneharness ships beside an
/// unchanged report (as 0.38.2 shipped `answer_settings`) is read this way
/// rather than refused, so no installed llmlint breaks on it.
pub fn is_plain_entry(key: &str, value: &Value) -> bool {
    DOMAIN_ENTRIES.contains(&key)
        || key == ANSWER_SETTINGS
        || (!KNOWN_SETTINGS.contains(&key)
            && !METADATA_ENTRIES.contains(&key)
            && setting_problem(key, value).is_err())
}

/// Why `report` is not a `oneharness config` report, if it is not one: it must
/// be an object with a `config_files` list of strings, the [`DOMAIN_ENTRIES`]
/// (when present) a table of declarations and a list of replacements, the
/// [`ANSWER_SETTINGS`] (when present) a list of `candidates`, each naming its
/// `harness`, its `model` (a name, or `null`) and its `settings` object, and
/// each of the [`KNOWN_SETTINGS`] a `{value, source}` setting. A known entry of
/// any other shape would be hashed as a configuration nothing resolved, so it
/// is refused by name. An entry llmlint does not know is admitted whatever its
/// shape ([`is_plain_entry`]): a newer oneharness's addition, not a defect.
pub(crate) fn config_report_problem(report: &Value) -> std::result::Result<(), String> {
    let Some(fields) = report.as_object() else {
        return Err("expected a JSON object".into());
    };
    let listed = fields
        .get("config_files")
        .and_then(Value::as_array)
        .is_some_and(|files| files.iter().all(Value::is_string));
    if !listed {
        return Err("expected a `config_files` list of paths".into());
    }
    if let Some(domains) = fields.get("domains") {
        let declared = domains
            .as_object()
            .is_some_and(|m| m.values().all(Value::is_object));
        if !declared {
            return Err("`domains` is not a table of domain declarations".into());
        }
    }
    if let Some(replacements) = fields.get("domain_replacements") {
        let listed = replacements
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_object));
        if !listed {
            return Err("`domain_replacements` is not a list of replacements".into());
        }
    }
    if let Some(answer) = fields.get(ANSWER_SETTINGS) {
        let candidate = |c: &Value| {
            c.get("harness").is_some_and(Value::is_string)
                && c.get("model").is_some_and(|m| m.is_string() || m.is_null())
                && c.get("settings").is_some_and(Value::is_object)
        };
        let listed = answer
            .get("candidates")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().all(candidate));
        if !listed {
            return Err(
                "`answer_settings` is not a list of `{harness, model, settings}` candidates".into(),
            );
        }
    }
    fields
        .iter()
        .filter(|(k, _)| KNOWN_SETTINGS.contains(&k.as_str()))
        .try_for_each(|(k, v)| setting_problem(k, v))
}
// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

/// At most `max` characters of `s`, marked when cut.
fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Render `bin` + `args` as a single shell-quoted command line for display.
fn render_command(bin: &Path, args: &[OsString]) -> String {
    let mut parts = vec![shell_quote(&bin.to_string_lossy())];
    parts.extend(args.iter().map(|a| shell_quote(&a.to_string_lossy())));
    parts.join(" ")
}

/// Quote a single argument for copy/paste into a POSIX shell. Bare when it is
/// safe (common path/flag characters), single-quoted otherwise.
fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@,+".contains(&b));
    if safe {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

struct Capture {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Wait for `child` up to `wall`, draining stdout/stderr in threads so a large
/// stream can't deadlock the wait. `Ok(None)` means it timed out (and was
/// killed); `Ok(Some(_))` carries the exit status and captured output.
fn wait_capture(mut child: Child, wall: Duration) -> Result<Option<Capture>> {
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = child.stderr.take().expect("piped stderr");
    let out_h = thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let err_h = thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });

    let status = match child
        .wait_timeout(wall)
        .map_err(|e| io_err("waiting for subprocess", e))?
    {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
    };
    Ok(Some(Capture {
        status,
        stdout: out_h.join().unwrap_or_default(),
        stderr: err_h.join().unwrap_or_default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    fn req<'a>(schema: &'a Value, cwd: &'a Path) -> RunRequest<'a> {
        RunRequest {
            harness: Some("claude-code"),
            model: None,
            system: "sys",
            prompt: "go",
            schema,
            schema_max_retries: None,
            cwd,
            timeout_secs: 5,
            oneharness_config: &[],
            no_config: true,
        }
    }

    #[test]
    fn a_call_names_the_model_that_answered_over_the_one_asked_for() {
        let model = |observed: Value, asked: Value| {
            let report = json!({
                "history_file": null,
                "results": [{"harness": "claude-code", "observed_model": observed, "model": asked}],
            });
            let call = judge_call(report.to_string().as_bytes(), Path::new("/srv")).unwrap();
            assert_eq!(call.harness.unwrap().as_str(), "claude-code");
            assert_eq!(call.session, None);
            call.model.map(|model| model.as_str().to_string())
        };
        let (answered, asked) = (json!("answered"), json!("asked"));
        assert_eq!(model(answered, asked.clone()).as_deref(), Some("answered"));
        assert_eq!(model(Value::Null, asked).as_deref(), Some("asked"));
        assert_eq!(model(Value::Null, Value::Null), None);
        assert_eq!(model(json!(""), json!("asked")).as_deref(), Some("asked"));
        assert_eq!(judge_call(b"no report", Path::new("/srv")), None);
    }

    #[test]
    fn missing_binary_is_not_found_error() {
        let client = Client::new(Some("definitely-not-a-real-binary-xyz"));
        assert!(matches!(
            client.version(),
            Err(Error::OneharnessNotFound(_))
        ));
        let schema = json!({"type": "object"});
        let cwd = std::env::temp_dir();
        assert!(matches!(
            client.run(&req(&schema, &cwd)),
            Err(Error::OneharnessNotFound(_))
        ));
    }

    #[test]
    fn trace_records_the_command_even_when_the_run_fails() {
        let client = Client::new(Some("definitely-not-a-real-binary-xyz"));
        let schema = json!({"type": "object"});
        let cwd = std::env::temp_dir();
        let (trace, result) = client.run_with_trace(&req(&schema, &cwd));
        // The exact command is captured for `-v` even though spawning failed.
        assert!(trace.command.contains("definitely-not-a-real-binary-xyz"));
        // The large system prompt is passed by file, not inline, so the traced
        // command shows `--system-file <path>` rather than the system text.
        assert!(trace.command.contains("run --system-file"));
        assert!(trace.command.contains("--harness claude-code"));
        // No process ran, so there is no output and the run errored.
        assert!(trace.exit_code.is_none());
        assert!(trace.stdout.is_empty());
        assert!(matches!(result, Err(Error::OneharnessNotFound(_))));
    }

    #[test]
    fn every_run_asks_for_the_json_report() {
        // oneharness defaults `run` to a human text view; llmlint parses JSON,
        // so the argv must request it whichever optional flags are present.
        let client = Client::new(Some("definitely-not-a-real-binary-xyz"));
        let schema = json!({"type": "object"});
        let cwd = std::env::temp_dir();
        let config = std::env::temp_dir().join("oneharness.toml");
        let bare = RunRequest {
            harness: None,
            no_config: false,
            ..req(&schema, &cwd)
        };
        let full = RunRequest {
            model: Some("some-model"),
            schema_max_retries: Some(2),
            oneharness_config: std::slice::from_ref(&config),
            no_config: false,
            ..req(&schema, &cwd)
        };
        for r in [bare, req(&schema, &cwd), full] {
            let (trace, _) = client.run_with_trace(&r);
            assert!(
                trace.command.contains(" --format json --compact"),
                "{}",
                trace.command
            );
        }
    }

    #[test]
    fn parse_semver_reads_major_minor_patch() {
        assert_eq!(parse_semver("oneharness 0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_semver("oneharness 0.3.1 (abc)"), Some((0, 3, 1)));
        assert_eq!(parse_semver("oneharness 0.2.529 (mock)"), Some((0, 2, 529)));
        assert_eq!(parse_semver("oneharness 1.2.3"), Some((1, 2, 3)));
        // A missing patch defaults to 0; a leading `v` and a pre-release suffix
        // are tolerated.
        assert_eq!(parse_semver("oneharness 0.4"), Some((0, 4, 0)));
        assert_eq!(parse_semver("v0.5.0"), Some((0, 5, 0)));
        assert_eq!(parse_semver("oneharness 0.3.0-rc1"), Some((0, 3, 0)));
    }

    #[test]
    fn parse_semver_rejects_non_versions() {
        assert_eq!(parse_semver("oneharness"), None);
        assert_eq!(parse_semver(""), None);
        // A bare integer is not a version (needs at least major.minor).
        assert_eq!(parse_semver("oneharness 7"), None);
    }

    #[test]
    fn min_version_comparison_uses_tuple_order() {
        // Sanity-check the ordering the `check_min_version` gate relies on.
        assert!((0, 14, 0) >= MIN_VERSION);
        assert!((0, 14, 1) >= MIN_VERSION);
        assert!((0, 15, 0) >= MIN_VERSION);
        assert!((1, 0, 0) >= MIN_VERSION);
        assert!((0, 13, 99) < MIN_VERSION);
        assert!((0, 3, 21) < MIN_VERSION);
        assert!((0, 3, 0) < MIN_VERSION);
    }

    #[test]
    fn layered_config_floor_applies_only_to_several_files() {
        // One file (or none) passes on any version the base gate accepted...
        for files in [0, 1] {
            assert!(Client::check_layered_config_version("oneharness 0.14.0", files).is_ok());
        }
        // ...several need repeatable `--config`: at the floor or above passes.
        let (major, minor, patch) = LAYERED_CONFIG_MIN_VERSION;
        let floor = format!("oneharness {major}.{minor}.{patch}");
        assert!(Client::check_layered_config_version(&floor, 2).is_ok());
        assert!(Client::check_layered_config_version("oneharness 1.0.0", 3).is_ok());
        // Below it is refused, naming the found version, the floor and the count.
        let err = Client::check_layered_config_version("oneharness 0.17.9 (x)", 2)
            .unwrap_err()
            .to_string();
        assert!(err.contains("oneharness 0.17.9 (x) is too old"), "{err}");
        assert!(
            err.contains(&format!(">= {major}.{minor}.{patch}")),
            "{err}"
        );
        assert!(err.contains("layer 2 oneharness config files"), "{err}");
        // An unparseable version can't prove the floor, so it is refused too.
        assert!(Client::check_layered_config_version("oneharness", 2).is_err());
    }

    #[test]
    fn layered_config_floor_is_above_the_base_floor() {
        assert!(LAYERED_CONFIG_MIN_VERSION > MIN_VERSION);
    }

    #[test]
    fn each_oneharness_config_is_its_own_flag_in_order() {
        let client = Client::new(Some("definitely-not-a-real-binary-xyz"));
        let schema = json!({"type": "object"});
        let cwd = std::env::temp_dir();
        let files = [PathBuf::from("a.toml"), PathBuf::from("b.toml")];
        let (trace, _) = client.run_with_trace(&RunRequest {
            oneharness_config: &files,
            no_config: false,
            ..req(&schema, &cwd)
        });
        assert!(
            trace.command.ends_with(" --config a.toml --config b.toml"),
            "{}",
            trace.command
        );
    }

    #[test]
    fn pyproject_oneharness_floor_matches_min_version() {
        // The wheel's `oneharness-cli` floor (what `pip install llmlint-cli`
        // resolves) and `MIN_VERSION` (what the binary enforces) restate one
        // contract; bumping one without the other is a drift, not a convention.
        let pyproject = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/pyproject.toml"));
        let (major, minor, patch) = MIN_VERSION;
        let expected = format!("\"oneharness-cli>={major}.{minor}.{patch}\"");
        assert!(
            pyproject.contains(&expected),
            "pyproject.toml must depend on {expected} to match oneharness::MIN_VERSION"
        );
    }

    #[test]
    fn docs_name_min_version_as_the_floor() {
        // README.md and src/AGENTS.md each state the floor for a reader who never
        // opens this file, so they restate `MIN_VERSION` as a literal; this
        // pins each restatement to the constant so a bump can't leave a doc
        // naming the old floor as current.
        let (major, minor, patch) = MIN_VERSION;
        let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
        let expected = format!("oneharness ≥ {major}.{minor}.{patch}");
        assert!(
            readme.contains(&expected),
            "README.md must state the floor as `{expected}` to match oneharness::MIN_VERSION"
        );
        let agents = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/AGENTS.md"));
        let expected = format!("**oneharness >= {major}.{minor}.{patch}**");
        assert!(
            agents.contains(&expected),
            "src/AGENTS.md must state the floor as `{expected}` to match oneharness::MIN_VERSION"
        );
    }

    #[test]
    fn docs_name_the_layered_config_floor() {
        // The README and the `oneharness.config` doc comment (hence the generated
        // config schema) tell a user which oneharness layers several files; pin
        // each restatement to the constant so a floor bump can't strand one.
        let (major, minor, patch) = LAYERED_CONFIG_MIN_VERSION;
        let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
        let expected =
            format!("Passing more than one file needs oneharness ≥ {major}.{minor}.{patch}");
        assert!(
            readme.contains(&expected),
            "README.md must state `{expected}`"
        );
        let expected = format!("More than one file needs oneharness >= {major}.{minor}.{patch}");
        assert!(
            crate::io::assets::CONFIG_SCHEMA.contains(&expected),
            "the `oneharness.config` doc comment must state `{expected}`"
        );
    }

    #[test]
    fn check_min_version_errors_when_binary_missing() {
        let client = Client::new(Some("definitely-not-a-real-binary-xyz"));
        assert!(matches!(
            client.check_min_version(),
            Err(Error::OneharnessNotFound(_))
        ));
    }

    /// Parse a report body and run it through the same extraction `run` uses.
    fn verdicts_from(body: &Value) -> Result<BTreeMap<String, RuleVerdict>> {
        let capture = Capture {
            status: fake_status(0),
            stdout: serde_json::to_vec(body).unwrap(),
            stderr: Vec::new(),
        };
        parse_verdicts(&capture, "oneharness default")
    }

    /// A dummy successful exit status (any real process; we only use `.code()`).
    fn fake_status(_code: i32) -> ExitStatus {
        // `ExitStatus` has no public constructor; take a trivially-succeeding
        // command's status. Portable across unix/windows.
        #[cfg(unix)]
        {
            Command::new("true").status().unwrap()
        }
        #[cfg(windows)]
        {
            Command::new("cmd").args(["/C", "exit 0"]).status().unwrap()
        }
    }

    fn ok_result(harness: &str) -> Value {
        json!({
            "harness": harness,
            "status": "ok",
            "exit_code": 0,
            "structured": { "some_rule": { "holds": true } },
            "schema_valid": true,
        })
    }

    fn skipped_result(harness: &str) -> Value {
        json!({
            "harness": harness,
            "status": "skipped",
            "available": false,
            "exit_code": null,
            "structured": null,
            "error": format!("`{harness}` not found on PATH; harness skipped."),
        })
    }

    #[test]
    fn fallback_run_reads_the_ran_winner_not_results_zero() {
        // Issue #146: codex is skipped (results[0]) and claude-code ran. The
        // top-level `fallback.ran` names the winner; its verdict must be used,
        // not the skipped first entry.
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "fallback": { "ran": "claude-code",
                          "fell_through": [{ "harness": "codex", "reason": "not-installed" }] },
            "results": [skipped_result("codex"), ok_result("claude-code")],
        });
        let verdicts = verdicts_from(&body).expect("winner's verdict is used");
        assert!(verdicts.contains_key("some_rule"));
    }

    #[test]
    fn fallback_run_all_failed_reports_the_whole_chain() {
        // Every harness fell through: the error names the chain, not a single
        // skipped harness's "no structured output".
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "fallback": { "ran": null,
                          "fell_through": [{ "harness": "codex", "reason": "not-installed" }] },
            "results": [skipped_result("codex"), skipped_result("claude-code")],
        });
        let err = verdicts_from(&body).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("fallback chain"), "chain-aware message: {msg}");
        assert!(
            msg.contains("codex") && msg.contains("claude-code"),
            "{msg}"
        );
    }

    #[test]
    fn non_fallback_run_still_uses_results_zero() {
        // No `fallback` block: the single result is the verdict, unchanged.
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "results": [ok_result("claude-code")],
        });
        assert!(verdicts_from(&body).unwrap().contains_key("some_rule"));
    }

    #[test]
    fn deferred_tool_is_a_specific_error_not_a_schema_error() {
        // Issue #142: oneharness >= 0.3.21 reports `failure_kind: "tool_deferred"`
        // (status ok, null structured). llmlint must map it to the pointed
        // `ToolDeferred` diagnostic surfacing oneharness's `error`, never the
        // generic no-structured/schema-invalid message.
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "results": [{
                "harness": "claude-code",
                "status": "ok",
                "exit_code": 0,
                "structured": null,
                "schema_valid": null,
                "failure_kind": "tool_deferred",
                "error": "harness claude-code deferred a tool call (`Read`).",
            }],
        });
        let err = verdicts_from(&body).unwrap_err();
        assert!(
            matches!(err, Error::ToolDeferred { .. }),
            "expected ToolDeferred, got {err:?}"
        );
        let msg = err.to_string();
        assert!(msg.contains("deferred a tool call"), "{msg}");
        // oneharness's detail (naming the tool) is carried through.
        assert!(msg.contains("`Read`"), "{msg}");
    }

    #[test]
    fn deferred_tool_without_detail_still_diagnoses() {
        // Even if oneharness omits the `error` detail, the diagnostic stands on
        // its own (a default detail) rather than falling through.
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "results": [{
                "harness": "claude-code",
                "status": "ok",
                "structured": null,
                "failure_kind": "tool_deferred",
            }],
        });
        let err = verdicts_from(&body).unwrap_err();
        assert!(matches!(err, Error::ToolDeferred { .. }), "{err:?}");
    }

    #[test]
    fn fallback_without_ran_name_picks_first_harness_that_answered() {
        // A defensive path: the `ran` name is absent, so the winner is the first
        // entry that produced structured output.
        let body = json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "fallback": { "fell_through": [{ "harness": "codex", "reason": "not-installed" }] },
            "results": [skipped_result("codex"), ok_result("claude-code")],
        });
        assert!(verdicts_from(&body).unwrap().contains_key("some_rule"));
    }

    #[test]
    fn shell_quote_is_bare_when_safe_and_quoted_otherwise() {
        assert_eq!(shell_quote("run"), "run");
        assert_eq!(shell_quote("--harness"), "--harness");
        assert_eq!(shell_quote("/tmp/a.json"), "/tmp/a.json");
        assert_eq!(shell_quote(""), "''");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn render_command_joins_program_and_args() {
        let args: Vec<OsString> = vec!["run".into(), "--system".into(), "hi there".into()];
        let rendered = render_command(Path::new("oneharness"), &args);
        assert_eq!(rendered, "oneharness run --system 'hi there'");
    }

    #[cfg(unix)]
    #[test]
    fn wait_capture_collects_output() {
        let child = Command::new("sh")
            .arg("-c")
            .arg("printf hello; printf oops 1>&2")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let cap = wait_capture(child, Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert!(cap.status.success());
        assert_eq!(cap.stdout, b"hello");
        assert_eq!(cap.stderr, b"oops");
    }

    #[cfg(unix)]
    #[test]
    fn wait_capture_times_out_and_kills() {
        let child = Command::new("sh")
            .arg("-c")
            .arg("sleep 30")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let result = wait_capture(child, Duration::from_millis(200)).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn found_in_paths_sees_the_binary_and_skips_empty_entries() {
        let dir = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) {
            "oneharness.exe"
        } else {
            "oneharness"
        };
        std::fs::write(dir.path().join(name), b"").unwrap();
        // An empty entry (a leading `:` in PATH) must not match, and the real
        // directory must.
        let paths =
            std::env::join_paths([Path::new(""), dir.path(), Path::new("/nonexistent-xyz")])
                .unwrap();
        assert!(found_in_paths(&paths, DEFAULT_BIN));

        let empty = tempfile::tempdir().unwrap();
        let paths = std::env::join_paths([empty.path()]).unwrap();
        assert!(!found_in_paths(&paths, DEFAULT_BIN));
    }

    #[test]
    fn sibling_in_finds_only_a_real_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(sibling_in(dir.path()).is_none());
        let name = if cfg!(windows) {
            "oneharness.exe"
        } else {
            "oneharness"
        };
        std::fs::write(dir.path().join(name), b"").unwrap();
        assert_eq!(sibling_in(dir.path()), Some(dir.path().join(name)));
        // A directory named oneharness is not a binary.
        let dir2 = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir2.path().join(name)).unwrap();
        assert!(sibling_in(dir2.path()).is_none());
    }

    #[test]
    fn a_config_report_must_list_its_files_and_annotate_every_setting() {
        let ok = json!({
            "schema_version": "0.11",
            "config_files": ["/p/oneharness.toml", "environment"],
            "model": {"value": "m", "source": "/p/oneharness.toml"},
            "all": {"value": null, "source": null},
            "env": {},
            "harness": {"codex": {"model": {"value": "x", "source": "default"}, "env": {}}},
        });
        assert_eq!(config_report_problem(&ok), Ok(()));
        // oneharness 0.35.0's domain entries, empty and populated. Only their
        // structure is checked here (a table of declarations, a list of
        // replacements), so the fixture carries structure only: the released
        // binary's fields are exercised end to end through the mock, which the
        // real-oneharness tier holds to that binary.
        let mut with_domains = ok.clone();
        with_domains["domain"] = json!({"value": null, "source": null});
        with_domains["domains"] = json!({});
        with_domains["domain_replacements"] = json!([]);
        assert_eq!(config_report_problem(&with_domains), Ok(()));
        with_domains["domains"] = json!({"alpha": {}, "beta": {}});
        with_domains["domain_replacements"] = json!([{}, {}]);
        assert_eq!(config_report_problem(&with_domains), Ok(()));
        // oneharness 0.38.2's answer settings: plain candidates, a model or null.
        let mut with_answers = ok.clone();
        with_answers["answer_settings"] = json!({"candidates": [
            {"harness": "codex", "model": "gpt", "settings": {"mode": "plan"}},
            {"harness": "claude-code", "model": null, "settings": {}},
        ]});
        assert_eq!(config_report_problem(&with_answers), Ok(()));
        for bad in [
            json!([]),
            json!({}),
            json!({"candidates": [{"harness": "codex", "model": null}]}),
            json!({"candidates": [{"harness": 1, "model": null, "settings": {}}]}),
            json!({"candidates": [{"harness": "codex", "model": 2, "settings": {}}]}),
            json!({"candidates": [{"harness": "codex", "model": null, "settings": []}]}),
        ] {
            with_answers["answer_settings"] = bad.clone();
            let problem = config_report_problem(&with_answers).unwrap_err();
            assert!(problem.contains("`answer_settings`"), "{bad}: {problem}");
        }
        for (bad, why) in [
            (json!(null), "JSON object"),
            (
                json!({"model": {"value": "m", "source": "s"}}),
                "config_files",
            ),
            (json!({"config_files": [1]}), "config_files"),
            (json!({"config_files": [], "model": 42}), "`model`"),
            (
                json!({"config_files": [], "harness": {"codex": {"model": "x"}}}),
                "`harness.codex.model`",
            ),
            (
                json!({"config_files": [], "model": {"value": "m", "source": 7}}),
                "`model.source`",
            ),
            // A known setting of the wrong shape is refused by name, at any depth.
            (
                json!({"config_files": [], "sync": {"hooks": []}}),
                "`sync.hooks`",
            ),
            (json!({"config_files": [], "domains": []}), "`domains`"),
            (
                json!({"config_files": [], "domains": {"alpha": "/r"}}),
                "`domains`",
            ),
            (
                json!({"config_files": [], "domain_replacements": {}}),
                "`domain_replacements`",
            ),
            (
                json!({"config_files": [], "domain_replacements": ["codex"]}),
                "`domain_replacements`",
            ),
        ] {
            let problem = config_report_problem(&bad).unwrap_err();
            assert!(problem.contains(why), "{bad}: {problem}");
        }
    }

    #[test]
    fn an_entry_a_newer_oneharness_adds_is_admitted_whatever_its_shape() {
        // oneharness ships additive fields beside an unchanged report (0.38.2's
        // `answer_settings` kept `schema_version` 0.20), so an entry llmlint
        // does not know is a newer release's, never a reason to refuse the
        // report: a plain one is read as reported, a setting-shaped one as a
        // setting.
        for (key, entry, plain) in [
            ("seals", json!([]), true),
            ("sealed", json!({"alpha": {"root": "/r"}}), true),
            ("report_kind", json!("judge"), true),
            ("retries", json!(3), true),
            (
                "new_flag",
                json!({"value": true, "source": "default"}),
                false,
            ),
            (
                "new_table",
                json!({"a": {"value": 1, "source": null}}),
                false,
            ),
        ] {
            let report =
                json!({"config_files": [], "model": {"value": "m", "source": null}, key: entry});
            assert_eq!(config_report_problem(&report), Ok(()), "{report}");
            assert_eq!(is_plain_entry(key, &entry), plain, "{key}: {entry}");
        }
        // The known entries keep their class whatever they hold.
        assert!(is_plain_entry("domains", &json!({})));
        assert!(is_plain_entry(ANSWER_SETTINGS, &json!({"candidates": []})));
        assert!(!is_plain_entry("model", &json!(42)));
        assert!(!is_plain_entry("config_files", &json!([])));
        assert!(!is_plain_entry("schema_version", &json!("0.20")));
    }
}
