//! `llmlint fingerprint`: one stable SHA-256 digest of everything that decides a
//! `lint` verdict — llmlint's version, the effective merged config (remote
//! plugins as the versions actually fetched), the prompt template in force, and
//! the oneharness configuration and version the judge would run under — so a
//! cache can replay a verdict only for the judge that produced it.
//!
//! The material is resolved through the same code `lint` runs (config load, env
//! and CLI overlays, the oneharness config layers), then made checkout-free:
//! paths under the lint directory become relative, `HOME` becomes `~`, the
//! oneharness binary's path and every `source` annotation are dropped, and the
//! [`RECORDING_ONLY`] settings — which only record a run — are removed. The
//! report's domain entries ([`oneharness::DOMAIN_ENTRIES`]), its
//! `answer_settings`, and any entry a newer oneharness added that is not shaped
//! as a setting ([`oneharness::is_plain_entry`]) carry no `source` and are
//! hashed as reported, beside the collapsed settings. The
//! oneharness configuration comes from `oneharness config` itself; llmlint never
//! re-implements oneharness's resolution.
//!
//! `--judgment` digests a narrower material from the same resolution: the
//! llmlint side as above less llmlint's version and the oneharness config layers,
//! and on the oneharness side only the `answer_settings` it reports — the
//! settings that can change what the judge is asked or how it answers — so a
//! routing-only change (an account, a credential mask, an unreached variant, a
//! reordered chain, a moved file) or a new release leaves it unchanged. What it
//! keeps that the user may yet rule out is decided in [`JUDGMENT_COUNTS_MODEL`]
//! and [`JUDGMENT_COUNTS_VERSIONS`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::cli::{FingerprintArgs, OutputFormat};
use crate::commands::{ignores, lint};
use crate::domain::config::validate;
use crate::errors::{Error, Result};
use crate::io::{assets, configfs, env, files, oneharness};

/// Whose configuration a [`RECORDING_ONLY`] setting belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// llmlint's effective config; the path is into its serialized form.
    Llmlint,
    /// `oneharness config`'s report; the path is a top-level field.
    Oneharness,
}

/// Settings that only record a run and cannot change a verdict, left out of the
/// digest so a per-run or per-host recording choice (an orchestrator's run labels,
/// a history directory outside the checkout) never changes it. llmlint's paths
/// also cover their `LLMLINT_HISTORY_*` env overrides, which fold into the config
/// (`LLMLINT_NO_HISTORY` never reaches it). The `fingerprint` help and the README
/// name the same set.
pub const RECORDING_ONLY: &[(Owner, &str)] = &[
    (Owner::Llmlint, "history.enabled"),
    (Owner::Llmlint, "history.max_runs"),
    (Owner::Llmlint, "history.diffs"),
    (Owner::Llmlint, "history.dir"),
    (Owner::Llmlint, "history.discovery"),
    (Owner::Oneharness, "history"),
    (Owner::Oneharness, "history_dir"),
    (Owner::Oneharness, "history_pointer_file"),
    (Owner::Oneharness, "history_labels"),
];

/// Whether a candidate's `model` in oneharness's `answer_settings` is part of the
/// `--judgment` digest: the one place that choice is made, so a ruling that a
/// model change keeps a past verdict standing flips only this. (llmlint's own
/// `--model` and `oneharness.model` stay in its configuration either way.)
pub const JUDGMENT_COUNTS_MODEL: bool = true;

/// Whether llmlint's own version and the oneharness binary's version are part of
/// the `--judgment` digest: the one place that choice is made. Left out, a release
/// of either that changes no setting and no prompt keeps a past verdict standing.
pub const JUDGMENT_COUNTS_VERSIONS: bool = false;

/// Which digest `llmlint fingerprint` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Digest {
    /// The replay key: everything that decides a verdict, routing included.
    Full,
    /// `--judgment`: what the judge is asked and what can change its answer.
    Judgment,
}

pub fn run(args: FingerprintArgs) -> Result<i32> {
    let format = args.format;
    let digest_kind = if args.judgment {
        Digest::Judgment
    } else {
        Digest::Full
    };
    let (digest, oneharness_files) = compute(args.into_lint_args(), digest_kind)?;
    match format {
        OutputFormat::Human => println!("{digest}"),
        OutputFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "fingerprint": digest,
                "oneharness_config_files": oneharness_files,
            }))
            .map_err(|e| Error::Io(format!("serializing the fingerprint report: {e}")))?
        ),
    }
    Ok(0)
}

