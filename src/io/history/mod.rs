//! This machine's own history of `lint`/`lint-config` runs: its settings, its ids,
//! and the record `llmlint history [ID]` lists and shows.
//!
//! Every run is written as one JSON record — the per-rule verdicts, votes,
//! per-judge breakdown, violations, rationales and run errors, assembled from the
//! pure [`Report`](crate::domain::report) JSON so it can never drift from it — and,
//! beside it, what the questions of [`crate::history`] need. [`store`] owns where
//! both live, and [`local`] answers from them.

pub mod local;
pub(crate) mod registered;
pub mod store;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Map, Value};

use crate::domain::config::{Config, MaxRuns};
use crate::domain::digest::hex;
use crate::domain::labels::Labels;
use crate::domain::report::Report;
use crate::errors::{io_err, Error, Result};
use crate::history::documents::{CommandName, PatchRetention, RunId, Timestamp};
use crate::history::query::RunSelector;
use crate::io::configfs::{self, SourceKey};

use self::store::Store;

/// The resolved, effective results-logging settings for a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Whether to write a record for this run at all.
    pub enabled: bool,
    /// Where records live. `None` when no directory could be determined (none
    /// set, and no home/data dir) — logging then no-ops even if `enabled`.
    pub dir: Option<PathBuf>,
    /// How many of its most recent runs each repository keeps.
    pub max_runs: MaxRuns,
    /// Whether the text of a judged diff is kept.
    pub diffs: PatchRetention,
}

/// Whether a run was itself told to record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingRequest {
    /// `--history` was given.
    ByFlag,
    None,
}

/// Resolve the effective results-logging settings from `config`, into which the
/// `LLMLINT_*` variables and then the flags were folded, so the flag wins over
/// the environment and the environment over the config. The legacy
/// `LLMLINT_NO_HISTORY=1` is honored only when neither `LLMLINT_HISTORY_ENABLED`
/// nor a `request` of the run's own says otherwise.
pub fn resolve(config: &Config, request: RecordingRequest) -> Settings {
    let legacy_off = request == RecordingRequest::None
        && env_flag("LLMLINT_NO_HISTORY")
        && std::env::var_os("LLMLINT_HISTORY_ENABLED").is_none();
    Settings {
        enabled: config.history_enabled() && !legacy_off,
        dir: directory(config),
        max_runs: config.history_max_runs(),
        diffs: config.history_diffs(),
    }
}

/// Where records live: the `history.dir` in force, else the platform default.
pub fn directory(config: &Config) -> Option<PathBuf> {
    set_or_default(config.history.dir.as_deref())
}

fn set_or_default(dir: Option<&str>) -> Option<PathBuf> {
    dir.filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(default_data_dir)
}

/// Where this machine's records live, whatever folder is asked from: the environment's
/// directory, else the user-level config's, which is then the one config read, else the
/// platform default.
pub fn machine_directory() -> Result<Option<PathBuf>> {
    if let Some(dir) = non_empty_var("LLMLINT_HISTORY_DIR") {
        return Ok(Some(PathBuf::from(dir)));
    }
    Ok(set_or_default(
        configfs::user_level_history_dir()?.as_deref(),
    ))
}

/// [`directory`] for a command that reads no other setting, so that no other
/// variable's mistake can keep past runs from being read.
pub fn directory_over(config: &Config) -> Option<PathBuf> {
    non_empty_var("LLMLINT_HISTORY_DIR")
        .map(PathBuf::from)
        .or_else(|| directory(config))
}

/// The platform per-user data directory for llmlint run history, or `None` when
/// no home/data directory can be determined. Mirrors the plugin cache-dir logic
/// (see [`crate::io::plugins`]) but targets the *data* dir — run history is
/// generated data, not configuration.
fn default_data_dir() -> Option<PathBuf> {
    if let Some(x) = non_empty_var("XDG_DATA_HOME") {
        return Some(PathBuf::from(x).join("llmlint").join("history"));
    }
    #[cfg(windows)]
    if let Some(a) = non_empty_var("LOCALAPPDATA") {
        return Some(
            PathBuf::from(a)
                .join("llmlint")
                .join("data")
                .join("history"),
        );
    }
    if let Some(h) = non_empty_var("HOME") {
        return Some(
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("llmlint")
                .join("history"),
        );
    }
    None
}

fn non_empty_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
}

