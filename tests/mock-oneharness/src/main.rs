//! A deterministic stand-in for `oneharness run`, used by the e2e suite via
//! llmlint's `--oneharness-bin` override. It is the genuinely-external boundary
//! in llmlint, so mocking *it* (not llmlint's own logic) keeps e2e hermetic and
//! cross-platform — the same pattern oneharness uses for the real agent CLIs.
//!
//! It reads the `--schema` file to learn which rule names to answer, then emits
//! a real oneharness-shaped JSON report whose `results[0].structured` is driven
//! by fixture env vars:
//!
//! - `LLMLINT_MOCK_VERDICTS=<path>` — JSON map `rule -> spec`, where a spec is a
//!   bool (`holds`), an object (`{holds, violations}`), or an array of specs
//!   (one per judge call, advanced via a per-rule counter under
//!   `LLMLINT_MOCK_STATE`). Unlisted rules default to `holds=true`.
//! - `LLMLINT_MOCK_REPLIES=<path>` — a JSON array of `structured` values, one
//!   per `run` call in arrival order (the last repeating), emitted verbatim as a
//!   schema-valid reply — e.g. `{}`, or a reply naming only some rules.
//! - `LLMLINT_MOCK_FAIL_SCHEMA=1` — emit `schema_valid=false` (validation fail).
//! - `LLMLINT_MOCK_ONLY_FOR=<name>` — `LLMLINT_MOCK_REPLIES`,
//!   `LLMLINT_MOCK_FAIL_SCHEMA` and `LLMLINT_MOCK_GARBAGE` apply only to a `run` whose `--schema` asks
//!   about `<name>` (a rule, or llmlint-test's expectation id `e1`); every
//!   other call answers from `LLMLINT_MOCK_VERDICTS`. So a journey can break
//!   one judge's answer and leave the others answering.
//! - `LLMLINT_MOCK_NO_STRUCTURED=1` — emit `structured=null` + a non-ok status
//!   (the shape oneharness returns on a timeout / nonzero run).
//! - `LLMLINT_MOCK_DEFERRED=1` — emit a `failure_kind="tool_deferred"` result
//!   with an actionable `error` and null `structured` (the shape oneharness
//!   0.3.21+ returns when a bridged/managed harness defers a builtin tool
//!   instead of executing it — issue #142). Drives llmlint's specific
//!   `ToolDeferred` diagnostic and the `doctor --probe` deferred path.
//! - `LLMLINT_MOCK_FALLBACK=1` — emit a **fallback**-shaped report: a skipped
//!   `codex` entry listed first in `results`, the real verdict from the harness
//!   fell through to, and a top-level `fallback.ran` naming that winner (the
//!   issue-#146 scenario — llmlint must read the winner, not `results[0]`).
//!   Combined with `LLMLINT_MOCK_NO_STRUCTURED`, the fell-through harness also
//!   fails, so `ran` is null (the whole chain failed). Combines with
//!   `LLMLINT_MOCK_VERDICTS` so the winner's verdict content flows through.
//! - `LLMLINT_MOCK_FALLBACK_NO_RAN=1` — with `LLMLINT_MOCK_FALLBACK`, omit the
//!   `fallback.ran` name even on success, so llmlint must fall back to the first
//!   `results` entry that produced structured output.
//! - `LLMLINT_MOCK_VERSION=<v>` — the version string reported by `--version`
//!   (default: llmlint's `MIN_VERSION`), so a test can drive the minimum-version gate.
//! - `config [--cwd DIR] [--config PATH]... --format json` — the effective
//!   layered configuration, shaped like real `oneharness config`: the named files
//!   (else `$ONEHARNESS_CONFIG` under the nearest `oneharness.toml` /
//!   `.oneharness.toml` from `--cwd` up), each beneath its `extends` chain, then
//!   every `ONEHARNESS_<FIELD>` override, as `{value, source}` leaves beside
//!   `config_files`, plus oneharness 0.35.0's plain-valued domain entries:
//!   `domains` (each `[domains.NAME]` declaration, a later layer's replacing an
//!   earlier one) and `domain_replacements` (with a `domain` selected, each
//!   `harnesses` entry with a variant cleared for it, rewritten to
//!   `<harness>:<variant>`). An unreadable or invalid file exits 2 naming it.
//!   With a reported version (`LLMLINT_MOCK_VERSION`) at or above
//!   `ANSWER_SETTINGS_MIN_VERSION` (0.38.2), it adds oneharness's plain
//!   `answer_settings` too: one candidate per harness the selection reaches
//!   (`harnesses`, else `claude-code` and `codex` less `exclude`), with its
//!   effective `model` and answer-changing settings (see [`answer_settings`]);
//!   below it, none, as older releases report. `LLMLINT_MOCK_CONFIG_REPLY=<text>`
//!   prints that text instead (exit 0), so a test can hand llmlint a malformed
//!   report.
//! - `run` honors `--format` like oneharness >= 0.14.0: `json` prints the JSON
//!   report (every branch below), while `text` or no `--format` at all prints a
//!   human text view, and any other value is refused with exit 2.
//! - `LLMLINT_MOCK_GARBAGE=1` — print non-JSON to stdout (unparseable output).
//! - `LLMLINT_MOCK_DUMP_ARGS=<path>` — record the full `run` arg vector (one arg
//!   per line) so a test can assert which flags llmlint did/did not pass.
//! - `LLMLINT_MOCK_PROMPTLOG=<dir>` — one JSON file per `run` call holding the
//!   `system` prompt and the user `prompt` it received, so a test can assert
//!   every prompt's size and contents (not only the last one, as `DUMP` keeps).
//! - `LLMLINT_MOCK_TREELOG=<dir>` — one JSON file per `run` call holding the
//!   rule names it was asked about (`rules`, from `--schema`) and every file
//!   under its `--cwd` (`.git` aside) as `path -> contents`, a symlink as
//!   `{"symlink": <target>}`: the working tree the judge could read.
//! - `LLMLINT_MOCK_DUMP_SCHEMA=<path>` — copy the generated `--schema` JSON so a
//!   test can assert its shape (per-rule `name`/`rationale`/`holds` ordering).
//! - `LLMLINT_MOCK_RUNLOG=<dir>` — record one file per invocation listing the
//!   rule names it judged (comma-joined), so a test can count invocations and
//!   assert how rules were batched into oneharness calls.
//! - `LLMLINT_MOCK_SPAWNLOG=<dir>` — record one file per **process spawn** (the
//!   arg vector), written before anything else so it covers the `--version`
//!   pre-flight too. `RUNLOG`/`DUMP` only prove no *judge* ran; an empty spawn
//!   log proves llmlint never executed the harness binary at all — what a guard
//!   that must cost nothing needs to show.
//! - `LLMLINT_MOCK_BARRIER=<dir>` (+ `LLMLINT_MOCK_BARRIER_N`, default 1, and
//!   `LLMLINT_MOCK_BARRIER_MS`, default 2000) — a rendezvous: each invocation
//!   registers itself and blocks until `N` peers are present, or fails like a
//!   judge that couldn't complete after the timeout. With `N` peers required, a
//!   clean exit proves `N` invocations ran concurrently (i.e. `--max-parallel`
//!   actually overlapped them); a serial wave never reaches `N` and times out.