/// The files `oneharness config` reports it read: its `config_files` list less
/// the `environment` pseudo-entry (the `ONEHARNESS_*` overrides, which are no
/// file). Each is an absolute path, as oneharness reports a file it read; one
/// that is not is refused, never passed on as a path a reader would resolve
/// against its own directory. (That the list holds strings is checked where the
/// report is read.)
fn oneharness_files(report: &Value) -> Result<Vec<String>> {
    let malformed = |what: String| {
        Error::HarnessConfig(format!(
            "`oneharness config` reported {what}; upgrade oneharness"
        ))
    };
    let listed = report
        .get("config_files")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("no `config_files` list".to_string()))?;
    listed
        .iter()
        .map(|file| {
            file.as_str()
                .ok_or_else(|| malformed(format!("the config file {file}, which is not a path")))
        })
        .filter(|file| !matches!(file, Ok(f) if *f == oneharness::ENVIRONMENT_ENTRY))
        .map(|file| {
            let file = file?;
            if Path::new(file).is_absolute() {
                Ok(file.to_string())
            } else {
                Err(Error::HarnessConfig(format!(
                    "`oneharness config` reported the config file {file:?}, which is not an \
                     absolute path; upgrade oneharness"
                )))
            }
        })
        .collect()
}

/// Resolve the judge a `lint` with `args` would run and digest it.
fn compute(args: crate::cli::LintArgs, digest_kind: Digest) -> Result<(String, Vec<String>)> {
    let cwd = lint::resolve_cwd(&args.cwd)?;
    let loaded = configfs::load_with_targets(&args.config, &cwd, &[])?;
    let mut scopes = loaded.scopes;
    let mut config = loaded.config;
    validate(&config)?;
    let pre_files = config.files.clone();
    env::apply_overrides(&mut config)?;
    lint::apply_cli_overrides(&mut config, &args)?;
    // An env-set placeholder pattern is refused as `lint` refuses it: there is
    // no judge to describe for a run `lint` would not start.
    config.rationale_placeholder_refusal()?;
    if config.files != pre_files {
        ignores::retarget_session_scopes(&mut scopes, &cwd, &config.files);
    }

    // The oneharness side: the binary resolved exactly as `lint` resolves it,
    // its version, and the configuration it would resolve for the judge run.
    let oh_files = lint::resolve_oneharness_config(&args, &config);
    for file in &oh_files {
        std::fs::File::open(file).map_err(|e| {
            Error::HarnessConfig(format!(
                "cannot read the oneharness config {}: {e}; fix or remove it (it is named \
                 by `oneharness.config`, LLMLINT_ONEHARNESS_CONFIG or --oneharness-config)",
                file.display()
            ))
        })?;
    }
    let bin = args
        .oneharness_bin
        .clone()
        .or_else(|| config.oneharness.bin.clone());
    let client = oneharness::Client::new(bin.as_deref());
    // The same floor `lint` enforces: a oneharness `lint` would refuse has no
    // judge to describe.
    let oh_version = client.check_min_version()?;
    oneharness::Client::check_layered_config_version(&oh_version, oh_files.len())?;
    let oh_config = client.resolved_config(&cwd, &oh_files)?;
    let oneharness_files = oneharness_files(&oh_config)?;

    // The llmlint side: the effective config, with each default made explicit
    // (so a changed built-in default reads as a change, and a setting spelled
    // out at its default is the same judge as one left unset) and each setting
    // that has already been resolved hashed as its result rather than as how it
    // was spelled: the plugin specs are their merged rules plus the resolved
    // versions below, and the oneharness config layers are the one ordered list
    // `lint` forwards — whether a layer came from the config, the env or a flag.
    config.rationales = Some(config.rationales_default());
    config.rationale_placeholder_pattern = Some(config.rationale_placeholder_pattern().to_string());
    config.unknown_rule_ignores = Some(config.unknown_rule_ignores.unwrap_or_default());
    config.plugins.clear();
    config.oneharness.config.clear();
    let layers: Vec<String> = oh_files.iter().map(|f| files::to_slash(f)).collect();
    config.prompt_template = Some(
        config
            .prompt_template
            .clone()
            .unwrap_or_else(|| assets::DEFAULT_TEMPLATE.to_string()),
    );
    config.max_prompt_chars = std::num::NonZeroU64::new(config.max_prompt_chars() as u64);
    config.oneharness.bin = None;
    // Written for people: no judge is told of it.
    for rule in &mut config.rules {
        rule.metadata = None;
    }
    let mut config_value =
        serde_json::to_value(&config).map_err(|e| Error::Io(format!("serializing config: {e}")))?;
    let (mut oh_value, answer_settings) = judge_settings(oh_config);
    for (owner, path) in RECORDING_ONLY {
        match owner {
            Owner::Llmlint => remove_path(&mut config_value, path),
            Owner::Oneharness => remove_path(&mut oh_value, path),
        }
    }

    // A rule rooted at one directory hashes as that one scope (the shape every
    // earlier digest used, so a single-scope config keeps its fingerprint); a
    // rule set several subtrees include hashes as the list of its scopes.
    let scope_value = |scope: &configfs::RuleScope| {
        json!({
            "dir": files::to_slash(scope.dir.strip_prefix(&cwd).unwrap_or(&scope.dir)),
            "files": scope.files,
        })
    };
    let scopes: BTreeMap<String, Value> = scopes
        .iter()
        .map(|(rule, all)| {
            let value = match all.as_slice() {
                [one] => scope_value(one),
                many => Value::Array(many.iter().map(scope_value).collect()),
            };
            (rule.clone(), value)
        })
        .collect();
    let plugins: Vec<Value> = loaded
        .plugins
        .iter()
        .map(|p| {
            json!({
                "url": p.url,
                "pin": p.resolved.pin().map(ToString::to_string),
                "version": p.resolved.version().map(ToString::to_string),
            })
        })
        .collect();

    let mut material = match digest_kind {
        Digest::Full => json!({
            "llmlint": env!("CARGO_PKG_VERSION"),
            "config": config_value,
            "scopes": scopes,
            "plugins": plugins,
            "oneharness": { "version": oh_version, "layers": layers, "config": oh_value },
        }),
        Digest::Judgment => {
            let answer = answer_settings.ok_or_else(|| Error::OneharnessLacksAnswerSettings {
                found: oh_version.clone(),
                required: oneharness::format_version(oneharness::ANSWER_SETTINGS_MIN_VERSION),
            })?;
            let mut material = json!({
                "config": config_value,
                "scopes": scopes,
                "plugins": plugins,
                "answer_settings": judged_answer_settings(answer, JUDGMENT_COUNTS_MODEL),
            });
            if JUDGMENT_COUNTS_VERSIONS {
                material["llmlint"] = json!(env!("CARGO_PKG_VERSION"));
                material["oneharness"] = json!(oh_version);
            }
            material
        }
    };
    relativize(&mut material, &replacements(&cwd));
    let bytes = serde_json::to_vec(&canonical(material))
        .map_err(|e| Error::Io(format!("serializing fingerprint material: {e}")))?;
    Ok((
        hex(ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()),
        oneharness_files,
    ))
}

