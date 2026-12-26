//! The judge that decides what a case expects of rules' rationales: what one
//! says (`rationale`), and which place a passing rule's is about (`at`). One
//! oneharness run per case, all of those expectations together, called as
//! llmlint and skilltest call their judges (read-only, a JSON Schema for the
//! structured answer, the prompt's instructions by file).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::documents::{Place, Side};
use crate::error::{Error, Program, Result};
use crate::names::{ExpectationId, ExpectationText, NonBlank, RuleName};
use crate::process;
use crate::settings::JudgeSettings;

/// One expectation about a rule's rationale, with that rationale.
#[derive(Debug, Clone)]
pub struct Item {
    /// Its id in the judge's answer (`e1`, `e2`, ...).
    pub id: ExpectationId,
    /// The rule.
    pub rule: RuleName,
    /// What llmlint's judge said about the rule, verbatim.
    pub rationale: NonBlank,
    /// What is asked of the rationale.
    pub question: Question,
}

/// What a case asks of a rationale.
#[derive(Debug, Clone)]
pub enum Question {
    /// Whether it says this.
    Says(ExpectationText),
    /// Whether it is about what stands at this place in the change.
    About(Place),
}

/// The judge's answer for one expectation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Whether the rationale answers the question as the case expects.
    pub met: bool,
    /// Why, in the judge's words.
    pub reason: NonBlank,
}

const SYSTEM: &str = "You check what an LLM-as-judge linter said. For each numbered item you \
are given one lint rule, the rationale the linter's judge gave for its verdict on that rule, \
and either an expectation or a place. An expectation is what a rule author wants the rationale \
to say: it is met when the rationale says so in substance; wording may differ. A place is a \
range of a file in the change that was linted, with the text that stands there: it is met when \
what the rationale talks about is, or includes, what stands there, and not when the rationale \
is about something else or too general to be about any one place. Judge each item on its own, \
from what the item gives alone. \
Answer every item with a one-sentence `reason` first, then `met` (true or false).";

/// The JSON Schema of the judge's structured answer for `items`.
pub fn answer_schema(items: &[Item]) -> Value {
    // Each item's schema is generated from `RawAnswer`, the type its answer
    // is read into, so what the judge is asked for and what is read agree.
    let mut answer = serde_json::to_value(schemars::schema_for!(RawAnswer))
        .expect("a generated schema serializes");
    if let Value::Object(fields) = &mut answer {
        fields.remove("$schema");
        fields.remove("title");
    }
    let mut properties = Map::new();
    for item in items {
        properties.insert(item.id.to_string(), answer.clone());
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": items.iter().map(|i| i.id.to_string()).collect::<Vec<_>>(),
        "additionalProperties": false
    })
}

/// The prompt listing every item.
pub fn prompt(items: &[Item]) -> String {
    let mut out = String::from("Decide each item.\n");
    for item in items {
        out.push_str(&format!(
            "\n## {}\nRule: {}\nRationale:\n{}\n",
            item.id, item.rule, item.rationale
        ));
        out.push_str(&match &item.question {
            Question::Says(expectation) => format!("Expectation:\n{expectation}\n"),
            Question::About(place) => format!(
                "Place: {}\nWhat stands there:\n{}\n",
                described(place),
                place.text
            ),
        });
    }
    out
}

/// `src/a.rs, line 48, characters 14 to 27`, saying so for removed lines.
fn described(place: &Place) -> String {
    let (start, end) = (&place.start, &place.end);
    let range = match (start.column, end.column) {
        (Some(from), Some(to)) if start.line == end.line => {
            format!("line {}, characters {from} to {to}", start.line)
        }
        (Some(from), Some(to)) => format!(
            "line {}, character {from} to line {}, character {to}",
            start.line, end.line
        ),
        _ if start.line == end.line => format!("line {}", start.line),
        _ => format!("lines {} to {}", start.line, end.line),
    };
    let removed = match place.side {
        Side::After => "",
        Side::Before => " (before the change, which removed it)",
    };
    format!("{}, {range}{removed}", place.path)
}

fn temp_file(contents: &str, suffix: &str) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::Builder::new()
        .prefix("llmlint-test-judge-")
        .suffix(suffix)
        .tempfile()
        .map_err(|e| Error::io(crate::error::IoAction::Create, std::env::temp_dir(), e))?;
    file.write_all(contents.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| Error::io(crate::error::IoAction::Write, file.path(), e))?;
    Ok(file)
}