// llmlint: ignore-file[contracts_have_one_source_or_a_drift_gate] this is the wire double of an external tool, moved here verbatim from tests/support/mock_oneharness.rs; the wire it restates is owned by oneharness, not this repo, and its drift gate is the live tier (tests/live, live.yml on every pull request), which drives llmlint's same response parsing against the real released oneharness

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use llmlint::io::history::format_timestamp;
use llmlint::io::oneharness::{ANSWER_SETTINGS, ANSWER_SETTINGS_MIN_VERSION, MIN_VERSION};
use serde_json::{json, Map, Value};

fn flag(name: &str) -> bool {
    env::var(name)
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1).cloned())
}

/// Resolve the effective system prompt from `--system` (inline) or
/// `--system-file` (a path; `-` for stdin), mirroring real oneharness. llmlint
/// always passes it by file, so the file branch is the live path here.
fn resolve_system(args: &[String]) -> Option<String> {
    if let Some(text) = arg_value(args, "--system") {
        return Some(text);
    }
    let path = arg_value(args, "--system-file")?;
    if path == "-" {
        let mut buf = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf).ok()?;
        Some(buf)
    } else {
        fs::read_to_string(path).ok()
    }
}

fn rule_names(schema_path: &str) -> Vec<String> {
    let text = fs::read_to_string(schema_path).unwrap_or_default();
    let schema: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

/// Resolve a rule's verdict object from its fixture spec, advancing the
/// per-rule call counter when the spec is a sequence (array).
fn verdict_for(rule: &str, verdicts: &Map<String, Value>) -> Value {
    let spec = verdicts.get(rule).cloned().unwrap_or(Value::Bool(true));
    let chosen = match spec {
        Value::Array(seq) if !seq.is_empty() => {
            let idx = next_count(rule).min(seq.len() - 1);
            seq[idx].clone()
        }
        other => other,
    };
    match chosen {
        Value::Bool(b) => json!({ "holds": b }),
        Value::Object(_) => chosen,
        _ => json!({ "holds": true }),
    }
}

/// Atomically claim the next free `{prefix}-{i}` file in `dir`. `create_new`
/// (O_EXCL) makes concurrent claimers pick distinct indices, so the file count
/// is an exact invocation count even under parallelism.
/// A directory it cannot create or a file it cannot claim for another reason
/// than a peer holding it is a broken fixture: the mock refuses (exit 2)
/// rather than loop or record nothing.
fn claim_indexed(dir: &Path, prefix: &str) -> PathBuf {
    let refuse = |why: String| -> ! {
        eprintln!("mock: {why}");
        std::process::exit(2)
    };
    if let Err(e) = fs::create_dir_all(dir) {
        refuse(format!("creating {}: {e}", dir.display()));
    }
    let mut i = 0usize;
    loop {
        let p = dir.join(format!("{prefix}-{i}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => i += 1,
            Err(e) => refuse(format!("claiming {}: {e}", p.display())),
        }
    }
}

/// The `structured` value scripted by `LLMLINT_MOCK_REPLIES` for this `run`
/// call, if any: the file holds a JSON array, and the n-th call (counted
/// atomically under `<path>.calls`, so concurrent judges each take a distinct
/// slot) gets element n, the last element repeating once the array runs out.
/// Emitted verbatim as a schema-valid reply, so a test can hand llmlint a reply
/// that answers fewer — or other — rules than the call selected.
/// A script that is set but unusable (unreadable, not a JSON array, empty) is a
/// broken fixture: the mock refuses it (exit 2) rather than fall back to default
/// verdicts a test would then read as llmlint's behavior.
fn scripted_reply(targeted: bool) -> Option<Value> {
    if !targeted {
        return None;
    }
    let path = env::var("LLMLINT_MOCK_REPLIES").ok()?;
    let refuse = |why: String| -> ! {
        eprintln!("mock: LLMLINT_MOCK_REPLIES={path}: {why}");
        std::process::exit(2)
    };
    let text = fs::read_to_string(&path).unwrap_or_else(|e| refuse(format!("unreadable: {e}")));
    let replies: Vec<Value> = serde_json::from_str(&text)
        .unwrap_or_else(|e| refuse(format!("not a JSON array of replies: {e}")));
    let last = replies
        .len()
        .checked_sub(1)
        .unwrap_or_else(|| refuse("an empty script answers nothing".into()));
    let slot = claim_indexed(&PathBuf::from(format!("{path}.calls")), "call");
    let n: usize = slot
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("call-"))
        .and_then(|i| i.parse().ok())
        .unwrap_or(0);
    Some(replies[n.min(last)].clone())
}

/// Rendezvous on `LLMLINT_MOCK_BARRIER`: register, then block until `N` peers
/// are present (concurrency proof) or the timeout elapses. Returns `false` on
/// timeout so the caller can fail like a judge that couldn't complete.
fn barrier_ok() -> bool {
    let Some(dir) = env::var_os("LLMLINT_MOCK_BARRIER") else {
        return true;
    };
    let dir = PathBuf::from(dir);
    let n: usize = env::var("LLMLINT_MOCK_BARRIER_N")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let timeout = Duration::from_millis(
        env::var("LLMLINT_MOCK_BARRIER_MS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2000),
    );
    claim_indexed(&dir, "peer");
    let start = Instant::now();
    loop {
        let present = fs::read_dir(&dir).map(|rd| rd.count()).unwrap_or(0);
        if present >= n {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Print a oneharness report whose single result carries no structured output
/// (the shape returned on a timeout / nonzero run).
fn emit_no_structured(harness: &str) {
    let result = json!({
        "harness": harness,
        "status": "timeout",
        "exit_code": null,
        "structured": null,
        "schema_valid": null,
        "schema_attempts": null,
        "schema_error": null,
        "error": "mock: barrier timed out (ran alone in its wave)",
    });
    println!(
        "{}",
        serde_json::to_string(&json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "results": [result],
        }))
        .unwrap()
    );
}

/// Every value of a repeatable `key` flag, in order.
fn arg_values(args: &[String], key: &str) -> Vec<String> {
    args.windows(2)
        .filter(|w| w[0] == key)
        .map(|w| w[1].clone())
        .collect()
}

/// A TOML value as oneharness's `{value, source}` leaves: tables recurse, and
/// every other value becomes a leaf naming the file it came from.
fn annotate(value: toml::Value, source: &str) -> Value {
    match value {
        toml::Value::Table(table) => Value::Object(
            table
                .into_iter()
                .map(|(k, v)| (k, annotate(v, source)))
                .collect(),
        ),
        other => json!({
            "value": serde_json::to_value(other).unwrap_or(Value::Null),
            "source": source,
        }),
    }
}

/// True for a `{value, source}` leaf (as opposed to a table of settings).
fn is_leaf(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|m| m.len() == 2 && m.contains_key("value") && m.contains_key("source"))
}

/// Layer `over` onto `base`: tables merge key by key, and a leaf replaces.
fn merge_into(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) if !is_leaf(&Value::Object(o.clone())) => {
            for (k, v) in o {
                match b.get_mut(&k) {
                    Some(existing) if !is_leaf(existing) && !is_leaf(&v) => merge_into(existing, v),
                    _ => {
                        b.insert(k, v);
                    }
                }
            }
        }
        (b, o) => *b = o,
    }
}