/// A new run's id: a compact UTC stamp, the nanoseconds into that second, and 96
/// random bits, e.g. `20260704T153000Z-0001a2b3-5f0c…`. The time in front makes
/// ids sort chronologically as strings; the random end keeps two machines from
/// giving one id to two runs.
pub fn generate_id(now: SystemTime) -> Result<RunId> {
    let (secs, nanos) = epoch_parts(now);
    let (y, mo, d, h, mi, s) = civil(secs);
    let mut random = [0u8; 12];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| Error::Io("the system gave no random bytes for a run id".to_string()))?;
    RunId::try_from(format!(
        "{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z-{nanos:08x}-{}",
        hex(&random)
    ))
    .map_err(Error::History)
}

/// A human/machine-readable RFC 3339 UTC timestamp for the record body, e.g.
/// `2026-07-04T15:30:00Z`.
pub fn format_timestamp(now: SystemTime) -> String {
    let (secs, _) = epoch_parts(now);
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Seconds and nanoseconds since the Unix epoch. A clock before 1970 (or read
/// error) clamps to 0 rather than panicking — an id/timestamp is best-effort
/// metadata, never worth failing a run over.
fn epoch_parts(now: SystemTime) -> (i64, u32) {
    match now.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(_) => (0, 0),
    }
}

/// Break epoch seconds into UTC `(year, month, day, hour, minute, second)` with
/// no calendar dependency (Howard Hinnant's `civil_from_days`).
fn civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32, h as u32, mi as u32, s as u32)
}

/// The history record's schema version. A record with no `schema_version` key is
/// version 1. Version 2 adds the plan batch parts' `diff_part` and
/// `content_part`, and is stamped only on a record that carries one (see
/// `tests/fixtures/history_record/README.md`); a reader treats a missing key as
/// 1 ([`Record::schema_version`]).
pub const RECORD_SCHEMA_VERSION: u64 = 2;

/// Assemble the full run record: the run metadata followed by the pure report
/// JSON (`summary`/`rules`/`errors`), so the persisted record carries every field
/// the report exposes and can never drift from it. `config_files` is the ordered
/// source list (files + plugin URLs) that produced the run. `labels` are the
/// caller-supplied run labels: written as a top-level `labels` object (keys
/// sorted) only when there is at least one, so an unlabelled record keeps its
/// previous shape and a reader treats absence as `{}`.
// Each argument is one field of the persisted record (or the report it embeds),
// so the signature mirrors the record's shape; a struct used only to call this
// would restate those fields, not clarify them.
#[allow(clippy::too_many_arguments)]
pub fn build_record(
    id: &RunId,
    timestamp: &Timestamp,
    command: &CommandName,
    cwd: &Path,
    exit_code: i32,
    config_files: &[SourceKey],
    labels: &Labels,
    report: &Report,
) -> Value {
    let report_json = report.to_json();
    let mut obj = Map::new();
    if report.plan.as_ref().is_some_and(|p| p.has_file_parts()) {
        obj.insert("schema_version".into(), json!(RECORD_SCHEMA_VERSION));
    }
    obj.insert("id".into(), json!(id));
    obj.insert("timestamp".into(), json!(timestamp));
    obj.insert("llmlint_version".into(), json!(env!("CARGO_PKG_VERSION")));
    obj.insert("command".into(), json!(command));
    obj.insert("cwd".into(), json!(cwd.display().to_string()));
    obj.insert("exit_code".into(), json!(exit_code));
    obj.insert("config_files".into(), json!(config_files));
    if !labels.is_empty() {
        obj.insert("labels".into(), json!(labels));
    }
    // Fold in the report's own top-level keys (summary, rules, errors) in order.
    if let Value::Object(report_map) = report_json {
        for (k, v) in report_map {
            obj.insert(k, v);
        }
    }
    Value::Object(obj)
}

/// A stored run record: its id, file path, and parsed JSON body.
#[derive(Debug, Clone)]
pub struct Record {
    pub id: RunId,
    pub path: PathBuf,
    pub value: Value,
}

impl Record {
    /// The record's schema version: its `schema_version`, or 1 for a record that
    /// has none (every record before version 2, and every version-2-era record
    /// with no split file). A stored record is external input, so a key holding
    /// anything but a whole non-negative number is `None`, never read as 1.
    pub fn schema_version(&self) -> Option<u64> {
        match self.value.get("schema_version") {
            None => Some(1),
            Some(v) => v.as_u64(),
        }
    }