/// Decide `items` in one judge call through the oneharness `bin`, run from
/// `cwd`. `Ok(Err(..))` is this case's judge failing, which errors the case
/// alone.
pub fn decide(
    settings: &JudgeSettings,
    bin: &NonBlank,
    cwd: &Path,
    items: &[Item],
) -> Result<std::result::Result<BTreeMap<ExpectationId, Answer>, String>> {
    let schema = temp_file(&answer_schema(items).to_string(), ".json")?;
    let system = temp_file(SYSTEM, ".md")?;
    let args = command(settings, cwd, items, schema.path(), system.path());
    let out = process::run(Program::Oneharness, bin, &args, cwd, &[])?;
    Ok(read_answer(&out, items))
}

/// oneharness's `--format json` report, as far as the judge reads it. The
/// test `real_oneharness` reconciles it with the released oneharness at the
/// version `llmlint-test/oneharness-version` pins.
#[derive(Debug, Deserialize)]
struct HarnessReport {
    results: Vec<HarnessResult>,
    #[serde(default)]
    fallback: Option<Fallback>,
}

#[derive(Debug, Deserialize)]
struct Fallback {
    #[serde(default)]
    ran: Option<NonBlank>,
}

#[derive(Debug, Deserialize)]
struct HarnessResult {
    harness: NonBlank,
    status: RunStatus,
    #[serde(default)]
    structured: Option<Value>,
    #[serde(default)]
    schema_valid: Option<bool>,
    #[serde(default)]
    error: Option<String>,
}

/// A harness run's status: only `ok` carries an answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RunStatus {
    Ok,
    #[serde(untagged)]
    Other(String),
}
/// The `oneharness` arguments of one judge call: its answer schema and system
/// prompt are read from `schema` and `system`.
fn command(
    settings: &JudgeSettings,
    cwd: &Path,
    items: &[Item],
    schema: &Path,
    system: &Path,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "run".into(),
        "--system-file".into(),
        system.display().to_string(),
        "--prompt".into(),
        prompt(items),
        "--schema".into(),
        schema.display().to_string(),
        "--cwd".into(),
        cwd.display().to_string(),
        "--timeout".into(),
        settings.timeout_secs.to_string(),
        "--mode".into(),
        "read-only".into(),
        "--require-available".into(),
        "--format".into(),
        "json".into(),
        "--compact".into(),
    ];
    if let Some(harness) = &settings.harness {
        args.push("--harness".into());
        args.push(harness.to_string());
    }
    if let Some(model) = &settings.model {
        args.push("--model".into());
        args.push(model.to_string());
    }
    args
}

/// One item's answer: the judge's schema for it is generated from this type.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawAnswer {
    /// Why, in one sentence, written before the verdict.
    reason: NonBlank,
    /// Whether the item's expectation is met, or its rationale is about its
    /// place.
    met: bool,
}

impl HarnessResult {
    fn describe(&self) -> String {
        let status = match &self.status {
            RunStatus::Ok => "ok",
            RunStatus::Other(status) => status,
        };
        format!(
            "{} ({status}: {})",
            self.harness,
            self.error.as_deref().unwrap_or("no answer")
        )
    }
}