/// Load one config file beneath its `extends` chain (a parent path relative to
/// the file's directory), recording each file read. `Err` is the message
/// oneharness would refuse with.
fn load_layer(
    path: &Path,
    files: &mut Vec<String>,
    domains: &mut Map<String, Value>,
    depth: usize,
) -> Result<Value, String> {
    if depth > 32 {
        return Err(format!("`extends` chain too deep at {}", path.display()));
    }
    let text =
        fs::read_to_string(path).map_err(|e| format!("reading config {}: {e}", path.display()))?;
    let mut table: toml::Table =
        toml::from_str(&text).map_err(|e| format!("parsing config {}: {e}", path.display()))?;
    // Real oneharness reports a file by the path it resolved: a `--config`
    // given relative (to its working directory) comes back relative, and so
    // do its `extends` parents. An absolute one is reported canonical.
    let source = if path.is_relative() {
        path.display().to_string()
    } else {
        fs::canonicalize(path)
            .map_err(|e| format!("resolving config {}: {e}", path.display()))?
            .display()
            .to_string()
    };
    let mut merged = Value::Object(Map::new());
    if let Some(parent) = table.remove("extends") {
        let parent = parent
            .as_str()
            .ok_or_else(|| format!("`extends` in {} is not a path", path.display()))?;
        let parent = path.parent().unwrap_or(Path::new(".")).join(parent);
        merged = load_layer(&parent, files, domains, depth + 1)?;
    }
    // `[domains.NAME]` declarations are reported as plain values, not settings,
    // and a later layer's declaration replaces the whole earlier one.
    if let Some(declared) = table.remove("domains") {
        let declared = declared
            .as_table()
            .ok_or_else(|| format!("`domains` in {} is not a table", path.display()))?;
        for (name, decl) in declared {
            domains.insert(name.clone(), domain_declaration(decl, path)?);
        }
    }
    files.push(source.clone());
    merge_into(&mut merged, annotate(toml::Value::Table(table), &source));
    Ok(merged)
}

/// A `[domains.NAME]` table as oneharness reports it: every declaration field
/// present, an unset optional one as `null` (or empty, for `protect`/`export`).
fn domain_declaration(decl: &toml::Value, path: &Path) -> Result<Value, String> {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(decl) else {
        return Err(format!(
            "a `[domains.*]` entry in {} is not a table",
            path.display()
        ));
    };
    for (field, unset) in [
        ("root", Value::Null),
        ("root_from", Value::Null),
        ("key", Value::Null),
        ("billing", Value::Null),
        ("protect", json!([])),
        ("export", json!({})),
    ] {
        fields.entry(field).or_insert(unset);
    }
    Ok(Value::Object(fields))
}

/// The setting `path` names in the merged report, as its plain value.
fn setting<'a>(merged: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let leaf = path.iter().try_fold(merged, |v, k| v.get(k))?;
    is_leaf(leaf).then(|| &leaf["value"])
}