    /// The run's caller-supplied labels; an unlabelled record (no `labels` key)
    /// reads as none. A stored record is external input, so each pair is held to
    /// the label grammar again ([`Labels::from_stored`]) and a non-string or
    /// ungrammatical one is skipped rather than trusted.
    pub fn labels(&self) -> Labels {
        self.value
            .get("labels")
            .and_then(Value::as_object)
            .map(|m| {
                Labels::from_stored(
                    m.iter()
                        .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))),
                )
            })
            .unwrap_or_default()
    }
}

/// Every record under `dir`, newest first (ids are time-sortable), read as it is
/// reached. A file that is no record is passed over rather than failing the
/// listing. An absent directory holds none.
pub fn all(dir: &Path) -> Result<impl Iterator<Item = Record>> {
    let mut files: Vec<(RunId, PathBuf)> = Store::open(dir)?.records()?.into_iter().collect();
    files.reverse();
    Ok(files.into_iter().filter_map(|(id, path)| {
        let text = std::fs::read_to_string(&path).ok()?;
        let value = serde_json::from_str(&text).ok()?;
        Some(Record { id, path, value })
    }))
}

/// Load one record. An unknown id (or an empty history for `latest`) is a clear
/// [`Error::History`].
pub fn load(dir: &Path, id: &RunSelector) -> Result<Record> {
    let id = match id {
        RunSelector::Id(id) => id,
        RunSelector::Latest => {
            return all(dir)?.next().ok_or_else(|| {
                Error::History(format!("no runs recorded yet in {}", dir.display()))
            })
        }
    };
    let path = Store::open(dir)?
        .record_path(id)
        .ok_or_else(|| no_run(dir, id.as_str()))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| io_err(format!("reading history record {}", path.display()), e))?;
    let value = serde_json::from_str(&text)
        .map_err(|e| Error::History(format!("run {}: corrupt record: {e}", id.as_str())))?;
    Ok(Record {
        id: id.clone(),
        path,
        value,
    })
}