/// The judge a `oneharness config` report resolves, as the digests hold it:
/// every `{value, source}` setting collapsed to its value, without the
/// `config_files` it read, and oneharness's `answer_settings` (reported from
/// 0.38.2; `None` before) beside it. The plain entries
/// ([`oneharness::is_plain_entry`]) are hashed as reported rather than
/// collapsed: a changed domain declaration or replacement changes what a run
/// does, and so may an entry a newer oneharness added that llmlint does not
/// know. The full digest hashes such an entry verbatim (canonical and
/// host-relative like the rest), so it costs at worst a re-review once, never a
/// stale pass; it already moves with the oneharness version anyway, so an
/// upgrade adds no churn. `--judgment` reads only `answer_settings`,
/// oneharness's own account of what can change an answer, so an unknown entry
/// never reaches it.
fn judge_settings(mut report: Value) -> (Value, Option<Value>) {
    let plain_entries: Map<String, Value> = match report.as_object_mut() {
        Some(fields) => {
            let plain: Vec<String> = fields
                .iter()
                .filter(|(k, v)| oneharness::is_plain_entry(k, v))
                .map(|(k, _)| k.clone())
                .collect();
            plain
                .into_iter()
                .filter_map(|k| fields.remove(&k).map(|v| (k, v)))
                .collect()
        }
        None => Map::new(),
    };
    let answer_settings = plain_entries.get(oneharness::ANSWER_SETTINGS).cloned();
    let mut settings = without_sources(report);
    if let Value::Object(map) = &mut settings {
        map.remove("config_files");
        map.extend(plain_entries);
    }
    (settings, answer_settings)
}