/// What a sealed run does to its chain: with a `domain` selected, each
/// `harnesses` entry with a variant cleared for that domain becomes
/// `<harness>:<variant>` (and the replacement is recorded), as oneharness does.
fn resolve_domain(merged: &mut Value) -> Vec<Value> {
    let Some(domain) = setting(merged, &["domain"]).and_then(Value::as_str) else {
        return Vec::new();
    };
    let Some(chain) = setting(merged, &["harnesses"]).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut replacements = Vec::new();
    let mut resolved = Vec::new();
    for entry in chain.iter().filter_map(Value::as_str) {
        let cleared = merged
            .get("harness")
            .and_then(|h| h.get(entry))
            .and_then(|h| h.get("variant"))
            .and_then(Value::as_object)
            .and_then(|variants| {
                variants.iter().find_map(|(name, v)| {
                    let domains = setting(v, &["cleared_domains"])?.as_array()?;
                    domains
                        .iter()
                        .any(|d| d.as_str() == Some(domain))
                        .then(|| format!("{entry}:{name}"))
                })
            });
        match cleared {
            Some(to) => {
                replacements.push(json!({"original": entry, "resolved": to}));
                resolved.push(json!(to));
            }
            None => resolved.push(json!(entry)),
        }
    }
    if !replacements.is_empty() {
        merged["harnesses"]["value"] = Value::Array(resolved);
    }
    replacements
}

/// The harness registry a selection with no `harnesses` chain reaches (minus
/// `exclude`): the two harnesses llmlint's journeys name. Real oneharness has
/// more; a journey that leaves the chain unset only needs a fixed set.
const REGISTRY: [&str; 2] = ["claude-code", "codex"];

/// `value` with every object's keys sorted, as oneharness orders its candidates.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<String, Value> =
                map.into_iter().map(|(k, v)| (k, canonical(v))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

/// The list-of-strings setting at `path`, if it is set. Any other shape is the
/// refusal oneharness gives an invalid config, never a shorter selection.
fn string_list(merged: &Value, path: &[&str]) -> Result<Option<Vec<String>>, String> {
    let Some(value) = setting(merged, path) else {
        return Ok(None);
    };
    let invalid = || format!("`{}` is not a list of strings", path.join("."));
    value
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|item| item.as_str().map(String::from).ok_or_else(invalid))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// oneharness 0.38.2's `answer_settings`: one candidate per distinct harness
/// (and `models` entry) the selection reaches — the `harnesses` chain after any
/// domain replacement, else the registry less `exclude` — each with its
/// effective `model` (variant, then harness, then top level) and the settings
/// that can change an answer, their unset values read as their built-in effect;
/// deduplicated and sorted by canonical JSON. Routing settings (`env`,
/// `unset_env`, `billing`, `bin`, `timeout`, ...) never appear. `Err` is the
/// message oneharness would refuse a malformed selection with.
fn answer_settings(merged: &Value) -> Result<Value, String> {
    let entries = match string_list(merged, &["harnesses"])? {
        Some(chain) if !chain.is_empty() => chain,
        _ => {
            let exclude = string_list(merged, &["exclude"])?.unwrap_or_default();
            REGISTRY
                .iter()
                .filter(|h| !exclude.iter().any(|e| e == *h))
                .map(|h| h.to_string())
                .collect()
        }
    };
    let models: Vec<Value> = string_list(merged, &["models"])?
        .unwrap_or_default()
        .into_iter()
        .map(Value::String)
        .collect();
    let mut candidates = std::collections::BTreeMap::new();
    for entry in entries {
        let (harness, variant) = match entry.split_once(':') {
            Some((h, v)) => (h.to_string(), Some(v.to_string())),
            None => (entry, None),
        };
        // Variant, then harness, then (for `top`) the top level.
        let pick = |key: &str, top: bool| -> Option<Value> {
            variant
                .as_deref()
                .and_then(|v| setting(merged, &["harness", &harness, "variant", v, key]))
                .or_else(|| setting(merged, &["harness", &harness, key]))
                .or_else(|| top.then(|| setting(merged, &[key])).flatten())
                .filter(|v| !v.is_null())
                .cloned()
        };
        let top = |key: &str, unset: Value| setting(merged, &[key]).cloned().unwrap_or(unset);
        let mode = setting(merged, &["mode"]).cloned().unwrap_or_else(|| {
            if setting(merged, &["bypass"]).and_then(Value::as_bool) == Some(true) {
                json!("bypass")
            } else {
                json!("default")
            }
        });
        let sync =
            |key: &str, unset: Value| setting(merged, &["sync", key]).cloned().unwrap_or(unset);
        let mut settings = json!({
            "allowed_tools": pick("allowed_tools", true).unwrap_or(json!([])),
            "args": pick("args", false).unwrap_or(json!([])),
            "auto_compact_tokens": top("auto_compact_tokens", Value::Null),
            "load_mcp": top("load_mcp", json!(true)),
            "load_skills": top("load_skills", json!(true)),
            "mode": mode,
            "output_format": top("output_format", Value::Null),
            "reasoning": pick("reasoning", true).unwrap_or(Value::Null),
            "replace_system": top("replace_system", json!(false)),
            "schema_file": top("schema_file", Value::Null),
            "sync": {
                "allowed_tools": sync("allowed_tools", json!([])),
                "denied_tools": sync("denied_tools", json!([])),
                "harness_hooks": sync("harness_hooks", Value::Null),
                "hooks": sync("hooks", json!([])),
                "settings": sync("settings", Value::Null),
            },
            "system": top("system", Value::Null),
            "tool_set": top("tool_set", Value::Null),
        });
        if harness == "codex" {
            settings["plugins"] = pick("plugins", false).unwrap_or(json!(false));
            settings["apps"] = pick("apps", false).unwrap_or(json!(false));
        }
        let model = pick("model", true).unwrap_or(Value::Null);
        let for_models = if models.is_empty() {
            vec![model]
        } else {
            models.clone()
        };
        for model in for_models {
            let candidate =
                canonical(json!({"harness": harness, "model": model, "settings": settings}));
            candidates.insert(candidate.to_string(), candidate);
        }
    }
    Ok(json!({"candidates": candidates.into_values().collect::<Vec<_>>()}))
}

/// The version `--version` reports: `LLMLINT_MOCK_VERSION`, else llmlint's
/// minimum (one source, so the mock can never drift below the floor).
fn reported_version() -> String {
    env::var("LLMLINT_MOCK_VERSION").unwrap_or_else(|_| {
        let (major, minor, patch) = MIN_VERSION;
        format!("{major}.{minor}.{patch}")
    })
}

/// Whether the reported version is a release whose `config` report carries
/// `answer_settings` (`ANSWER_SETTINGS_MIN_VERSION` and later).
fn reports_answer_settings() -> bool {
    let version = reported_version();
    let parts: Vec<u64> = version
        .split(['.', '-', '+'])
        .take(3)
        .map_while(|p| p.parse().ok())
        .collect();
    match parts[..] {
        [major, minor, patch] => (major, minor, patch) >= ANSWER_SETTINGS_MIN_VERSION,
        _ => false,
    }
}

/// `config [--cwd DIR] [--config PATH]... --format json`: the named files (each
/// beneath its `extends` chain) or, with none named, `$ONEHARNESS_CONFIG` under
/// the nearest `oneharness.toml`/`.oneharness.toml` from `--cwd` up, then every
/// `ONEHARNESS_<FIELD>` override (`ONEHARNESS_HISTORY_LABELS` as `k=v` labels).
/// Prints what real oneharness prints — `config_files`, a `{value, source}`
/// leaf per setting, and the plain `domains`/`domain_replacements` entries —
/// and returns the exit code.
fn config_command(args: &[String]) -> i32 {
    // A test can hand llmlint a malformed report instead.
    if let Ok(reply) = env::var("LLMLINT_MOCK_CONFIG_REPLY") {
        println!("{reply}");
        return 0;
    }
    if arg_value(args, "--format").as_deref() != Some("json") {
        eprintln!("mock: `config` answers only --format json");
        return 2;
    }
    let cwd = arg_value(args, "--cwd")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap());
    let mut paths: Vec<PathBuf> = arg_values(args, "--config")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if paths.is_empty() {
        if let Some(user) = env::var_os("ONEHARNESS_CONFIG").filter(|v| !v.is_empty()) {
            paths.push(PathBuf::from(user));
        }
        if let Some(project) = cwd.ancestors().find_map(|dir| {
            ["oneharness.toml", ".oneharness.toml"]
                .iter()
                .map(|name| dir.join(name))
                .find(|p| p.is_file())
        }) {
            paths.push(project);
        }
    }
    let mut files = Vec::new();
    let mut domains = Map::new();
    let mut merged = Value::Object(Map::new());
    for path in &paths {
        match load_layer(path, &mut files, &mut domains, 0) {
            Ok(layer) => merge_into(&mut merged, layer),
            Err(message) => {
                eprintln!("error: {message}");
                return 2;
            }
        }
    }
    let mut from_env = false;
    for (key, value) in env::vars() {
        let Some(field) = key.strip_prefix("ONEHARNESS_") else {
            continue;
        };
        if matches!(field, "CONFIG" | "NO_CONFIG") || value.is_empty() {
            continue;
        }
        from_env = true;
        let field = field.to_lowercase();
        let leaf = if field == "history_labels" {
            Value::Object(
                value
                    .split(',')
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| {
                        (
                            k.trim().to_string(),
                            json!({"value": v.trim(), "source": "environment"}),
                        )
                    })
                    .collect(),
            )
        } else {
            json!({"value": value, "source": "environment"})
        };
        merge_into(&mut merged, json!({ field: leaf }));
    }
    if from_env {
        files.push(llmlint::io::oneharness::ENVIRONMENT_ENTRY.into());
    }
    let replacements = resolve_domain(&mut merged);
    let mut report = Map::new();
    if reports_answer_settings() {
        match answer_settings(&merged) {
            Ok(answer) => {
                report.insert(ANSWER_SETTINGS.into(), answer);
            }
            Err(message) => {
                eprintln!("error: {message}");
                return 2;
            }
        }
    }
    report.insert("domains".into(), Value::Object(domains));
    report.insert("domain_replacements".into(), Value::Array(replacements));
    report.insert("schema_version".into(), json!("mock"));
    report.insert("config_files".into(), json!(files));
    if let Value::Object(fields) = merged {
        report.extend(fields);
    }
    println!("{}", serde_json::to_string(&Value::Object(report)).unwrap());
    0
}