/// The structured answer of the harness that ran: in a fallback run the one
/// `fallback.ran` names, else the run's only result. It counts only from a
/// run that exited 0 with that harness `ok` and its answer schema-valid.
fn read_answer(
    out: &process::Output,
    items: &[Item],
) -> std::result::Result<BTreeMap<ExpectationId, Answer>, String> {
    let report: HarnessReport = serde_json::from_str(&out.stdout).map_err(|e| {
        format!(
            "the judge's oneharness output is not its JSON report ({e}); exit {:?}; stderr: {}",
            out.code,
            out.stderr.trim()
        )
    })?;
    let every = || {
        report
            .results
            .iter()
            .map(HarnessResult::describe)
            .collect::<Vec<_>>()
            .join("; ")
    };
    let winner = match &report.fallback {
        Some(fallback) => fallback
            .ran
            .as_deref()
            .and_then(|ran| report.results.iter().find(|r| &*r.harness == ran)),
        None if report.results.len() == 1 => report.results.first(),
        None => None,
    };
    let Some(winner) = winner else {
        return Err(format!("the judge gave no answer: {}", every()));
    };
    if out.code != Some(0) || winner.status != RunStatus::Ok || winner.schema_valid == Some(false) {
        return Err(format!(
            "the judge's oneharness run did not complete (exit {:?}): {}; stderr: {}",
            out.code,
            winner.describe(),
            out.stderr.trim()
        ));
    }
    let structured = winner
        .structured
        .clone()
        .ok_or_else(|| format!("the judge's run reported no answer: {}", winner.describe()))?;
    let structured: BTreeMap<String, RawAnswer> = serde_json::from_value(structured)
        .map_err(|e| format!("the judge's answer does not match its schema: {e}"))?;
    // The answer schema closes its key set (`additionalProperties: false`);
    // that is held here too, whatever the harness reported of its validation.
    let asked: std::collections::BTreeSet<&str> = items.iter().map(|i| &*i.id).collect();
    let extra: Vec<&str> = structured
        .keys()
        .map(String::as_str)
        .filter(|id| !asked.contains(id))
        .collect();
    if !extra.is_empty() {
        return Err(format!(
            "the judge's answer has items it was not asked about ({}); it was asked about {}",
            extra.join(", "),
            asked.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let mut answers = BTreeMap::new();
    for item in items {
        let Some(entry) = structured.get(&*item.id) else {
            return Err(format!(
                "the judge's answer has no `met` and `reason` for {} (rule {})",
                item.id, item.rule
            ));
        };
        answers.insert(
            item.id.clone(),
            Answer {
                met: entry.met,
                reason: entry.reason.clone(),
            },
        );
    }
    Ok(answers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> Item {
        Item {
            id: ExpectationId::try_from(id).unwrap(),
            rule: RuleName::try_from("r").unwrap(),
            rationale: NonBlank::try_from("why").unwrap(),
            question: Question::Says(ExpectationText::try_from("says why").unwrap()),
        }
    }

    fn out(stdout: &str) -> process::Output {
        process::Output {
            code: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    #[test]
    fn the_answer_of_the_harness_a_fallback_ran_is_read() {
        let report = r#"{"results": [
            {"harness": "codex", "status": "skipped", "structured": null},
            {"harness": "claude-code", "status": "ok",
             "structured": {"e1": {"reason": "it does", "met": true}}}],
            "fallback": {"ran": "claude-code"}}"#;
        let answers = read_answer(&out(report), &[item("e1")]).unwrap();
        assert_eq!(
            answers["e1"],
            Answer {
                met: true,
                reason: NonBlank::try_from("it does").unwrap()
            }
        );
    }

    #[test]
    fn a_missing_or_malformed_answer_is_named() {
        let err = read_answer(&out("nope"), &[item("e1")]).unwrap_err();
        assert!(err.contains("not its JSON report"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "error", "error": "boom",
            "structured": null}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("h (error: boom)"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "ok",
            "structured": {"e1": {"holds": true}}}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("does not match its schema"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "ok", "structured": {}}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("no `met` and `reason` for e1"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "ok", "schema_valid": true,
            "structured": {"e1": {"reason": "ok", "met": true},
                           "e9": {"reason": "ok", "met": false}}}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("not asked about (e9)"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "ok",
            "structured": {"e1": {"reason": " ", "met": true}}}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("does not match its schema"), "{err}");
    }

    #[test]
    fn an_answer_counts_only_from_a_run_that_completed() {
        let answered = r#"{"results": [{"harness": "h", "status": "ok",
            "structured": {"e1": {"reason": "r", "met": true}}}]}"#;
        let failed = process::Output {
            code: Some(1),
            stdout: answered.into(),
            stderr: "boom".into(),
        };
        let err = read_answer(&failed, &[item("e1")]).unwrap_err();
        assert!(err.contains("did not complete (exit Some(1))"), "{err}");
        let invalid = r#"{"results": [{"harness": "h", "status": "ok", "schema_valid": false,
            "structured": {"e1": {"reason": "r", "met": true}}}]}"#;
        let err = read_answer(&out(invalid), &[item("e1")]).unwrap_err();
        assert!(err.contains("did not complete"), "{err}");
        let unnamed = r#"{"results": [{"harness": "h", "status": "ok",
            "structured": {"e1": {"reason": "r", "met": true}}}], "fallback": {"ran": null}}"#;
        let err = read_answer(&out(unnamed), &[item("e1")]).unwrap_err();
        assert!(err.contains("gave no answer: h (ok: no answer)"), "{err}");
    }

    #[test]
    fn the_schema_and_prompt_carry_every_item() {
        let items = [item("e1"), item("e2")];
        let schema = answer_schema(&items);
        assert_eq!(schema["required"], json!(["e1", "e2"]));
        let answer = &schema["properties"]["e2"];
        assert_eq!(answer["required"], json!(["reason", "met"]));
        assert_eq!(answer["additionalProperties"], json!(false));
        assert_eq!(answer["properties"]["reason"]["type"], "string");
        assert_eq!(answer["properties"]["met"]["type"], "boolean");
        let text = prompt(&items);
        assert!(text.contains("## e2\nRule: r\nRationale:\nwhy\nExpectation:\nsays why"));
    }
}

