//! The judge that decides a case's `rationale` expectations: one oneharness
//! run per case, all of its rationale expectations together, called as
//! llmlint and skilltest call their judges (read-only, a JSON Schema for the
//! structured answer, the prompt's instructions by file).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::error::{Error, Result};
use crate::process;
use crate::settings::JudgeSettings;

/// One rationale expectation, with the rationale it is about.
#[derive(Debug, Clone)]
pub struct Item {
    /// Its id in the judge's answer (`e1`, `e2`, ...).
    pub id: String,
    /// The rule.
    pub rule: String,
    /// What llmlint's judge said about the rule, verbatim.
    pub rationale: String,
    /// What the case expects the rationale to say.
    pub expectation: String,
}

/// The judge's answer for one expectation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Whether the rationale meets the expectation.
    pub met: bool,
    /// Why, in the judge's words.
    pub reason: String,
}

const SYSTEM: &str = "You check what an LLM-as-judge linter said. For each numbered item you \
are given one lint rule, the rationale the linter's judge gave for its verdict on that rule, \
and an expectation a rule author wrote about that rationale. Decide whether the rationale \
meets the expectation: it does when the rationale says, in substance, what the expectation \
asks for; wording may differ. Judge each item on its own, from the rationale text alone. \
Answer every item with a one-sentence `reason` first, then `met` (true or false).";

/// The JSON Schema of the judge's structured answer for `items`.
pub fn answer_schema(items: &[Item]) -> Value {
    let mut properties = Map::new();
    for item in items {
        properties.insert(
            item.id.clone(),
            json!({
                "type": "object",
                "properties": {
                    "reason": {"type": "string"},
                    "met": {"type": "boolean"}
                },
                "required": ["reason", "met"],
                "additionalProperties": false
            }),
        );
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": items.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        "additionalProperties": false
    })
}

/// The prompt listing every item.
pub fn prompt(items: &[Item]) -> String {
    let mut out = String::from("Decide each item.\n");
    for item in items {
        out.push_str(&format!(
            "\n## {}\nRule: {}\nRationale:\n{}\nExpectation:\n{}\n",
            item.id, item.rule, item.rationale, item.expectation
        ));
    }
    out
}

fn temp_file(contents: &str, suffix: &str) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::Builder::new()
        .prefix("llmlint-test-judge-")
        .suffix(suffix)
        .tempfile()
        .map_err(|e| Error::io("create", std::env::temp_dir(), e))?;
    file.write_all(contents.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| Error::io("write", file.path(), e))?;
    Ok(file)
}

/// Decide `items` in one judge call, run from `cwd`. `Ok(Err(..))` is this
/// case's judge failing, which errors the case alone.
pub fn decide(
    settings: &JudgeSettings,
    cwd: &Path,
    items: &[Item],
) -> Result<std::result::Result<BTreeMap<String, Answer>, String>> {
    let schema = temp_file(&answer_schema(items).to_string(), ".json")?;
    let system = temp_file(SYSTEM, ".md")?;
    let mut args: Vec<String> = vec![
        "run".into(),
        "--system-file".into(),
        system.path().display().to_string(),
        "--prompt".into(),
        prompt(items),
        "--schema".into(),
        schema.path().display().to_string(),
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
        args.push(harness.clone());
    }
    if let Some(model) = &settings.model {
        args.push("--model".into());
        args.push(model.clone());
    }
    let out = process::run("oneharness", &settings.oneharness_bin, &args, cwd, &[])?;
    Ok(read_answer(&out, items))
}

/// The structured answer of the harness that ran: the one a fallback run
/// names, else the first that produced one.
fn read_answer(
    out: &process::Output,
    items: &[Item],
) -> std::result::Result<BTreeMap<String, Answer>, String> {
    let report: Value = serde_json::from_str(&out.stdout).map_err(|e| {
        format!(
            "the judge's oneharness output is not JSON ({e}); exit {:?}; stderr: {}",
            out.code,
            out.stderr.trim()
        )
    })?;
    let results = report["results"].as_array().cloned().unwrap_or_default();
    let ran = report["fallback"]["ran"].as_str();
    let winner = ran
        .and_then(|name| results.iter().find(|r| r["harness"].as_str() == Some(name)))
        .or_else(|| results.iter().find(|r| r["structured"].is_object()))
        .ok_or_else(|| {
            let why: Vec<String> = results
                .iter()
                .map(|r| {
                    format!(
                        "{} ({}: {})",
                        r["harness"].as_str().unwrap_or("?"),
                        r["status"].as_str().unwrap_or("?"),
                        r["error"].as_str().unwrap_or("no answer")
                    )
                })
                .collect();
            format!("the judge gave no answer: {}", why.join("; "))
        })?;
    let structured = &winner["structured"];
    let mut answers = BTreeMap::new();
    for item in items {
        let entry = &structured[&item.id];
        let (Some(met), Some(reason)) = (entry["met"].as_bool(), entry["reason"].as_str()) else {
            return Err(format!(
                "the judge's answer has no `met` and `reason` for {} (rule {}): {entry}",
                item.id, item.rule
            ));
        };
        answers.insert(
            item.id.clone(),
            Answer {
                met,
                reason: reason.to_string(),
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
            id: id.into(),
            rule: "r".into(),
            rationale: "why".into(),
            expectation: "says why".into(),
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
                reason: "it does".into()
            }
        );
    }

    #[test]
    fn a_missing_or_malformed_answer_is_named() {
        let err = read_answer(&out("nope"), &[item("e1")]).unwrap_err();
        assert!(err.contains("not JSON"), "{err}");
        let report = r#"{"results": [{"harness": "h", "status": "error", "error": "boom",
            "structured": null}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("h (error: boom)"), "{err}");
        let report = r#"{"results": [{"harness": "h", "structured": {"e1": {"holds": true}}}]}"#;
        let err = read_answer(&out(report), &[item("e1")]).unwrap_err();
        assert!(err.contains("no `met` and `reason` for e1"), "{err}");
    }

    #[test]
    fn the_schema_and_prompt_carry_every_item() {
        let items = [item("e1"), item("e2")];
        let schema = answer_schema(&items);
        assert_eq!(schema["required"], json!(["e1", "e2"]));
        let text = prompt(&items);
        assert!(text.contains("## e2\nRule: r\nRationale:\nwhy\nExpectation:\nsays why"));
    }
}