/// Every file under `dir` (relative to `root`, joined by `/` from its own
/// components, so a Unix name keeps a literal backslash), `.git` aside:
/// a file's contents, or a symlink's target, never followed. A directory,
/// entry, symlink or file it cannot read is an error naming it: a record
/// missing a file would read as a tree without it.
fn record_tree(root: &Path, dir: &Path, files: &mut Map<String, Value>) -> Result<(), String> {
    let failed = |what: &str, path: &Path, e: std::io::Error| {
        format!("mock: LLMLINT_MOCK_TREELOG: {what} {}: {e}", path.display())
    };
    let entries = fs::read_dir(dir).map_err(|e| failed("reading the directory", dir, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| failed("listing", dir, e))?;
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|_| format!("mock: {} is not under {}", path.display(), root.display()))?
            .components()
            .map(|part| {
                part.as_os_str().to_str().ok_or_else(|| {
                    format!(
                        "mock: LLMLINT_MOCK_TREELOG: {} is not UTF-8",
                        path.display()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .join("/");
        let kind = entry
            .file_type()
            .map_err(|e| failed("reading the type of", &path, e))?;
        if kind.is_symlink() {
            let target =
                fs::read_link(&path).map_err(|e| failed("reading the symlink", &path, e))?;
            let target = target.to_str().ok_or_else(|| {
                format!(
                    "mock: LLMLINT_MOCK_TREELOG: the target of {} is not UTF-8",
                    path.display()
                )
            })?;
            // A backslash separates only on Windows; on Unix it is part of a name.
            let target = if cfg!(windows) {
                target.replace('\\', "/")
            } else {
                target.to_string()
            };
            files.insert(rel, json!({ "symlink": target }));
        } else if kind.is_dir() {
            record_tree(root, &path, files)?;
        } else {
            let text = fs::read(&path).map_err(|e| failed("reading", &path, e))?;
            let text = String::from_utf8(text).map_err(|e| {
                format!(
                    "mock: LLMLINT_MOCK_TREELOG: {} is not UTF-8: {e}",
                    path.display()
                )
            })?;
            files.insert(rel, json!(text));
        }
    }
    Ok(())
}

fn next_count(rule: &str) -> usize {
    let Some(dir) = env::var_os("LLMLINT_MOCK_STATE") else {
        return 0;
    };
    let dir = PathBuf::from(dir);
    let _ = fs::create_dir_all(&dir);
    let file = dir.join(format!("{rule}.count"));
    let current: usize = fs::read_to_string(&file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let _ = fs::write(&file, (current + 1).to_string());
    current
}

/// The directory oneharness keeps a project's sessions in, under its store.
fn project_folder(project: &str) -> String {
    let mut name = String::new();
    for c in project.chars() {
        match c {
            c if c.is_ascii_alphanumeric() || matches!(c, '.' | '_') => name.push(c),
            _ if !name.is_empty() && !name.ends_with('-') => name.push('-'),
            _ => {}
        }
    }
    name.trim_end_matches('-').to_string()
}

/// Record one call as oneharness's own history does, in the lines it writes: a
/// session file of its own at `<dir>/<project>/<session>.jsonl`. Returns its path.
fn record_session(
    dir: &Path,
    args: &[String],
    harness: &str,
    report: &Value,
) -> std::io::Result<PathBuf> {
    let project = arg_value(args, "--cwd").unwrap_or_default();
    // One name for the whole store, as oneharness's are.
    let claimed = claim_indexed(&dir.join(".names"), "judge");
    let session = claimed.file_name().unwrap_or_default().to_string_lossy();
    let folder = dir.join(project_folder(&project));
    fs::create_dir_all(&folder)?;
    let file = folder.join(format!("{session}.jsonl"));
    let now = SystemTime::now();
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let millis = since.as_millis() as u64;
    let id = format!(
        "{:08x}-{:04x}-7{:03x}-8{:03x}-{:012x}",
        millis >> 16,
        millis & 0xffff,
        since.subsec_micros() & 0xfff,
        std::process::id() & 0xfff,
        since.subsec_nanos()
    );
    // A judge that read a file before it answered.
    let events = [
        json!({"kind": "tool_call", "index": 0, "name": "Read",
               "input": {"file_path": "llmlint.yml"}, "output": null, "tool_call_id": "call-1"}),
        json!({"kind": "tool_result", "index": 1, "name": "Read", "input": null,
               "output": "version: 1", "tool_call_id": "call-1"}),
    ];
    let at = format_timestamp(now);
    let mut lines: Vec<Value> = events
        .into_iter()
        .map(|event| {
            json!({"type": "event", "schema_version": "1.10", "run_id": id, "harness": harness,
                   "harness_id": harness, "event": event, "session_name": session})
        })
        .collect();
    lines.push(json!({
        "type": "run",
        "schema_version": "1.2",
        "history_id": id,
        "session": session,
        "name": session,
        "project": project,
        "timestamp": at,
        "harness": harness,
        "harness_id": harness,
        "model": arg_value(args, "--model"),
        "prompt": arg_value(args, "--prompt").unwrap_or_default(),
        "permission_mode": "read-only",
        "status": "ok",
        "exit_code": 0,
        "duration_ms": 1200,
        "finished_at": null,
        "text": report["results"].to_string(),
        "text_source": "stream-json:result",
        "usage": {"input_tokens": null, "output_tokens": null, "cache_read_tokens": null,
                  "cache_write_tokens": null, "cost_usd": null},
        "session_id": null,
        "failure_kind": null,
    }));
    let text = match flag("LLMLINT_MOCK_HISTORY_SEALED") {
        true => "sealed: no record can be read here\n".to_string(),
        false => lines.iter().map(|line| format!("{line}\n")).collect(),
    };
    fs::write(&file, text)?;
    Ok(file)
}

/// `oneharness history show <session> --project P --history-dir D --format json|text`
/// over what [`record_session`] left: each run with its events in it, as oneharness
/// shows one. Returns the exit code.
fn history_show(args: &[String]) -> i32 {
    let dir = PathBuf::from(arg_value(args, "--history-dir").unwrap_or_default());
    let session = args.get(3).cloned().unwrap_or_default();
    let project = arg_value(args, "--project").unwrap_or_default();
    let file = dir
        .join(project_folder(&project))
        .join(format!("{session}.jsonl"));
    let mut events = Vec::new();
    let mut records: Vec<Value> = Vec::new();
    for line in fs::read_to_string(file).unwrap_or_default().lines() {
        let Ok(mut line) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if line["type"] == "event" {
            events.push(line["event"].take());
        } else if let Some(record) = line.as_object_mut() {
            record.shift_remove("type");
            record.insert("events".into(), Value::Array(std::mem::take(&mut events)));
            records.push(line);
        }
    }
    if records.is_empty() {
        eprintln!(
            "oneharness: no matching history session found under `{}`",
            dir.display()
        );
        return 1;
    }
    match arg_value(args, "--format").as_deref() {
        Some("json") => println!("{}", Value::Array(records)),
        _ => {
            for record in records {
                println!(
                    "  prompt: {}",
                    record["prompt"].as_str().unwrap_or_default()
                );
            }
        }
    }
    0
}

fn main() {
    let args: Vec<String> = env::args().collect();

    // Record the spawn itself, before any subcommand branching, so a test can
    // prove the binary was never executed — including the `--version` pre-flight,
    // which the run/judge-shaped recorders below never see.
    if let Some(dir) = env::var_os("LLMLINT_MOCK_SPAWNLOG") {
        let path = claim_indexed(&PathBuf::from(dir), "spawn");
        let _ = fs::write(&path, args[1..].join("\n"));
    }

    // `llmlint doctor` (and lint's pre-flight version gate) call `<bin>
    // --version`. Default to exactly llmlint's minimum (one source, so the
    // mock can never drift below the floor); `LLMLINT_MOCK_VERSION` overrides
    // it so a test can drive the too-old path.
    if args.iter().any(|a| a == "--version" || a == "-V") {
        if let Some(dir) = env::var_os("LLMLINT_MOCK_DUMP_HISTORY_LABELS") {
            let value = env::var("ONEHARNESS_HISTORY_LABELS").unwrap_or_default();
            let _ = fs::write(PathBuf::from(dir).join("version"), value);
        }
        println!("oneharness {} (mock)", reported_version());
        return;
    }

    // `oneharness config`: the effective layered configuration, as `llmlint
    // fingerprint` queries it. Never a judge call.
    if args.get(1).map(String::as_str) == Some("config") {
        std::process::exit(config_command(&args));
    }

    if args.get(1).map(String::as_str) == Some("history") {
        std::process::exit(history_show(&args));
    }

    let harness = arg_value(&args, "--harness").unwrap_or_else(|| "claude-code".into());

    if let Some(dir) = env::var_os("LLMLINT_MOCK_DUMP_HISTORY_LABELS") {
        let value = env::var("ONEHARNESS_HISTORY_LABELS").unwrap_or_default();
        let _ = fs::write(PathBuf::from(dir).join("run"), value);
    }

    // Optionally record the raw arg vector so a test can assert which flags
    // llmlint passed (e.g. that `--harness` is omitted when not configured).
    if let Some(dump) = env::var_os("LLMLINT_MOCK_DUMP_ARGS") {
        let _ = fs::write(PathBuf::from(dump), args[1..].join("\n"));
    }

    // `--format` takes exactly `text` (oneharness's default: a human-readable
    // view) or `json` (the machine report every branch below prints). Mirror
    // that, so a run that stops asking for JSON gets text llmlint cannot parse
    // instead of silently keeping the old default. A bare trailing `--format`
    // is a usage error, as it is for oneharness's clap parser, not the default.
    let format = arg_value(&args, "--format");
    if format.is_none() && args.iter().any(|a| a == "--format") {
        eprintln!("error: a value is required for '--format <FORMAT>' but none was supplied");
        std::process::exit(2);
    }
    match format.as_deref() {
        Some("json") => {}
        None | Some("text") => {
            println!("{harness}: ok (mock text view; pass --format json for the report)");
            return;
        }
        Some(other) => {
            eprintln!(
                "error: invalid value '{other}' for '--format <FORMAT>' \
                 [possible values: text, json]"
            );
            std::process::exit(2);
        }
    }

    // Optionally record the rendered system prompt so the e2e suite can assert
    // on which files/rules reached the judge (file globbing + template render).
    // llmlint passes the system prompt by file (`--system-file <path>`), so read
    // it back the way real oneharness does.
    if let Some(dump) = env::var_os("LLMLINT_MOCK_DUMP") {
        if let Some(system) = resolve_system(&args) {
            let _ = fs::write(PathBuf::from(dump), system);
        }
    }

    // Optionally record every call's prompt — the system prompt and the user
    // prompt sent with it — one JSON file per `run` call, so a test can assert
    // the size of each prompt the harness received and what it carried.
    if let Some(dir) = env::var_os("LLMLINT_MOCK_PROMPTLOG") {
        let path = claim_indexed(&PathBuf::from(dir), "prompt");
        let record = json!({
            "system": resolve_system(&args).unwrap_or_default(),
            "prompt": arg_value(&args, "--prompt").unwrap_or_default(),
        });
        let _ = fs::write(&path, record.to_string());
    }

    let schema_path = arg_value(&args, "--schema").unwrap_or_default();
    let names = rule_names(&schema_path);
    // Whether the switches `LLMLINT_MOCK_ONLY_FOR` scopes apply to this call.
    // Set, it must name something: an empty or non-UTF-8 value is a broken
    // fixture, refused, never read as "every call".
    let targeted = match env::var("LLMLINT_MOCK_ONLY_FOR") {
        Err(env::VarError::NotPresent) => true,
        Ok(name) if !name.is_empty() => names.contains(&name),
        other => {
            eprintln!("mock: LLMLINT_MOCK_ONLY_FOR is {other:?}, not a rule or expectation id");
            std::process::exit(2);
        }
    };

    if let Some(dir) = env::var_os("LLMLINT_MOCK_TREELOG") {
        let path = claim_indexed(&PathBuf::from(dir), "tree");
        // llmlint and llmlint-test always name the judge's `--cwd`; a run
        // without one records nothing it could be checked against.
        let Some(cwd) = arg_value(&args, "--cwd").map(PathBuf::from) else {
            eprintln!("mock: LLMLINT_MOCK_TREELOG needs the run's --cwd");
            std::process::exit(2);
        };
        let mut files = Map::new();
        let recorded = record_tree(&cwd, &cwd, &mut files).and_then(|()| {
            let record = json!({"rules": names, "files": files});
            fs::write(&path, record.to_string())
                .map_err(|e| format!("mock: writing {}: {e}", path.display()))
        });
        if let Err(why) = recorded {
            // A broken record is a broken fixture: refuse, as a scripted
            // reply that cannot be read is refused, never answer without it.
            eprintln!("{why}");
            std::process::exit(2);
        }
    }

    // Optionally copy the generated `--schema` JSON so a test can assert its
    // shape (e.g. that each rule requires/orders `name`, `rationale`, `holds`).
    // The real schema file is a tempfile llmlint deletes after the run.
    if let Some(dump) = env::var_os("LLMLINT_MOCK_DUMP_SCHEMA") {
        if let Ok(text) = fs::read_to_string(&schema_path) {
            let _ = fs::write(PathBuf::from(dump), text);
        }
    }

    // Optionally record one file per invocation listing the rules it judged, so
    // a test can count oneharness calls and assert how rules were batched.
    if let Some(dir) = env::var_os("LLMLINT_MOCK_RUNLOG") {
        let path = claim_indexed(&PathBuf::from(dir), "run");
        let _ = fs::write(&path, names.join(","));
    }

    // Optionally rendezvous with concurrent invocations to prove `--max-parallel`
    // actually overlapped them. A timeout means this judge ran alone in its wave
    // -> behave like one that couldn't complete (no structured output).
    if !barrier_ok() {
        emit_no_structured(&harness);
        std::process::exit(1);
    }

    if targeted && flag("LLMLINT_MOCK_GARBAGE") {
        println!("this is not json");
        return;
    }

    if flag("LLMLINT_MOCK_EMPTY_RESULTS") {
        println!(
            "{}",
            serde_json::to_string(&json!({
                "schema_version": "0.1", "oneharness_version": "mock", "results": []
            }))
            .unwrap()
        );
        return;
    }

    let fail_schema = targeted && flag("LLMLINT_MOCK_FAIL_SCHEMA");
    let result = if flag("LLMLINT_MOCK_BAD_SHAPE") {
        // Valid JSON, valid against no schema check here, but not a verdict map.
        json!({
            "harness": harness,
            "status": "ok",
            "exit_code": 0,
            "structured": { "some_rule": "this should be an object, not a string" },
            "schema_valid": true,
            "schema_attempts": 1,
            "schema_error": null,
            "error": null,
        })
    } else if fail_schema {
        json!({
            "harness": harness,
            "status": "nonzero",
            "exit_code": 1,
            "structured": {},
            "schema_valid": false,
            "schema_attempts": 3,
            "schema_error": "mock: forced schema-validation failure",
            "error": null,
        })
    } else if flag("LLMLINT_MOCK_DEFERRED") {
        // oneharness >= 0.3.21: the harness exited cleanly but only deferred a
        // builtin tool, so `status` is ok yet there is no verdict and
        // `failure_kind` names the deferral. oneharness fails the run non-zero.
        json!({
            "harness": harness,
            "status": "ok",
            "exit_code": 0,
            "structured": null,
            "schema_valid": null,
            "schema_attempts": null,
            "schema_error": null,
            "failure_kind": "tool_deferred",
            "failure_kind_source": "claude-code",
            "error": "harness claude-code deferred a tool call (`Read`) instead of executing it; you appear to be in a bridged/managed deployment where builtin tools are deferred.",
        })
    } else if flag("LLMLINT_MOCK_NO_STRUCTURED") {
        json!({
            "harness": harness,
            "status": env::var("LLMLINT_MOCK_STATUS").unwrap_or_else(|_| "timeout".into()),
            "exit_code": null,
            "structured": null,
            "schema_valid": null,
            "schema_attempts": null,
            "schema_error": null,
            "error": "mock: no structured output",
        })
    } else if let Some(reply) = scripted_reply(targeted) {
        json!({
            "harness": harness,
            "status": "ok",
            "exit_code": 0,
            "structured": reply,
            "schema_valid": true,
            "schema_attempts": 1,
            "schema_error": null,
            "error": null,
        })
    } else {
        let verdicts: Map<String, Value> = env::var("LLMLINT_MOCK_VERDICTS")
            .ok()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut structured = Map::new();
        for rule in &names {
            let v = verdict_for(rule, &verdicts);
            structured.insert(rule.clone(), v);
        }
        json!({
            "harness": harness,
            "status": "ok",
            "exit_code": 0,
            "structured": Value::Object(structured),
            "schema_valid": true,
            "schema_attempts": 1,
            "schema_error": null,
            "error": null,
        })
    };

    let mut result = result;
    result["model"] = json!(arg_value(&args, "--model"));
    result["observed_model"] = json!(env::var("LLMLINT_MOCK_OBSERVED_MODEL").ok());

    // `LLMLINT_MOCK_FALLBACK=1` reproduces oneharness fallback mode (issue #146):
    // the primary harness (`codex`) is skipped as unavailable and listed *first*
    // in `results`, while the real verdict comes from the harness oneharness fell
    // through to (`result`, above). The top-level `fallback.ran` names that
    // winner. A correct llmlint reads the winner, not the skipped `results[0]`.
    let mut report = if flag("LLMLINT_MOCK_FALLBACK") {
        let winner = arg_value(&args, "--harness").unwrap_or_else(|| "claude-code".into());
        let skipped = json!({
            "harness": "codex",
            "status": "skipped",
            "available": false,
            "exit_code": null,
            "structured": null,
            "schema_valid": null,
            "schema_attempts": null,
            "schema_error": null,
            "error": "`codex` not found on PATH; harness skipped. Install it: npm install -g @openai/codex",
        });
        // `fallback.ran` names a harness only when one actually produced a
        // verdict; if the fell-through harness also failed (no structured output)
        // the whole chain failed and nothing ran. `LLMLINT_MOCK_FALLBACK_NO_RAN`
        // drops the name even on success, exercising llmlint's defensive
        // "first result that answered" path.
        let produced_output = result.get("structured").is_some_and(|s| !s.is_null());
        let ran = if produced_output && !flag("LLMLINT_MOCK_FALLBACK_NO_RAN") {
            Value::String(winner)
        } else {
            Value::Null
        };
        json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "fallback": {
                "ran": ran,
                "fell_through": [{ "harness": "codex", "reason": "not-installed" }],
            },
            "results": [skipped, result],
        })
    } else {
        json!({
            "schema_version": "0.1",
            "oneharness_version": "mock",
            "results": [result],
        })
    };
    if let Some(dir) = env::var_os("LLMLINT_MOCK_HISTORY") {
        match record_session(Path::new(&dir), &args, &harness, &report) {
            Ok(file) => report["history_file"] = json!(file),
            Err(why) => {
                eprintln!("mock: recording a session under {}: {why}", dir.display());
                std::process::exit(2);
            }
        }
    }
    println!("{}", serde_json::to_string(&report).unwrap());

    // A real run exits 0 on ok/skipped, 1 otherwise; mirror that loosely.
    let ok = !(fail_schema || flag("LLMLINT_MOCK_NO_STRUCTURED") || flag("LLMLINT_MOCK_DEFERRED"));
    std::process::exit(if ok { 0 } else { 1 });
}