/// oneharness's `answer_settings` as the `--judgment` digest holds it: as
/// reported (oneharness has already deduplicated and ordered the candidates),
/// or, without `counts_model` ([`JUDGMENT_COUNTS_MODEL`]), with each candidate's
/// `model` dropped and the candidates that leaves alike collapsed to one, so a
/// chain over two models of one harness hashes as the one harness it is then.
fn judged_answer_settings(mut answer: Value, counts_model: bool) -> Value {
    if counts_model {
        return answer;
    }
    if let Some(candidates) = answer.get_mut("candidates").and_then(Value::as_array_mut) {
        let mut kept: BTreeMap<String, Value> = BTreeMap::new();
        for mut candidate in candidates.drain(..) {
            if let Some(fields) = candidate.as_object_mut() {
                fields.remove("model");
            }
            let candidate = canonical(candidate);
            kept.insert(candidate.to_string(), candidate);
        }
        candidates.extend(kept.into_values());
    }
    answer
}

/// Collapse oneharness's `{value, source}` annotations to their values: where a
/// setting came from is a path on this host, not part of the judge.
// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] the `{value, source}` shape is the released oneharness's `config` report, which publishes no schema; `Client::resolved_config` admits only reports of this shape, and `fingerprint_reads_the_real_harness_configuration` (the real-oneharness tier, `just test-oneharness`) reconciles both against the released binary
fn without_sources(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            if map.len() == 2 && map.contains_key("value") && map.contains_key("source") {
                return without_sources(map["value"].clone());
            }
            Value::Object(
                map.into_iter()
                    .map(|(k, v)| (k, without_sources(v)))
                    .collect::<Map<_, _>>(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(without_sources).collect()),
        other => other,
    }
}
// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

/// `value` with every object's keys in sorted order, so the bytes hashed never
/// depend on the order a setting was inserted, merged or removed in (objects keep
/// insertion order here, and removing a key reorders the rest).
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> =
                map.into_iter().map(|(k, v)| (k, canonical(v))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

/// Remove the value at a dotted `path` from a JSON object, if present.
/// A parent object the removal leaves empty is removed too, so a setting that
/// was never set and one whose every field was removed hash the same.
fn remove_path(value: &mut Value, path: &str) {
    let Value::Object(map) = value else { return };
    match path.split_once('.') {
        None => {
            map.remove(path);
        }
        Some((head, rest)) => {
            let Some(child) = map.get_mut(head) else {
                return;
            };
            remove_path(child, rest);
            if child.as_object().is_some_and(Map::is_empty) {
                map.remove(head);
            }
        }
    }
}

/// The host-specific prefixes to rewrite, longest first: the lint directory
/// (as given and canonical, in native and forward-slash spelling) becomes `.`,
/// and the home directory becomes `~`.
fn replacements(cwd: &Path) -> Vec<(String, String)> {
    let mut dirs: Vec<(PathBuf, &str)> = Vec::new();
    for dir in [
        Some(cwd.to_path_buf()),
        std::path::absolute(cwd).ok(),
        cwd.canonicalize().ok(),
    ]
    .into_iter()
    .flatten()
    {
        dirs.push((dir, "."));
    }
    for var in ["HOME", "USERPROFILE"] {
        if let Some(home) = std::env::var_os(var).filter(|h| !h.is_empty()) {
            let home = PathBuf::from(home);
            if let Ok(canonical) = home.canonicalize() {
                dirs.push((canonical, "~"));
            }
            dirs.push((home, "~"));
        }
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (dir, to) in dirs {
        let native = dir
            .to_string_lossy()
            .trim_end_matches(['/', '\\'])
            .to_string();
        // A relative or root path is no prefix worth rewriting.
        if native.len() <= 1 || !dir.is_absolute() {
            continue;
        }
        for from in [native.clone(), native.replace('\\', "/")] {
            if !out.iter().any(|(f, _)| *f == from) {
                out.push((from, to.to_string()));
            }
        }
    }
    out.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));
    out
}