/// That the history in `dir` has no run called `asked`.
pub fn no_run(dir: &Path, asked: &str) -> Error {
    Error::History(format!(
        "no run with id {asked:?} in {} (run `llmlint history` to list recorded runs)",
        dir.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    /// Leave `record` where an llmlint before [`store`] does.
    fn older_llmlint_writes(dir: &Path, id: &str, record: &Value) -> PathBuf {
        let path = dir.join(format!("{id}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(record).unwrap() + "\n").unwrap();
        path
    }

    fn held<T: TryFrom<String, Error = String>>(text: &str) -> T {
        T::try_from(text.to_string()).unwrap()
    }

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn timestamp_and_id_are_utc_and_sortable() {
        let id = |now| generate_id(now).unwrap().as_str().to_string();
        assert_eq!(format_timestamp(at(0)), "1970-01-01T00:00:00Z");
        assert!(id(at(0)).starts_with("19700101T000000Z-"));
        assert_eq!(format_timestamp(at(1_700_000_000)), "2023-11-14T22:13:20Z");
        assert!(id(at(1_700_000_000)).starts_with("20231114T221320Z-"));
        assert!(id(at(0)) < id(at(1_700_000_000)));
        // Within one second too, by its nanoseconds.
        let in_second = |nanos| id(SystemTime::UNIX_EPOCH + Duration::new(10, nanos));
        assert!(in_second(100_000) < in_second(200_000));
    }

    /// The persisted record, pinned byte for byte (see
    /// `tests/fixtures/history_record/README.md`). The unlabelled golden is the
    /// shape every record had before run labels existed; the labelled one adds only
    /// the top-level `labels` object after `config_files`.
    const GOLDEN_UNLABELLED: &str =
        include_str!("../../../tests/fixtures/history_record/unlabelled.json");
    const GOLDEN_LABELLED: &str =
        include_str!("../../../tests/fixtures/history_record/labelled.json");
    const GOLDEN_SPLIT: &str = include_str!("../../../tests/fixtures/history_record/split.json");
    const GOLDEN_SPLIT_CONTENT: &str =
        include_str!("../../../tests/fixtures/history_record/split-content.json");

    /// Render a record exactly as it is written, with the build's
    /// own version swapped for a placeholder so a release bump doesn't churn the
    /// golden.
    fn persisted(labels: &Labels) -> String {
        use crate::domain::verdict::{Outcome, RuleOutcome};
        let report = Report::new(
            vec![RuleOutcome {
                name: "r".into(),
                rationale: None,
                outcome: Outcome::Pass,
                votes_total: 1,
                votes_hold: 1,
                judges: vec![],
                violations: vec![],
            }],
            vec![],
        );
        let mut rec = build_record(
            &held("20260704T153000Z-1a2b3"),
            &held("2026-07-04T15:30:00Z"),
            &held("lint"),
            Path::new("/proj"),
            0,
            &[SourceKey::local(Path::new("llmlint.yml"))],
            labels,
            &report,
        );
        rec["llmlint_version"] = json!("<version>");
        let mut body = serde_json::to_string_pretty(&rec).unwrap();
        body.push('\n');
        body
    }

    #[test]
    fn persisted_record_matches_the_goldens() {
        assert_eq!(persisted(&Labels::default()), GOLDEN_UNLABELLED);
        let labels =
            crate::domain::labels::resolve(None, &["turn=3".into(), "session=abc".into()]).unwrap();
        assert_eq!(persisted(&labels), GOLDEN_LABELLED);
    }

    /// A failing run whose one batch was split: `big.md`'s diff in two parts,
    /// then `small.md` whole — the version-2 record shape.
    fn split_report() -> Report {
        split_report_of(|index| (Some(crate::domain::template::PartOf { index, of: 2 }), None))
    }

    /// [`split_report`] with `big.md`'s content judged in two parts of its
    /// lines instead of its diff.
    fn content_split_report() -> Report {
        split_report_of(|index| {
            let lines = [(1, 120), (121, 170)][index - 1];
            (
                None,
                Some(crate::domain::template::LinesPart {
                    index,
                    of: 2,
                    start_line: lines.0,
                    end_line: lines.1,
                }),
            )
        })
    }

    /// A split report whose two `big.md` parts carry what `parts` gives the
    /// 1-based part index.
    fn split_report_of(
        parts: impl Fn(
            usize,
        ) -> (
            Option<crate::domain::template::PartOf>,
            Option<crate::domain::template::LinesPart>,
        ),
    ) -> Report {
        use crate::domain::plan::{AgentPlan, BatchPart, BatchPlan, JudgePlan, PlanExplanation};
        use crate::domain::verdict::{Outcome, RuleOutcome};
        let part = |files: &[&str], chars, index: Option<usize>| {
            let (diff_part, content_part) = index.map_or((None, None), &parts);
            BatchPart {
                rules: vec!["r".into()],
                files: files.iter().map(|f| f.to_string()).collect(),
                prompt_chars: chars,
                diff_part,
                content_part,
            }
        };
        let plan = PlanExplanation {
            agents: vec![AgentPlan {
                agent: "default".into(),
                batch_size: 20,
                model: None,
                harness: None,
                judges: vec![JudgePlan {
                    judge_index: 1,
                    batches: vec![BatchPlan {
                        id: 1,
                        rules: vec!["r".into()],
                        files: vec!["big.md".into(), "small.md".into()],
                        excluded_files: vec![],
                        reused_files: vec![],
                        parts: vec![
                            part(&["big.md"], 990, Some(1)),
                            part(&["big.md"], 410, Some(2)),
                            part(&["small.md"], 120, None),
                        ],
                        oversized_files: vec![],
                    }],
                }],
            }],
            linted_files: vec!["big.md".into(), "small.md".into()],
            max_prompt_chars: Some(1000),
            ..Default::default()
        };
        Report::new(
            vec![RuleOutcome {
                name: "r".into(),
                rationale: None,
                outcome: Outcome::Fail,
                votes_total: 1,
                votes_hold: 0,
                judges: vec![],
                violations: vec![],
            }],
            vec![],
        )
        .with_plan(plan)
    }

    #[test]
    fn a_split_record_is_schema_version_2_and_its_diff_parts_round_trip() {
        let dir = tempdir().unwrap();
        let id = "20260704T153000Z-1a2b3";
        let mut rec = build_record(
            &held(id),
            &held("2026-07-04T15:30:00Z"),
            &held("lint"),
            Path::new("/proj"),
            1,
            &[SourceKey::local(Path::new("llmlint.yml"))],
            &Labels::default(),
            &split_report(),
        );
        rec["llmlint_version"] = json!("<version>");
        let path = older_llmlint_writes(dir.path(), id, &rec);
        // Written byte for byte as the golden pins it.
        assert_eq!(std::fs::read_to_string(path).unwrap(), GOLDEN_SPLIT);

        // Read back: the version, each diff part, and no part on the whole file.
        let back = load(dir.path(), &id.parse().unwrap()).unwrap();
        assert_eq!(back.schema_version(), Some(RECORD_SCHEMA_VERSION));
        assert_eq!(back.schema_version(), Some(2));
        let parts = back.value["plan"]["agents"][0]["judges"][0]["batches"][0]["parts"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(parts[0]["diff_part"], json!({"index": 1, "of": 2}));
        assert_eq!(parts[1]["diff_part"], json!({"index": 2, "of": 2}));
        assert_eq!(parts[1]["files"], json!(["big.md"]));
        assert!(parts[2].get("diff_part").is_none(), "{:#}", parts[2]);
        assert_eq!(back.value, rec);
    }

    #[test]
    fn a_content_split_record_is_schema_version_2_and_its_line_parts_round_trip() {
        let dir = tempdir().unwrap();
        let id = "20260704T153000Z-1a2b3";
        let mut rec = build_record(
            &held(id),
            &held("2026-07-04T15:30:00Z"),
            &held("lint"),
            Path::new("/proj"),
            1,
            &[SourceKey::local(Path::new("llmlint.yml"))],
            &Labels::default(),
            &content_split_report(),
        );
        rec["llmlint_version"] = json!("<version>");
        let path = older_llmlint_writes(dir.path(), id, &rec);
        assert_eq!(std::fs::read_to_string(path).unwrap(), GOLDEN_SPLIT_CONTENT);
        let back = load(dir.path(), &id.parse().unwrap()).unwrap();
        assert_eq!(back.schema_version(), Some(2));
        let parts = back.value["plan"]["agents"][0]["judges"][0]["batches"][0]["parts"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(
            parts[1]["content_part"],
            json!({"index": 2, "of": 2, "start_line": 121, "end_line": 170})
        );
        assert!(parts[0].get("diff_part").is_none(), "{:#}", parts[0]);
        assert!(parts[2].get("content_part").is_none(), "{:#}", parts[2]);
        assert_eq!(back.value, rec);
    }

    #[test]
    fn a_record_with_no_split_stays_version_1_and_old_records_still_read() {
        // A plan with parts but none of a diff: no version stamp, no diff_part.
        let mut report = split_report();
        for part in &mut report.plan.as_mut().unwrap().agents[0].judges[0].batches[0].parts {
            part.diff_part = None;
            part.content_part = None;
        }
        let rec = build_record(
            &held("id"),
            &held("2026-07-04T15:30:00Z"),
            &held("lint"),
            Path::new("/proj"),
            1,
            &[],
            &Labels::default(),
            &report,
        );
        assert!(rec.get("schema_version").is_none());
        assert!(!rec.to_string().contains("diff_part"));
        assert!(!rec.to_string().contains("content_part"));

        // Records written before version 2 (the v1 goldens) load and read as 1.
        let dir = tempdir().unwrap();
        for (id, golden) in [
            ("20260101T000000Z-00001", GOLDEN_UNLABELLED),
            ("20260102T000000Z-00002", GOLDEN_LABELLED),
        ] {
            std::fs::write(dir.path().join(format!("{id}.json")), golden).unwrap();
            let record = load(dir.path(), &id.parse().unwrap()).unwrap();
            assert_eq!(record.schema_version(), Some(1));
            assert_eq!(record.value["rules"][0]["name"], "r");
        }
        assert_eq!(all(dir.path()).unwrap().count(), 2);

        // A malformed version is not mistaken for version 1.
        for bad in [json!("2"), json!(-1), json!(2.5), Value::Null] {
            let record = Record {
                id: held("id"),
                path: PathBuf::from("id.json"),
                value: json!({ "schema_version": bad }),
            };
            assert_eq!(record.schema_version(), None, "{bad}");
        }
    }

    #[test]
    fn build_record_carries_metadata_and_report_fields() {
        use crate::domain::verdict::{Outcome, RuleOutcome};
        let report = Report::new(
            vec![RuleOutcome {
                name: "r".into(),
                rationale: None,
                outcome: Outcome::Pass,
                votes_total: 1,
                votes_hold: 1,
                judges: vec![],
                violations: vec![],
            }],
            vec![],
        );
        let rec = build_record(
            &held("id1"),
            &held("2026-07-04T00:00:00Z"),
            &held("lint"),
            Path::new("/proj"),
            0,
            &[SourceKey::local(Path::new("llmlint.yml"))],
            &Labels::default(),
            &report,
        );
        assert_eq!(rec["id"], "id1");
        assert_eq!(rec["command"], "lint");
        assert_eq!(rec["cwd"], "/proj");
        assert_eq!(rec["exit_code"], 0);
        assert_eq!(rec["config_files"][0], "llmlint.yml");
        // The report's own keys are folded in.
        assert_eq!(rec["summary"]["passed"], 1);
        assert_eq!(rec["rules"][0]["name"], "r");
        assert!(rec["errors"].as_array().unwrap().is_empty());
        // An unlabelled run writes no `labels` key at all.
        assert!(rec.get("labels").is_none());

        // A labelled run writes them as a sorted object, read back by `labels()`.
        let labels =
            crate::domain::labels::resolve(None, &["turn=1".into(), "session=abc".into()]).unwrap();
        let rec = build_record(
            &held("id2"),
            &held("2026-07-04T00:00:00Z"),
            &held("lint"),
            Path::new("/proj"),
            0,
            &[],
            &labels,
            &report,
        );
        let text = serde_json::to_string(&rec["labels"]).unwrap();
        assert_eq!(text, r#"{"session":"abc","turn":"1"}"#);
        let record = Record {
            id: held("id2"),
            path: PathBuf::from("id2.json"),
            value: rec,
        };
        assert_eq!(record.labels(), labels);
    }

    #[test]
    fn resolve_reads_the_layered_config_and_the_older_off_switch() {
        // The older switch is this process's own environment, restored after.
        let before = std::env::var_os("LLMLINT_NO_HISTORY");
        std::env::remove_var("LLMLINT_NO_HISTORY");
        let mut config = Config::default();
        let settings = resolve(&config, RecordingRequest::None);
        assert!(settings.enabled);
        assert_eq!(settings.max_runs, MaxRuns::Unlimited);
        assert_eq!(settings.diffs, PatchRetention::Kept);

        config.history = crate::domain::config::HistoryCfg {
            discovery: None,
            enabled: None,
            max_runs: Some("3".parse().unwrap()),
            diffs: Some(PatchRetention::NotKept),
            dir: Some("/srv/example/history".into()),
        };
        std::env::set_var("LLMLINT_NO_HISTORY", "1");
        let settings = resolve(&config, RecordingRequest::None);
        assert!(!settings.enabled);
        assert_eq!(settings.dir, Some(PathBuf::from("/srv/example/history")));
        assert_eq!(settings.max_runs, "3".parse().unwrap());
        assert_eq!(settings.diffs, PatchRetention::NotKept);
        // A `--history` flag is above it.
        assert!(resolve(&config, RecordingRequest::ByFlag).enabled);
        match before {
            Some(value) => std::env::set_var("LLMLINT_NO_HISTORY", value),
            None => std::env::remove_var("LLMLINT_NO_HISTORY"),
        }
    }

    #[test]
    fn latest_of_empty_and_corrupt_records_error() {
        let dir = tempdir().unwrap();
        // `latest` with nothing recorded is a clear error, not a panic.
        assert!(load(dir.path(), &RunSelector::Latest).is_err());
        // A file that exists but isn't valid JSON errors when loaded by exact id.
        std::fs::write(dir.path().join("bad.json"), "{ not json").unwrap();
        assert!(load(dir.path(), &"bad".parse().unwrap()).is_err());
    }

    #[test]
    fn all_of_a_missing_dir_is_empty() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("nope");
        assert!(all(&missing).unwrap().next().is_none());
    }

    #[test]
    fn non_json_files_are_skipped() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "hi").unwrap();
        std::fs::write(dir.path().join("bad.json"), "{ not json").unwrap();
        older_llmlint_writes(dir.path(), "20260101T000000Z-00001", &json!({"id": "x"}));
        // The text file and the unparseable json are both skipped; the valid one
        // remains.
        let listed: Vec<Record> = all(dir.path()).unwrap().collect();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id.as_str(), "20260101T000000Z-00001");
    }
}