/// The drift gate between this module's reader and the real producer: the
/// released oneharness at the version `llmlint-test/oneharness-version` pins
/// (which `just bootstrap` installs), run with the judge's own arguments and
/// answer schema, its provider replaced by oneharness's model-free mock
/// harness (`--mock-harness`, scripted by `MOCK_*`), and its report read by
/// `read_answer`. No model turn and no network.
#[cfg(test)]
mod real_oneharness {
    use std::path::PathBuf;

    use super::*;

    /// The pinned release: a path in `LLMLINT_REAL_JUDGE_ONEHARNESS`, else the
    /// install `just bootstrap` makes under `.dev/`.
    fn real_bin() -> String {
        if let Ok(bin) = std::env::var("LLMLINT_REAL_JUDGE_ONEHARNESS") {
            return bin;
        }
        let version = include_str!("../oneharness-version").trim();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let venv = root.join(".dev").join(format!("oneharness-cli-{version}"));
        let candidates: [PathBuf; 2] = [
            venv.join("bin").join("oneharness"),
            venv.join("Scripts").join("oneharness.exe"),
        ];
        let Some(bin) = candidates.iter().find(|b| b.is_file()) else {
            panic!(
                "the released oneharness {version} is not installed at {}: run `just bootstrap` \
                 (or `bash tests/real-oneharness/install-oneharness.sh \
                 llmlint-test-oneharness-version`), or point LLMLINT_REAL_JUDGE_ONEHARNESS at it",
                venv.display()
            );
        };
        bin.display().to_string()
    }

    /// One judge call over `items` against the real oneharness, its mock
    /// harness scripted by `mock`.
    fn judge(items: &[Item], mock: &[(&str, &str)]) -> (process::Output, ReadResult) {
        let settings = JudgeSettings::default();
        let harness = settings
            .harness
            .as_ref()
            .expect("the default names a harness")
            .to_string();
        let cwd = tempfile::tempdir().unwrap();
        let schema = temp_file(&answer_schema(items).to_string(), ".json").unwrap();
        let system = temp_file(SYSTEM, ".md").unwrap();
        let mut args = command(&settings, cwd.path(), items, schema.path(), system.path());
        // The mock stands in for the provider alone; no user config, history
        // or other harness reaches the run.
        args.extend(["--mock-harness".into(), harness, "--no-history".into()]);
        let mut env: Vec<(&str, &std::ffi::OsStr)> = vec![("ONEHARNESS_NO_CONFIG", "1".as_ref())];
        env.extend(mock.iter().map(|(k, v)| (*k, v.as_ref())));
        let out = process::run(Program::Oneharness, &real_bin(), &args, cwd.path(), &env)
            .expect("the released oneharness runs");
        let read = read_answer(&out, items);
        (out, read)
    }

    type ReadResult = std::result::Result<BTreeMap<ExpectationId, Answer>, String>;

    fn item(id: &str) -> Item {
        Item {
            id: ExpectationId::try_from(id).unwrap(),
            rule: RuleName::try_from("no_unwrap").unwrap(),
            rationale: NonBlank::try_from("parse_port calls unwrap() on the parse").unwrap(),
            question: Question::Says(ExpectationText::try_from("names the unwrap() call").unwrap()),
        }
    }

    #[test]
    fn a_structured_answer_from_the_released_oneharness_is_read() {
        let items = [item("e1"), item("e2")];
        // Claude Code's stream-json result event, carrying the answer as text.
        let answer = json!({
            "e1": {"reason": "it names the unwrap() call", "met": true},
            "e2": {"reason": "it names no call", "met": false},
        });
        let event = json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "result": answer.to_string(),
        });
        let (out, read) = judge(&items, &[("MOCK_STDOUT", &event.to_string())]);
        let answers = read.unwrap_or_else(|e| panic!("{e}\nstdout: {}", out.stdout));
        assert_eq!(out.code, Some(0), "{out:?}");
        assert_eq!(
            answers["e1"],
            Answer {
                met: true,
                reason: NonBlank::try_from("it names the unwrap() call").unwrap()
            }
        );
        assert_eq!(
            answers["e2"],
            Answer {
                met: false,
                reason: NonBlank::try_from("it names no call").unwrap()
            }
        );
    }

    #[test]
    fn an_error_response_from_the_released_oneharness_is_a_failed_judge() {
        let (out, read) = judge(
            &[item("e1")],
            &[("MOCK_EXIT", "1"), ("MOCK_STDERR", "API Error: 500 boom")],
        );
        let err = read.expect_err("a failed harness run answers nothing");
        assert_ne!(out.code, Some(0), "{out:?}");
        assert!(
            err.contains("the judge's oneharness run did not complete")
                && err.contains("claude-code (nonzero"),
            "the report was read as it was meant: {err}\nstdout: {}",
            out.stdout
        );
    }
}