/// Rewrite every string in `value` that contains a host-specific prefix.
fn relativize(value: &mut Value, prefixes: &[(String, String)]) {
    match value {
        Value::String(s) => {
            for (from, to) in prefixes {
                if s.contains(from.as_str()) {
                    *s = replace_dir(s, from, to);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| relativize(v, prefixes)),
        Value::Object(map) => map.values_mut().for_each(|v| relativize(v, prefixes)),
        _ => {}
    }
}

/// Replace each occurrence of the directory `from` in `s` with `to`, but only
/// where it is a whole path prefix — followed by a separator or the end — so a
/// sibling like `/work/treeish` is not taken for `/work/tree`.
fn replace_dir(s: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(from) {
        let after = &rest[i + from.len()..];
        out.push_str(&rest[..i]);
        if after.is_empty() || after.starts_with(['/', '\\']) {
            out.push_str(to);
        } else {
            out.push_str(from);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `oneharness config --cwd <dir> --format json`, captured verbatim from
    /// each released oneharness for one judge directory
    /// (`tests/fixtures/oneharness_config/README.md`): the multi-file floor,
    /// the last release before `answer_settings`, and the first with it.
    const REPORTS: [(&str, &str); 3] = [
        (
            "0.18.0",
            include_str!("../../tests/fixtures/oneharness_config/0.18.0.json"),
        ),
        (
            "0.38.0",
            include_str!("../../tests/fixtures/oneharness_config/0.38.0.json"),
        ),
        (
            "0.38.2",
            include_str!("../../tests/fixtures/oneharness_config/0.38.2.json"),
        ),
    ];

    /// Each release's report, admitted as `Client::resolved_config` admits it
    /// and read into the judge the digests hash.
    fn read(version: &str, raw: &str) -> (Vec<String>, Value, Option<Value>) {
        let report: Value = serde_json::from_str(raw).unwrap();
        if let Err(problem) = oneharness::config_report_problem(&report) {
            panic!("oneharness {version}'s report was refused: {problem}");
        }
        // Captured on Linux, so its paths are absolute only on Unix, where
        // `oneharness_files` is held to them; elsewhere they are read as listed.
        let files = if cfg!(unix) {
            oneharness_files(&report).unwrap()
        } else {
            serde_json::from_value(report["config_files"].clone()).unwrap()
        };
        let (settings, answer) = judge_settings(report);
        (files, settings, answer)
    }

    #[test]
    fn every_released_report_within_the_floor_resolves_the_same_judge() {
        let dir = "/tmp/ohcmp/judge";
        for (version, raw) in REPORTS {
            let (files, settings, _) = read(version, raw);
            assert_eq!(
                files,
                [
                    format!("{dir}/harness/base.toml"),
                    format!("{dir}/oneharness.toml")
                ],
                "{version}"
            );
            assert_eq!(settings["model"], "base-model", "{version}");
            assert_eq!(settings["mode"], "read-only", "{version}");
            assert_eq!(
                settings["harnesses"],
                json!(["claude-code", "codex"]),
                "{version}"
            );
        }

        // 0.38.2 added `answer_settings` beside an unchanged report (its
        // `schema_version` stayed 0.20): every setting llmlint hashes reads as
        // 0.38.0's did, and the new entry agrees with them.
        let (_, before, none) = read(REPORTS[1].0, REPORTS[1].1);
        let (_, mut after, answer) = read(REPORTS[2].0, REPORTS[2].1);
        assert_eq!(none, None);
        after
            .as_object_mut()
            .unwrap()
            .remove(oneharness::ANSWER_SETTINGS);
        assert_eq!(after, before);
        let candidates = answer.expect("0.38.2 reports answer_settings")["candidates"].clone();
        // Every entry a released report carries is one llmlint classifies: a
        // known setting, metadata, or a known plain entry. A release that adds
        // one shows up here when its report is captured.
        for (version, raw) in REPORTS {
            let report: Value = serde_json::from_str(raw).unwrap();
            for key in report.as_object().unwrap().keys() {
                let known = oneharness::KNOWN_SETTINGS.contains(&key.as_str())
                    || oneharness::METADATA_ENTRIES.contains(&key.as_str())
                    || oneharness::DOMAIN_ENTRIES.contains(&key.as_str())
                    || key == oneharness::ANSWER_SETTINGS;
                assert!(
                    known,
                    "oneharness {version} reports `{key}`, which llmlint does not classify"
                );
            }
        }
        let reached: Vec<(&str, &str, &str)> = candidates
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["harness"].as_str().unwrap(),
                    c["model"].as_str().unwrap(),
                    c["settings"]["mode"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            reached,
            [
                ("claude-code", "base-model", "read-only"),
                ("codex", "base-model", "read-only")
            ]
        );
    }

    #[test]
    fn an_entry_llmlint_does_not_know_is_read_and_hashed_as_reported() {
        // 0.38.2's captured report, as a newer release might extend it: a plain
        // entry and a setting-shaped one, neither of which llmlint knows.
        let (_, base, base_answer) = read(REPORTS[2].0, REPORTS[2].1);
        let mut extended: Value = serde_json::from_str(REPORTS[2].1).unwrap();
        let policy = json!({"retries": 3, "notes": [{"value": 1, "source": "x"}]});
        extended["run_policy"] = policy.clone();
        extended["new_flag"] = json!({"value": true, "source": "/tmp/ohcmp/judge/oneharness.toml"});
        let (_, mut settings, answer) = read("0.38.2 extended", &extended.to_string());
        assert_eq!(answer, base_answer, "the judgment material is untouched");
        // The plain entry is hashed verbatim (a `{value, source}` inside it is
        // not collapsed); the setting-shaped one as its value, like any setting.
        assert_eq!(settings["run_policy"], policy);
        assert_eq!(settings["new_flag"], json!(true));
        let fields = settings.as_object_mut().unwrap();
        fields.remove("run_policy");
        fields.remove("new_flag");
        assert_eq!(settings, base, "every known setting reads as before");
    }

    #[test]
    fn sources_collapse_to_values_at_any_depth() {
        let v = json!({
            "model": {"value": "m", "source": "/abs/oneharness.toml"},
            "harness": {"codex": {"model": {"value": "x", "source": "default"}}},
            "env": {},
        });
        assert_eq!(
            without_sources(v),
            json!({"model": "m", "harness": {"codex": {"model": "x"}}, "env": {}})
        );
    }

    #[test]
    fn dotted_paths_are_removed_and_absent_ones_ignored() {
        let mut v = json!({"history": {"dir": "d", "enabled": true}, "rules": []});
        remove_path(&mut v, "history.dir");
        remove_path(&mut v, "nope.deeper");
        remove_path(&mut v, "history_labels");
        assert_eq!(v, json!({"history": {"enabled": true}, "rules": []}));
        // Emptied by the removal, the parent goes too.
        remove_path(&mut v, "history.enabled");
        assert_eq!(v, json!({"rules": []}));
    }

    #[test]
    fn host_prefixes_become_relative() {
        let mut v = json!({"a": "/work/tree/oneharness.toml", "b": ["file:///work/tree/p.yml"], "c": "/work/treeish"});
        relativize(&mut v, &[("/work/tree".to_string(), ".".to_string())]);
        assert_eq!(v["a"], "./oneharness.toml");
        assert_eq!(v["b"][0], "file://./p.yml");
        assert_eq!(v["c"], "/work/treeish");
    }

    #[test]
    fn the_help_and_readme_name_every_recording_only_setting() {
        use clap::CommandFactory;
        let mut cmd = crate::cli::Cli::command();
        let help = cmd
            .find_subcommand_mut("fingerprint")
            .unwrap()
            .render_long_help()
            .to_string();
        let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
        let readme = include_str!("../../README.md");
        for (_, path) in RECORDING_ONLY {
            assert!(
                help.contains(&format!("`{path}`")),
                "help omits {path}:\n{help}"
            );
            assert!(readme.contains(&format!("`{path}`")), "README omits {path}");
        }
    }

    #[test]
    fn canonical_json_is_independent_of_key_order() {
        let a = canonical(json!({"b": 1, "a": {"y": [{"q": 1, "p": 2}], "x": 0}}));
        let b = canonical(json!({"a": {"x": 0, "y": [{"p": 2, "q": 1}]}, "b": 1}));
        assert_eq!(a.to_string(), b.to_string());
        assert_eq!(a.to_string(), r#"{"a":{"x":0,"y":[{"p":2,"q":1}]},"b":1}"#);
    }

    #[test]
    fn a_model_ruled_out_of_the_judgment_drops_and_merges_candidates() {
        let answer = json!({"candidates": [
            {"harness": "codex", "model": "a", "settings": {"mode": "plan"}},
            {"harness": "codex", "model": "b", "settings": {"mode": "plan"}},
            {"harness": "claude-code", "model": null, "settings": {"mode": "plan"}},
        ]});
        assert_eq!(judged_answer_settings(answer.clone(), true), answer);
        assert_eq!(
            judged_answer_settings(answer, false),
            json!({"candidates": [
                {"harness": "claude-code", "settings": {"mode": "plan"}},
                {"harness": "codex", "settings": {"mode": "plan"}},
            ]})
        );
    }

    #[test]
    fn hex_is_lowercase_and_two_digits_per_byte() {
        assert_eq!(hex(&[0, 0xab, 0x0f]), "00ab0f");
    }
}
