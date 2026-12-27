//! Drift gate for what this repository *releases*, and the contract of the probe
//! that answers what a registry currently serves for it.
//!
//! A consumer that sequences work across repositories holds a dependent task
//! until the artifact it depends on is released. `release-targets.toml` at the
//! repository root is this repository's declaration of those artifacts and
//! `scripts/release-probe.sh` answers what a registry serves for each one.
//!
//! The declaration is written against the **canonical release-target schema**,
//! defined once in `docs/contract.md` of github.com/nickderobertis/onevcs;
//! [`schema`] restates it as a reader that refuses, so a dropped field or a
//! malformed identifier fails here rather than reaching a consumer that cannot
//! read it. That restatement is reconciled against the canonical implementation
//! (onevcs's `crates/onevcs/src/declaration.rs` and `releases.rs`) by the
//! `#[ignore]`-d network test
//! [`the_restated_schema_matches_the_canonical_definition`].
//!
//! The declaration is also the thing that goes stale silently, so this suite
//! never trusts it: it derives the published set from the *real* release
//! configuration — the workflows and the manifests they publish from — and fails
//! in both directions.
//!
//! The probe's answers are proven by driving the real script against a local
//! stand-in registry (the script honours a base-URL override). The one test that
//! reads the public registries is `#[ignore]`-d so the gate stays offline; run
//! it with `just test-release-targets`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use schema::Declaration;

// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] the schema is onevcs's, so its only authoritative copy is upstream; reconciling against it reads onevcs over the network, which AGENTS.md and this project keep in the `network` target (the Release targets workflow, on a change to what it reads and weekly) rather than the offline gate
/// The canonical release-target schema (`schema_version = 2`, the npm scoped form),
/// as a reader that refuses. Deliberately narrow: the keys, alphabets, and
/// document-level refusals the canonical contract fixes, and nothing beside them.
mod schema {
    use std::collections::BTreeSet;

    use serde::Deserialize;

    /// The schema version release-targets.toml declares, the newest whose keys
    /// this gate knows. Version 2 moved which names an identifier can spell (npm's
    /// `@scope/name`) and no key, so versions 1 and 2 share one key set.
    pub const SCHEMA_VERSION: i64 = 2;
    /// The oldest schema version this gate reads.
    pub const OLDEST_SCHEMA_VERSION: i64 = 1;
    pub const MAX_PROSE: usize = 400;
    pub const MAX_IDENTIFIER: usize = 128;
    pub const MAX_TARGET_NAME: usize = 64;

    pub const TOP_LEVEL_KEYS: [&str; 4] = ["schema_version", "probe", "target", "retired"];
    pub const TARGET_KEYS: [&str; 6] = ["id", "name", "what", "published_by", "manifest", "covers"];
    pub const RETIRED_KEYS: [&str; 2] = ["id", "why"];

    /// What one repository publishes, as its `release-targets.toml` declares it.
    #[derive(Debug, Deserialize)]
    pub struct Declaration {
        pub schema_version: i64,
        #[serde(default)]
        pub probe: Option<String>,
        #[serde(rename = "target", default)]
        pub targets: Vec<DeclaredTarget>,
        #[serde(rename = "retired", default)]
        pub retired: Vec<RetiredArtifact>,
    }

    /// One consumable artifact: something a dependent names to depend on it.
    #[derive(Debug, Deserialize)]
    pub struct DeclaredTarget {
        /// `<registry>:<name>`, where `<name>` is exactly what that registry serves.
        pub id: String,
        /// The short name a consumer's plan waits on this target by.
        pub name: String,
        pub what: String,
        /// The workflow and job that publish it.
        pub published_by: String,
        #[serde(default)]
        pub manifest: Option<String>,
        #[serde(default)]
        pub covers: Vec<String>,
    }

    /// Something this repository once published and does not publish again.
    #[derive(Debug, Deserialize)]
    pub struct RetiredArtifact {
        pub id: String,
        pub why: String,
    }

    /// Read one declaration's text, or say what is wrong with it.
    pub fn parse(document: &str, origin: &str) -> Result<Declaration, String> {
        let value: toml::Value = toml::from_str(document)
            .map_err(|e| format!("the release declaration at {origin} is not TOML: {e}"))?;
        let Some(declared) = value
            .get("schema_version")
            .and_then(toml::Value::as_integer)
        else {
            return Err(format!(
                "the release declaration at {origin} declares no schema_version"
            ));
        };
        if declared < OLDEST_SCHEMA_VERSION {
            return Err(format!(
                "the release declaration at {origin} declares schema_version {declared}; this \
                 gate reads schema_version {OLDEST_SCHEMA_VERSION} and newer"
            ));
        }
        // A later schema's keys are read leniently; at a version this gate knows,
        // a misspelled key is refused rather than read as an absent one.
        if declared <= SCHEMA_VERSION {
            refuse_unknown_keys(&value, origin, declared)?;
        }
        let declaration: Declaration = toml::from_str(document).map_err(|e| {
            format!(
                "the release declaration at {origin} is not the shape schema_version \
                 {declared} declares: {e}"
            )
        })?;
        validate(&declaration)
            .map_err(|e| format!("the release declaration at {origin} is refused: {e}"))?;
        Ok(declaration)
    }

    fn refuse_unknown_keys(
        document: &toml::Value,
        origin: &str,
        declared: i64,
    ) -> Result<(), String> {
        let unknown = |table: &str, key: &str| {
            format!(
                "the release declaration at {origin} names {key:?} in {table}, which \
                 schema_version {declared} does not declare"
            )
        };
        let top = document
            .as_table()
            .ok_or_else(|| format!("the release declaration at {origin} is not a table"))?;
        for key in top.keys() {
            if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
                return Err(unknown("the document", key));
            }
        }
        for (array, keys) in [("target", &TARGET_KEYS[..]), ("retired", &RETIRED_KEYS[..])] {
            let entries = top.get(array).and_then(toml::Value::as_array);
            for (index, entry) in entries.into_iter().flatten().enumerate() {
                for key in entry.as_table().into_iter().flat_map(|t| t.keys()) {
                    if !keys.contains(&key.as_str()) {
                        return Err(unknown(&format!("[[{array}]] {}", index + 1), key));
                    }
                }
            }
        }
        Ok(())
    }

    /// `<registry>:<name>`: one colon, a lowercase registry word, and a name a
    /// registry serves (see [`is_served_name`]).
    fn registry_id(value: &str) -> Result<(), String> {
        if value.len() > MAX_IDENTIFIER {
            return Err(format!("the identifier {value:?} is too long"));
        }
        let Some((registry, name)) = value.split_once(':') else {
            return Err(format!(
                "the identifier {value:?} names no registry; spell it <registry>:<name>"
            ));
        };
        if registry.is_empty()
            || !registry
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(format!(
                "the identifier {value:?} names the registry {registry:?}, which is not one \
                 word of lowercase letters, digits, and '-'"
            ));
        }
        if !is_served_name(name) {
            return Err(format!(
                "the identifier {value:?} names {name:?}, which is not a name a registry serves"
            ));
        }
        Ok(())
    }

    /// Two forms, because npm serves two: the scoped `@scope/name`, decided in
    /// full once a name opens with `@` (so `@`, `@/cli`, `@scope/` and a second
    /// slash are refused), and a plain name in the alphabet every registry serves.
    fn is_served_name(name: &str) -> bool {
        match name.strip_prefix('@') {
            Some(scoped) => scoped
                .split_once('/')
                .is_some_and(|(scope, package)| is_name_segment(scope) && is_name_segment(package)),
            None => {
                name.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && name.chars().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/')
                    })
            }
        }
    }

    /// One half of a scoped name: the plain alphabet less `@` and `/`.
    fn is_name_segment(segment: &str) -> bool {
        segment.starts_with(|c: char| c.is_ascii_alphanumeric())
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    }

    fn target_name(value: &str) -> Result<(), String> {
        if value.is_empty()
            || value.len() > MAX_TARGET_NAME
            || !value.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(format!(
                "the target name {value:?} is not 1-{MAX_TARGET_NAME} letters, digits, '-', \
                 '_', or '.' starting with a letter or digit"
            ));
        }
        Ok(())
    }

    fn prose(value: &str) -> Result<(), String> {
        if value.trim().is_empty() {
            return Err("`what`, `published_by`, and `why` may not be blank".to_owned());
        }
        if value.len() > MAX_PROSE || value.chars().any(char::is_control) {
            return Err(format!(
                "the prose {value:?} is not one line of at most {MAX_PROSE} characters"
            ));
        }
        Ok(())
    }

    /// A path relative to the repository root, judged by its spelling alone.
    fn repository_path(value: &str) -> Result<(), String> {
        const SEPARATORS: [char; 2] = ['/', '\\'];
        let mut chars = value.chars();
        let drive = matches!(
            (chars.next(), chars.next()),
            (Some(drive), Some(':')) if drive.is_ascii_alphabetic()
        );
        if value.is_empty()
            || value.starts_with(SEPARATORS)
            || drive
            || value.split(SEPARATORS).any(|component| component == "..")
        {
            return Err(format!(
                "the path {value:?} is not a path inside the repository, relative to its root"
            ));
        }
        Ok(())
    }

    fn validate(declaration: &Declaration) -> Result<(), String> {
        if let Some(probe) = &declaration.probe {
            repository_path(probe)?;
        }
        if declaration.targets.is_empty() {
            return Err("it declares no [[target]]".to_owned());
        }
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut covered = BTreeSet::new();
        for target in &declaration.targets {
            let at = |e: String| format!("[[target]] {:?}: {e}", target.id);
            registry_id(&target.id).map_err(at)?;
            target_name(&target.name).map_err(at)?;
            prose(&target.what).map_err(at)?;
            prose(&target.published_by).map_err(at)?;
            if let Some(manifest) = &target.manifest {
                repository_path(manifest).map_err(at)?;
            }
            if !names.insert(target.name.as_str()) {
                return Err(at(format!(
                    "the short name {:?} is taken twice",
                    target.name
                )));
            }
            if !ids.insert(target.id.as_str()) {
                return Err(at("the identifier is declared twice".to_owned()));
            }
            for id in &target.covers {
                registry_id(id).map_err(at)?;
                if *id == target.id || !covered.insert(id.as_str()) {
                    return Err(at(format!("{id:?} is covered twice or covers itself")));
                }
            }
        }
        for retired in &declaration.retired {
            registry_id(&retired.id)?;
            prose(&retired.why)?;
            if ids.contains(retired.id.as_str()) {
                return Err(format!("{:?} is both a target and retired", retired.id));
            }
        }
        Ok(())
    }
}
// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

/// The repository root: this crate lives two levels below it
/// (`tests/release-targets/`), and every path the declaration names is
/// relative to the root.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

fn declaration_text() -> String {
    read(&repo_root().join("release-targets.toml"))
}

/// The real release configuration a published set is derived from.
struct ReleaseConfig {
    /// `(repo-relative workflow path, text)` for every workflow.
    workflows: Vec<(String, String)>,
    /// `(repo-relative path, text)` for every CI script a workflow step runs
    /// (`.github/scripts/*.sh`), so a publish inside one is still derived.
    scripts: Vec<(String, String)>,
    /// Repository files the derivation reads (manifests and release-plz
    /// configurations), by repo-relative path, as edited by a test; a path not
    /// here is read from the checkout.
    files: BTreeMap<String, String>,
}

impl ReleaseConfig {
    fn real() -> Self {
        let root = repo_root();
        let mut workflows: Vec<(String, String)> = fs::read_dir(root.join(".github/workflows"))
            .expect("reading .github/workflows")
            .map(|entry| entry.expect("workflow dir entry").path())
            .filter(|path| {
                matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("yml" | "yaml")
                )
            })
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (format!(".github/workflows/{name}"), read(&path))
            })
            .collect();
        workflows.sort();
        let mut scripts: Vec<(String, String)> = fs::read_dir(root.join(".github/scripts"))
            .expect("reading .github/scripts")
            .map(|entry| entry.expect("script dir entry").path())
            .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("sh"))
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (format!(".github/scripts/{name}"), read(&path))
            })
            .collect();
        scripts.sort();
        Self {
            workflows,
            scripts,
            files: BTreeMap::new(),
        }
    }

    /// A repository file the derivation reads, or an error naming it.
    fn file(&self, path: &str) -> Result<String, String> {
        if let Some(text) = self.files.get(path) {
            return Ok(text.clone());
        }
        fs::read_to_string(repo_root().join(path))
            .map_err(|e| format!("reading {path}, which a release step names: {e}"))
    }

    fn with_file(mut self, path: &str, edit: impl Fn(&str) -> String) -> Self {
        let text = self.file(path).unwrap();
        let edited = edit(&text);
        assert_ne!(edited, text, "the edit to {path} changed nothing");
        self.files.insert(path.to_owned(), edited);
        self
    }

    fn with_workflow(mut self, path: &str, edit: impl Fn(&str) -> String) -> Self {
        let entry = self
            .workflows
            .iter_mut()
            .find(|(p, _)| p == path)
            .unwrap_or_else(|| panic!("no workflow {path}"));
        let edited = edit(&entry.1);
        assert_ne!(edited, entry.1, "the edit to {path} changed nothing");
        entry.1 = edited;
        self
    }
}

/// Who publishes one registry-qualified artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Publisher {
    workflow: String,
    job: String,
    manifest: String,
    /// The registry-qualified artifacts published with it under its version (an
    /// npm launcher's platform packages), sorted.
    covers: Vec<String>,
}

/// One field of the `<key>: { ... }` entry of npm/packages.mjs's `PACKAGES`,
/// written as `field: '<value>',` on a line of its own.
fn npm_package_field(source: &str, key: &str, field: &str) -> Result<String, String> {
    let origin = "npm/packages.mjs";
    let start = source
        .find(&format!("\n  {key}: {{\n"))
        .or_else(|| source.find(&format!("\n  '{key}': {{\n")))
        .ok_or_else(|| format!("{origin} declares no package `{key}` in PACKAGES"))?;
    let entry = &source[start + 1..];
    let entry = &entry[..entry.find("\n  },").unwrap_or(entry.len())];
    entry
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix(&format!("{field}: '"))?
                .strip_suffix("',")
                .map(str::to_owned)
        })
        .ok_or_else(|| format!("{origin}'s `{key}` package has no `{field}: '...'`"))
}

/// The npm package a package.json names, and the platform packages its
/// `optionalDependencies` publish beside it, all registry-qualified.
fn npm_package(config: &ReleaseConfig, manifest: &str) -> Result<(String, Vec<String>), String> {
    let text = config.file(manifest)?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{manifest} is not JSON: {e}"))?;
    let name = json["name"]
        .as_str()
        .ok_or_else(|| format!("{manifest} has no \"name\""))?;
    let mut covers: Vec<String> = json["optionalDependencies"]
        .as_object()
        .into_iter()
        .flat_map(|deps| deps.keys())
        .map(|dep| format!("npm:{dep}"))
        .collect();
    covers.sort();
    Ok((format!("npm:{name}"), covers))
}

fn toml_field(document: &str, origin: &str, table: &str, key: &str) -> Option<String> {
    let value: toml::Value =
        toml::from_str(document).unwrap_or_else(|e| panic!("{origin} is not TOML: {e}"));
    value.get(table)?.get(key)?.as_str().map(str::to_owned)
}

/// `dir` joined to the repo-relative `path`, with `.` and `..` resolved.
fn joined(dir: &str, path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in dir.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The value following `flag` among `words`.
fn flag_value<'a>(words: &[&'a str], flag: &str) -> Option<&'a str> {
    words.windows(2).find(|w| w[0] == flag).map(|w| w[1])
}

/// The pyproject.toml of the SDK whose wheel `publisher`, a job publishing to PyPI,
/// downloads: the one whose Nx `build` writes the folder the artifact of that name
/// was uploaded from. `None` for a job publishing wheels maturin built.
fn sdk_wheel(
    config: &ReleaseConfig,
    jobs: &serde_json::Map<String, serde_json::Value>,
    publisher: &serde_json::Value,
) -> Result<Option<String>, String> {
    let artifact = |job: &serde_json::Value, action: &str| -> Vec<serde_json::Value> {
        let steps = job["steps"].as_array().into_iter().flatten();
        steps
            .filter(|step| step["uses"].as_str().is_some_and(|u| u.starts_with(action)))
            .map(|step| step["with"].clone())
            .collect()
    };
    let downloads = artifact(publisher, "actions/download-artifact@");
    let [download] = &downloads[..] else {
        return Err("a job publishing to PyPI downloads no one artifact".to_owned());
    };
    let Some(name) = download["name"].as_str() else {
        return Ok(None);
    };
    let uploaded = jobs
        .values()
        .flat_map(|job| artifact(job, "actions/upload-artifact@"))
        .find(|with| with["name"] == name)
        .and_then(|with| with["path"].as_str().map(str::to_owned))
        .ok_or_else(|| format!("no job uploads the artifact {name:?}"))?;
    let folder = uploaded.trim_end_matches("/*.whl");
    let written = format!("{{workspaceRoot}}/{folder}");
    for project in ["sdks/python", "llmlint-test/sdks/python"] {
        let text = config.file(&format!("{project}/project.json"))?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut outputs = json["targets"]["build"]["outputs"].as_array().into_iter();
        if outputs.any(|outputs| outputs.contains(&written.as_str().into())) {
            return Ok(Some(format!("{project}/pyproject.toml")));
        }
    }
    Err(format!(
        "no Python SDK's build writes {folder}, which is published"
    ))
}

type Jobs = serde_json::Map<String, serde_json::Value>;

/// The steps of `job` using `action`, each with what it is given.
fn using<'a>(
    job: &'a serde_json::Value,
    action: &'a str,
) -> impl Iterator<Item = &'a serde_json::Value> {
    let steps = job["steps"].as_array().into_iter().flatten();
    steps
        .filter(move |step| step["uses"].as_str().is_some_and(|u| u.starts_with(action)))
        .map(|step| &step["with"])
}

/// The folder of this repository that a `node <folder>/release/stage.mjs <kind> --out
/// <out>` step lays out as `out`, or `out` itself where none does.
fn laid_out_from(jobs: &Jobs, out: &str) -> String {
    let steps = jobs
        .values()
        .flat_map(|job| job["steps"].as_array().into_iter().flatten());
    for step in steps {
        let words: Vec<&str> = step["run"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        for run in words.windows(5) {
            if let ["node", script, _, "--out", to] = run {
                if let Some(folder) = script.strip_suffix("/release/stage.mjs") {
                    if *to == out {
                        return folder.to_owned();
                    }
                }
            }
        }
    }
    out.to_owned()
}

/// The folder of this repository whose crate `publisher` publishes: the one laid out as
/// the artifact it downloads, or `dir`, where its step runs, where it downloads none.
fn crate_folder(jobs: &Jobs, publisher: &serde_json::Value, dir: &str) -> String {
    let Some(name) = using(publisher, "actions/download-artifact@")
        .next()
        .and_then(|with| with["name"].as_str())
    else {
        return dir.to_owned();
    };
    jobs.values()
        .flat_map(|job| using(job, "actions/upload-artifact@"))
        .find(|with| with["name"] == name)
        .and_then(|with| with["path"].as_str())
        .map_or(dir.to_owned(), |path| laid_out_from(jobs, path))
}

/// The folders whose wheels `publisher` publishes: where maturin builds in the jobs that
/// upload what its download's pattern takes.
fn wheel_folders(jobs: &Jobs, publisher: &serde_json::Value) -> BTreeSet<String> {
    let taken: Vec<&str> = using(publisher, "actions/download-artifact@")
        .filter_map(|with| with["pattern"].as_str()?.strip_suffix('*'))
        .collect();
    jobs.values()
        .filter(|job| {
            using(job, "actions/upload-artifact@").any(|with| {
                let name = with["name"].as_str().unwrap_or("");
                taken.iter().any(|prefix| name.starts_with(prefix))
            })
        })
        .flat_map(|job| using(job, "PyO3/maturin-action"))
        .map(|with| laid_out_from(jobs, with["working-directory"].as_str().unwrap_or("")))
        .collect()
}

/// The registry-qualified artifacts the workflows publish, derived from the real
/// release configuration rather than an inventory transcribed into this test:
///
/// * crates.io — a `cargo publish` step (not `--dry-run`) publishes the
///   `[package] name` of the Cargo.toml in the directory it runs in (its
///   `working-directory`, else the job's default, else the root), or of the folder
///   a `stage.mjs` laid out as the artifact its job downloads; so does a
///   `release-plz release` step, from its `--manifest-path` (else Cargo.toml),
///   unless its `--config` (else release-plz.toml) sets `publish = false`.
/// * PyPI — a `pypa/gh-action-pypi-publish` step publishes the `[project] name`
///   of the pyproject.toml its wheels are built from (the directory of the
///   `PyO3/maturin-action` steps whose artifacts it downloads, or the folder laid
///   out as that), or, where it uploads the
///   artifact of an SDK's build (`dist/python/<name>`), of the `sdks/python` project
///   whose `build` writes there.
/// * npm — a `node npm/publish.mjs <key>` step publishes the package
///   npm/packages.mjs's `PACKAGES.<key>` stamps from its `template`'s
///   package.json, versioned from its `cargo` manifest, with the platform
///   packages that package.json's `optionalDependencies` name; a bare `npm
///   publish` step publishes the package.json in the directory it runs in.
///
/// Any other registry-publishing command is an error: a kind of artifact this
/// gate does not derive has to be derived and declared, not shipped unseen.
fn published(config: &ReleaseConfig) -> Result<BTreeMap<String, Vec<Publisher>>, String> {
    let field = |path: &str, table: &str, key: &str| -> Result<String, String> {
        toml_field(&config.file(path)?, path, table, key)
            .ok_or_else(|| format!("{path} has no [{table}] {key}"))
    };

    let mut out: BTreeMap<String, Vec<Publisher>> = BTreeMap::new();
    for (path, text) in &config.workflows {
        let doc: serde_json::Value =
            serde_saphyr::from_str(text).map_err(|e| format!("{path} is not YAML: {e}"))?;
        let Some(jobs) = doc.get("jobs").and_then(serde_json::Value::as_object) else {
            continue;
        };
        let str_at = |v: &serde_json::Value, keys: &[&str]| -> Option<String> {
            keys.iter()
                .try_fold(v, |v, k| v.get(*k))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        for (job, body) in jobs {
            let job = job.as_str();
            let job_dir = str_at(body, &["defaults", "run", "working-directory"]);
            let steps = body.get("steps").and_then(serde_json::Value::as_array);
            for step in steps.into_iter().flatten() {
                let dir = str_at(step, &["working-directory"])
                    .or_else(|| job_dir.clone())
                    .unwrap_or_default();
                let run = step
                    .get("run")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let uses = step
                    .get("uses")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let mut words: Vec<&str> = run.split_whitespace().collect();
                // A step that runs a CI script publishes whatever that script does.
                let ran: Vec<String> = words
                    .windows(2)
                    .filter(|w| w[0] == "bash")
                    .map(|w| {
                        let whole = w[1].trim_matches('"').strip_prefix("$GITHUB_WORKSPACE/");
                        whole.map_or_else(|| joined(&dir, w[1]), str::to_owned)
                    })
                    .collect();
                for script in ran {
                    if let Some((_, text)) = config.scripts.iter().find(|(p, _)| *p == script) {
                        words.extend(text.split_whitespace());
                    }
                }
                let has = |a: &str, b: &str| words.windows(2).any(|w| w[0] == a && w[1] == b);
                let mut publish = |id: String, manifest: String, covers: Vec<String>| {
                    out.entry(id).or_default().push(Publisher {
                        workflow: path.clone(),
                        job: job.to_owned(),
                        manifest,
                        covers,
                    });
                };
                if has("cargo", "publish") && !words.contains(&"--dry-run") {
                    let manifest = joined(&crate_folder(jobs, body, &dir), "Cargo.toml");
                    publish(
                        format!("crate:{}", field(&manifest, "package", "name")?),
                        manifest,
                        Vec::new(),
                    );
                }
                let npm_keys: Vec<&str> = words
                    .windows(3)
                    .filter(|w| w[0] == "node" && joined(&dir, w[1]) == "npm/publish.mjs")
                    .map(|w| w[2])
                    .collect();
                for key in npm_keys {
                    let packages = config.file("npm/packages.mjs")?;
                    let template = npm_package_field(&packages, key, "template")?;
                    let cargo = npm_package_field(&packages, key, "cargo")?;
                    let (id, covers) = npm_package(config, &joined(&template, "package.json"))?;
                    publish(id, cargo, covers);
                }
                if has("npm", "publish") && !words.contains(&"--dry-run") {
                    let manifest = joined(&dir, "package.json");
                    let (id, covers) = npm_package(config, &manifest)?;
                    publish(id, manifest, covers);
                }
                if has("release-plz", "release") {
                    let manifest = joined(
                        &dir,
                        flag_value(&words, "--manifest-path").unwrap_or("Cargo.toml"),
                    );
                    let plz = joined(
                        &dir,
                        flag_value(&words, "--config").unwrap_or("release-plz.toml"),
                    );
                    if toml_field_bool(&config.file(&plz)?, &plz, "workspace", "publish")
                        .unwrap_or(true)
                    {
                        publish(
                            format!("crate:{}", field(&manifest, "package", "name")?),
                            manifest,
                            Vec::new(),
                        );
                    }
                }
                if uses.starts_with("pypa/gh-action-pypi-publish") {
                    if let Some(manifest) = sdk_wheel(config, jobs, body)? {
                        let id = format!("pypi:{}", field(&manifest, "project", "name")?);
                        publish(id, manifest, Vec::new());
                        continue;
                    }
                    let wheel_dirs = wheel_folders(jobs, body);
                    let [wheel_dir] = wheel_dirs.iter().collect::<Vec<_>>()[..] else {
                        return Err(format!(
                            "{path} job `{job}` publishes to PyPI, but its wheels are built \
                             in {wheel_dirs:?}, not one directory"
                        ));
                    };
                    let manifest = joined(wheel_dir, "pyproject.toml");
                    publish(
                        format!("pypi:{}", field(&manifest, "project", "name")?),
                        manifest,
                        Vec::new(),
                    );
                }
                for (a, b) in [
                    ("pnpm", "publish"),
                    ("yarn", "publish"),
                    ("twine", "upload"),
                    ("maturin", "publish"),
                    ("maturin", "upload"),
                    ("uv", "publish"),
                    ("gem", "push"),
                ] {
                    if has(a, b) {
                        return Err(format!(
                            "{path} job `{job}` runs `{a} {b}`, a registry publish this gate \
                             does not derive; derive it here and declare it in \
                             release-targets.toml"
                        ));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// A boolean at `table.key`: `None` when absent (the tool's default applies), and
/// a panic when the document is not TOML or the value is not a boolean, so a
/// malformed config is never read as the default.
fn toml_field_bool(document: &str, origin: &str, table: &str, key: &str) -> Option<bool> {
    let value: toml::Value =
        toml::from_str(document).unwrap_or_else(|e| panic!("{origin} is not TOML: {e}"));
    let field = value.get(table)?.get(key)?;
    Some(
        field
            .as_bool()
            .unwrap_or_else(|| panic!("{origin}'s {table}.{key} is not a boolean: {field}")),
    )
}

/// Where a declaration and the release configuration disagree, in both
/// directions. Empty is agreement.
fn drift(declaration: &Declaration, config: &ReleaseConfig) -> Vec<String> {
    let published = match published(config) {
        Ok(published) => published,
        Err(e) => return vec![e],
    };
    let mut problems = Vec::new();
    let declared: BTreeSet<&str> = declaration.targets.iter().map(|t| t.id.as_str()).collect();
    for (id, publishers) in &published {
        if !declared.contains(id.as_str()) {
            let by: Vec<String> = publishers
                .iter()
                .map(|p| format!("{} job `{}`", p.workflow, p.job))
                .collect();
            problems.push(format!(
                "{id} is published by {} but release-targets.toml declares no target for it",
                by.join(", ")
            ));
        }
    }
    for target in &declaration.targets {
        let Some(publishers) = published.get(&target.id) else {
            problems.push(format!(
                "{} is declared but nothing in the workflows publishes it (check the \
                 manifest's package name and the publishing step)",
                target.id
            ));
            continue;
        };
        for p in publishers {
            if !target.published_by.contains(&p.workflow)
                || !target.published_by.contains(&format!("`{}`", p.job))
            {
                problems.push(format!(
                    "{}'s published_by ({:?}) does not name its publisher: {} job `{}`",
                    target.id, target.published_by, p.workflow, p.job
                ));
            }
            if target.manifest.as_deref() != Some(p.manifest.as_str()) {
                problems.push(format!(
                    "{}'s manifest is {:?}, but it is published from {}",
                    target.id, target.manifest, p.manifest
                ));
            }
            let mut covers = target.covers.clone();
            covers.sort();
            if covers != p.covers {
                problems.push(format!(
                    "{}'s covers are {:?}, but {} job `{}` publishes {:?} with it",
                    target.id, target.covers, p.workflow, p.job, p.covers
                ));
            }
        }
    }
    problems
}

/// Only the `llmlint` package of the root workspace is released (llmlint-test is
/// its own workspace, released by its own configuration). Every other member — the
/// test, fixture, bench and tooling crates — is `publish = false` in its own
/// manifest and `release = false` in release-plz.toml, so release-plz never
/// gives one a version, a changelog or a tag. A member added without both would
/// start shipping (or versioning) a crate nobody consumes.
#[test]
fn only_the_llmlint_package_of_the_root_workspace_is_released() {
    let root = repo_root();
    let manifest: toml::Value = toml::from_str(&read(&root.join("Cargo.toml"))).unwrap();
    assert_eq!(manifest["package"]["name"].as_str(), Some("llmlint"));
    let members: Vec<&str> = manifest["workspace"]["members"]
        .as_array()
        .expect("Cargo.toml has [workspace] members")
        .iter()
        .map(|m| m.as_str().unwrap())
        .collect();
    assert!(members.len() >= 2, "{members:?}");
    let plz: toml::Value = toml::from_str(&read(&root.join("release-plz.toml"))).unwrap();
    let packages = plz["package"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    for member in members {
        let crate_toml: toml::Value =
            toml::from_str(&read(&root.join(member).join("Cargo.toml"))).unwrap();
        let name = crate_toml["package"]["name"].as_str().unwrap();
        assert_eq!(
            crate_toml["package"]
                .get("publish")
                .and_then(toml::Value::as_bool),
            Some(false),
            "{member}/Cargo.toml must set publish = false"
        );
        let entry = packages
            .iter()
            .find(|p| p.get("name").and_then(toml::Value::as_str) == Some(name));
        assert_eq!(
            entry
                .and_then(|p| p.get("release"))
                .and_then(toml::Value::as_bool),
            Some(false),
            "release-plz.toml must hold a [[package]] name = \"{name}\" with release = false"
        );
    }
}

/// The `llmlint-test` package is its own Cargo workspace, beside the published
/// crate, so nothing of it can ship with `llmlint`: the crate's packaged file
/// list holds no `llmlint-test` path, the resolved dependency closure of the
/// `llmlint` package (cargo metadata over the root workspace) holds no package
/// from that directory, the root workspace and lockfile name none, and the
/// llmlint-cli wheel is built by maturin from the root manifest alone. Judged from
/// the published side only: this file reads nothing under `llmlint-test/` but
/// the release manifests and configuration it derives llmlint-test's targets
/// from, so a change to its sources never re-runs it.
#[test]
fn nothing_of_llmlint_test_ships_in_the_crate_or_the_wheel() {
    let root = repo_root();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let run = |args: &[&str]| -> String {
        let out = std::process::Command::new(&cargo)
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap_or_else(|e| panic!("running cargo {args:?}: {e}"));
        assert!(
            out.status.success(),
            "cargo {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let is_test_path = |p: &str| p.split(['/', '\\']).any(|c| c.starts_with("llmlint-test"));

    let packaged = run(&[
        "package",
        "--list",
        "-p",
        "llmlint",
        "--allow-dirty",
        "--offline",
    ]);
    // `cargo package --list` prints paths with the platform separator
    // (`src\main.rs` on Windows).
    assert!(
        packaged
            .lines()
            .any(|l| l.replace('\\', "/") == "src/main.rs"),
        "{packaged}"
    );
    let shipped: Vec<&str> = packaged.lines().filter(|l| is_test_path(l)).collect();
    assert!(shipped.is_empty(), "the llmlint crate packages {shipped:?}");

    let metadata: serde_json::Value = serde_json::from_str(&run(&[
        "metadata",
        "--format-version",
        "1",
        "--offline",
        "--locked",
    ]))
    .unwrap();
    let llmlint = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "llmlint" && p["source"].is_null())
        .expect("cargo metadata lists the llmlint package");
    let nodes = metadata["resolve"]["nodes"].as_array().unwrap();
    let mut closure = std::collections::BTreeSet::new();
    let mut todo = vec![llmlint["id"].as_str().unwrap().to_string()];
    while let Some(id) = todo.pop() {
        if !closure.insert(id.clone()) {
            continue;
        }
        let node = nodes.iter().find(|n| n["id"] == id.as_str()).unwrap();
        todo.extend(
            node["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d.as_str().unwrap().to_string()),
        );
    }
    assert!(closure.len() > 1, "llmlint resolves its dependencies");
    for package in metadata["packages"].as_array().unwrap() {
        if !closure.contains(package["id"].as_str().unwrap()) {
            continue;
        }
        let name = package["name"].as_str().unwrap();
        let manifest = package["manifest_path"].as_str().unwrap();
        let relative = Path::new(manifest)
            .strip_prefix(root.canonicalize().unwrap())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(
            !name.starts_with("llmlint-test") && !is_test_path(&relative),
            "llmlint depends on {name} ({manifest})"
        );
    }

    let manifest: toml::Value = toml::from_str(&read(&root.join("Cargo.toml"))).unwrap();
    let members = manifest["workspace"]["members"].as_array().unwrap();
    assert!(
        !members.iter().any(|m| is_test_path(m.as_str().unwrap())),
        "the root workspace takes in llmlint-test: {members:?}"
    );
    assert!(
        manifest["workspace"]["exclude"]
            .as_array()
            .is_some_and(|e| e.iter().any(|x| x.as_str() == Some("llmlint-test"))),
        "the root workspace excludes llmlint-test, its own workspace"
    );
    let lock: toml::Value = toml::from_str(&read(&root.join("Cargo.lock"))).unwrap();
    for package in lock["package"].as_array().unwrap() {
        let name = package["name"].as_str().unwrap();
        assert!(!name.starts_with("llmlint-test"), "Cargo.lock holds {name}");
    }

    // maturin builds the wheel from the root manifest (no manifest-path, no
    // python-source, no include) with `bin` bindings: its inputs are the crate.
    let pyproject: toml::Value = toml::from_str(&read(&root.join("pyproject.toml"))).unwrap();
    let maturin = pyproject["tool"]["maturin"].as_table().unwrap();
    assert_eq!(
        maturin.get("bindings").and_then(toml::Value::as_str),
        Some("bin")
    );
    for key in ["manifest-path", "python-source", "include", "data"] {
        assert!(
            maturin.get(key).is_none(),
            "maturin's {key} widens the wheel's inputs: {maturin:?}"
        );
    }
    // All of it but the uv workspace, which lists every Python project here and which
    // maturin does not read.
    let mut built = pyproject.clone();
    built["tool"].as_table_mut().unwrap().remove("uv");
    let built = toml::to_string(&built).unwrap();
    assert!(!built.contains("llmlint-test"), "{built}");
}

/// The document conforms to the canonical schema and names exactly the
/// targets consumers wait on (llmlint's and llmlint-test's crate, wheel and npm
/// package, each tool's two SDKs, and the UI's three packages), by the short names they
/// wait on them by.
#[test]
fn the_declaration_conforms_to_the_canonical_schema() {
    let declaration = schema::parse(&declaration_text(), "release-targets.toml").unwrap();
    assert_eq!(declaration.schema_version, schema::SCHEMA_VERSION);
    assert_eq!(
        declaration.probe.as_deref(),
        Some("scripts/release-probe.sh")
    );
    assert!(repo_root().join("scripts/release-probe.sh").is_file());
    let targets: Vec<(&str, &str, Option<&str>)> = declaration
        .targets
        .iter()
        .map(|t| (t.id.as_str(), t.name.as_str(), t.manifest.as_deref()))
        .collect();
    assert_eq!(
        targets,
        [
            ("crate:llmlint", "crate", Some("Cargo.toml")),
            ("pypi:llmlint-cli", "cli", Some("pyproject.toml")),
            ("npm:@llmlint/cli", "npm", Some("Cargo.toml")),
            ("npm:@llmlint/sdk", "sdk-npm", Some("Cargo.toml")),
            (
                "pypi:llmlint-sdk",
                "sdk-pypi",
                Some("sdks/python/pyproject.toml")
            ),
            (
                "crate:llmlint-ui",
                "ui-crate",
                Some("llmlint-ui/Cargo.toml")
            ),
            (
                "pypi:llmlint-ui-cli",
                "ui-cli",
                Some("llmlint-ui/pyproject.toml")
            ),
            ("npm:@llmlint/ui", "ui-npm", Some("Cargo.toml")),
            (
                "crate:llmlint-test",
                "test-crate",
                Some("llmlint-test/Cargo.toml")
            ),
            (
                "pypi:llmlint-test-cli",
                "test-cli",
                Some("llmlint-test/pyproject.toml")
            ),
            (
                "npm:@llmlint/test",
                "test-npm",
                Some("llmlint-test/Cargo.toml")
            ),
            (
                "npm:@llmlint/test-sdk",
                "test-sdk-npm",
                Some("llmlint-test/Cargo.toml")
            ),
            (
                "pypi:llmlint-test-sdk",
                "test-sdk-pypi",
                Some("llmlint-test/sdks/python/pyproject.toml")
            ),
        ]
    );
    // Each npm launcher covers its four platform packages, one per release target.
    for (id, package) in [
        ("npm:@llmlint/cli", "@llmlint/cli"),
        ("npm:@llmlint/test", "@llmlint/test"),
    ] {
        let target = declaration.targets.iter().find(|t| t.id == id).unwrap();
        let expected: Vec<String> = ["linux-x64", "linux-arm64", "darwin-arm64", "win32-x64"]
            .iter()
            .map(|platform| format!("npm:{package}-{platform}"))
            .collect();
        assert_eq!(target.covers, expected, "{id}");
    }
    for target in &declaration.targets {
        let manifest = target.manifest.as_deref().unwrap();
        assert!(
            repo_root().join(manifest).is_file(),
            "{manifest} is missing"
        );
    }
    assert!(declaration.retired.is_empty());
}

/// The whole point: the declaration and the real release configuration agree —
/// every published artifact is declared, and every declared one is published by
/// the job and from the manifest the declaration names.
#[test]
fn the_declaration_matches_the_real_release_configuration() {
    let declaration = schema::parse(&declaration_text(), "release-targets.toml").unwrap();
    let config = ReleaseConfig::real();
    assert_eq!(drift(&declaration, &config), Vec::<String>::new());
    let published = published(&config).unwrap();
    assert_eq!(
        published["crate:llmlint"],
        [Publisher {
            workflow: ".github/workflows/release.yml".into(),
            job: "publish-crate".into(),
            manifest: "Cargo.toml".into(),
            covers: vec![],
        }]
    );
    assert_eq!(
        published["pypi:llmlint-cli"],
        [Publisher {
            workflow: ".github/workflows/release.yml".into(),
            job: "publish-pypi".into(),
            manifest: "pyproject.toml".into(),
            covers: vec![],
        }]
    );
    let test_release = ".github/workflows/release-llmlint-test.yml";
    assert_eq!(
        published["crate:llmlint-test"],
        [Publisher {
            workflow: test_release.into(),
            job: "publish-crate".into(),
            manifest: "llmlint-test/Cargo.toml".into(),
            covers: vec![],
        }]
    );
    assert_eq!(
        published["pypi:llmlint-test-cli"],
        [Publisher {
            workflow: test_release.into(),
            job: "publish-pypi".into(),
            manifest: "llmlint-test/pyproject.toml".into(),
            covers: vec![],
        }]
    );
    let platforms = |package: &str| -> Vec<String> {
        let mut covers: Vec<String> = ["linux-x64", "linux-arm64", "darwin-arm64", "win32-x64"]
            .iter()
            .map(|platform| format!("npm:{package}-{platform}"))
            .collect();
        covers.sort();
        covers
    };
    assert_eq!(
        published["npm:@llmlint/cli"],
        [Publisher {
            workflow: ".github/workflows/release.yml".into(),
            job: "publish-npm".into(),
            manifest: "Cargo.toml".into(),
            covers: platforms("@llmlint/cli"),
        }]
    );
    assert_eq!(
        published["npm:@llmlint/test"],
        [Publisher {
            workflow: test_release.into(),
            job: "publish-npm".into(),
            manifest: "llmlint-test/Cargo.toml".into(),
            covers: platforms("@llmlint/test"),
        }]
    );
    let release = ".github/workflows/release.yml";
    for (id, workflow, job, manifest) in [
        ("npm:@llmlint/sdk", release, "publish-sdk-npm", "Cargo.toml"),
        (
            "pypi:llmlint-sdk",
            release,
            "publish-sdk-pypi",
            "sdks/python/pyproject.toml",
        ),
        (
            "npm:@llmlint/test-sdk",
            test_release,
            "publish-sdk-npm",
            "llmlint-test/Cargo.toml",
        ),
        (
            "pypi:llmlint-test-sdk",
            test_release,
            "publish-sdk-pypi",
            "llmlint-test/sdks/python/pyproject.toml",
        ),
        (
            "crate:llmlint-ui",
            release,
            "publish-ui-crate",
            "llmlint-ui/Cargo.toml",
        ),
        (
            "pypi:llmlint-ui-cli",
            release,
            "publish-ui-pypi",
            "llmlint-ui/pyproject.toml",
        ),
        ("npm:@llmlint/ui", release, "publish-ui-npm", "Cargo.toml"),
    ] {
        assert_eq!(
            published[id],
            [Publisher {
                workflow: workflow.into(),
                job: job.into(),
                manifest: manifest.into(),
                covers: vec![],
            }]
        );
    }
    assert_eq!(published.len(), 13, "{published:#?}");
}

/// What installing each package brings in: an SDK its command and what it is written
/// with, a command what it runs, and none of them a UI package or, for a command, an SDK.
#[test]
fn no_package_brings_in_a_ui_and_llmlint_brings_in_no_sdk() {
    let root = repo_root();
    let json = |path: &str| -> serde_json::Value {
        serde_json::from_str(&read(&root.join(path))).unwrap()
    };
    let names = |manifest: &serde_json::Value| -> BTreeSet<String> {
        ["dependencies", "optionalDependencies", "peerDependencies"]
            .iter()
            .filter_map(|kind| manifest[kind].as_object())
            .flat_map(|dependencies| dependencies.keys().cloned())
            .collect()
    };
    let wheels = |path: &str| -> BTreeSet<String> {
        let manifest: toml::Value = toml::from_str(&read(&root.join(path))).unwrap();
        let dependencies = manifest["project"]["dependencies"].as_array().unwrap();
        let name = |spec: &toml::Value| {
            spec.as_str()
                .unwrap()
                .split(['>', '=', '<'])
                .next()
                .unwrap()
                .to_owned()
        };
        dependencies.iter().map(name).collect()
    };
    let of = |names: &[&str]| -> BTreeSet<String> { names.iter().map(|n| n.to_string()).collect() };

    // Beside these, npm/build.mjs and sdk_tools.wheel stamp the command each SDK
    // runs, which tests/sdks-packaging and llmlint-test/tests/sdks-packaging install
    // and list.
    let packages = read(&root.join("npm/packages.mjs"));
    for (key, at, npm, pypi) in [
        ("sdk", "sdks", "@llmlint/cli", "llmlint-cli"),
        (
            "'test-sdk'",
            "llmlint-test/sdks",
            "@llmlint/test",
            "llmlint-test-cli",
        ),
    ] {
        let sdk = packages.split(&format!("\n  {key}: {{\n")).nth(1).unwrap();
        let sdk = sdk.split("\n  },").next().unwrap();
        assert!(
            sdk.contains(&format!("dependency: {{ npm: '{npm}' }}")),
            "{sdk}"
        );
        let project = read(&root.join(at).join("python/project.json"));
        assert!(project.contains(&format!("--program {pypi} ")), "{project}");
        assert_eq!(
            names(&json(&format!("{at}/typescript/package.json"))),
            of(&["ajv"])
        );
        assert_eq!(
            wheels(&format!("{at}/python/pyproject.toml")),
            of(&["pydantic"])
        );
    }

    for (name, brings) in [("cli", "oneharness-cli"), ("test", "@llmlint/cli")] {
        let mut command = names(&json(&format!("npm/{name}/package.json")));
        command.retain(|each| !each.starts_with(&format!("@llmlint/{name}-")));
        assert_eq!(command, of(&[brings]));
    }
    assert_eq!(wheels("pyproject.toml"), of(&["oneharness-cli"]));
    assert_eq!(wheels("llmlint-test/pyproject.toml"), of(&["llmlint-cli"]));
}

/// The drift check fails in both directions, driven over the real release
/// configuration edited to really disagree with the real declaration.
#[test]
fn the_drift_check_fails_a_declaration_that_disagrees_with_release_yml() {
    let declaration = schema::parse(&declaration_text(), "release-targets.toml").unwrap();
    let release = ".github/workflows/release.yml";
    let expect = |config: ReleaseConfig, needle: &str| {
        let problems = drift(&declaration, &config);
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "expected a problem mentioning {needle:?}, got {problems:#?}"
        );
    };

    // The crate's publishing job renamed: published_by no longer names it.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace("\n  publish-crate:\n", "\n  ship-crate:\n")
        }),
        "does not name its publisher: .github/workflows/release.yml job `ship-crate`",
    );
    // The wheel's publishing job renamed.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace("\n  publish-pypi:\n", "\n  upload-pypi:\n")
        }),
        "job `upload-pypi`",
    );
    // A manifest's package name no longer matches the declared id: both directions.
    expect(
        ReleaseConfig::real().with_file("Cargo.toml", |t| {
            t.replacen("name = \"llmlint\"", "name = \"llmlint-core\"", 1)
        }),
        "crate:llmlint-core is published by",
    );
    expect(
        ReleaseConfig::real().with_file("pyproject.toml", |t| {
            t.replacen("name = \"llmlint-cli\"", "name = \"llmlint-bin\"", 1)
        }),
        "pypi:llmlint-cli is declared but nothing in the workflows publishes it",
    );
    // release.yml publishes to a registry this gate does not derive.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "        run: bash .github/scripts/publish-crate.sh\n",
                "        run: bash .github/scripts/publish-crate.sh\n      - run: twine upload dist/*\n",
            )
        }),
        "runs `twine upload`",
    );
    // A bare `npm publish` is derived from the package.json it runs beside:
    // here llmlint-test's launcher template, published by the wrong workflow.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "        run: node npm/publish.mjs cli --dist npm-dist\n",
                "        run: node npm/publish.mjs cli --dist npm-dist\n      - run: npm publish\n        working-directory: npm/test\n",
            )
        }),
        "npm:@llmlint/test's published_by",
    );
    // The npm launcher renamed in its template: both directions.
    expect(
        ReleaseConfig::real().with_file("npm/cli/package.json", |t| {
            t.replacen(
                "\"name\": \"@llmlint/cli\"",
                "\"name\": \"@llmlint/llmlint\"",
                1,
            )
        }),
        "npm:@llmlint/llmlint is published by .github/workflows/release.yml job `publish-npm`",
    );
    expect(
        ReleaseConfig::real().with_file("npm/cli/package.json", |t| {
            t.replacen(
                "\"name\": \"@llmlint/cli\"",
                "\"name\": \"@llmlint/llmlint\"",
                1,
            )
        }),
        "npm:@llmlint/cli is declared but nothing in the workflows publishes it",
    );
    // A platform package added to the launcher but not to `covers`.
    expect(
        ReleaseConfig::real().with_file("npm/cli/package.json", |t| {
            t.replacen(
                "\"optionalDependencies\": {\n",
                "\"optionalDependencies\": {\n    \"@llmlint/cli-darwin-x64\": \"0.0.0-managed\",\n",
                1,
            )
        }),
        "npm:@llmlint/cli's covers are",
    );
    // Its version stamped from another manifest.
    expect(
        ReleaseConfig::real().with_file("npm/packages.mjs", |t| {
            t.replacen("    cargo: 'Cargo.toml',\n", "    cargo: 'llmlint-test/Cargo.toml',\n", 1)
        }),
        "npm:@llmlint/cli's manifest is Some(\"Cargo.toml\"), but it is published from llmlint-test/Cargo.toml",
    );
    // Its publishing job renamed, and its step removed.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace("\n  publish-npm:\n", "\n  ship-npm:\n")
        }),
        "does not name its publisher: .github/workflows/release.yml job `ship-npm`",
    );
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "        run: node npm/publish.mjs cli --dist npm-dist\n",
                "        run: true\n",
            )
        }),
        "npm:@llmlint/cli is declared but nothing in the workflows publishes it",
    );
    // A workflow publishing the other package's npm name.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "node npm/publish.mjs cli --dist",
                "node npm/publish.mjs test --dist",
            )
        }),
        "npm:@llmlint/test's published_by",
    );
    // release-plz turned into a second crate publisher.
    expect(
        ReleaseConfig::real().with_file("release-plz.toml", |t| {
            t.replace("publish = false", "publish = true")
        }),
        ".github/workflows/release-plz.yml job `release-plz`",
    );
    // An SDK renamed, its publishing step gone, and its wheel's artifact another's.
    expect(
        ReleaseConfig::real().with_file("sdks/python/pyproject.toml", |t| {
            t.replacen("name = \"llmlint-sdk\"", "name = \"llmlint-py\"", 1)
        }),
        "pypi:llmlint-py is published by .github/workflows/release.yml job `publish-sdk-pypi`",
    );
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "        run: node npm/publish.mjs sdk --dist npm-sdk-dist\n",
                "        run: true\n",
            )
        }),
        "npm:@llmlint/sdk is declared but nothing in the workflows publishes it",
    );
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "path: dist/python/llmlint-sdk/*.whl",
                "path: dist/python/other/*.whl",
            )
        }),
        "no Python SDK's build writes dist/python/other",
    );
    // The UI's crate laid out from elsewhere, and its wheels built from nothing laid out.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace(
                "node llmlint-ui/release/stage.mjs crate --out ui-crate",
                "node llmlint-test/release/stage.mjs crate --out ui-crate",
            )
        }),
        "crate:llmlint-ui is declared but nothing in the workflows publishes it",
    );
    expect(
        ReleaseConfig::real().with_file("llmlint-ui/pyproject.toml", |t| {
            t.replacen("name = \"llmlint-ui-cli\"", "name = \"llmlint-page\"", 1)
        }),
        "pypi:llmlint-page is published by .github/workflows/release.yml job `publish-ui-pypi`",
    );
    // The publishing step removed: a declared target nothing publishes.
    expect(
        ReleaseConfig::real().with_workflow(release, |t| {
            t.replace("      - uses: pypa/gh-action-pypi-publish@release/v1\n        with:\n          packages-dir: dist\n          skip-existing: true\n", "")
        }),
        "pypi:llmlint-cli is declared but nothing",
    );

    // The same, for llmlint-test's release workflow, whose crate publish runs
    // in llmlint-test/ and whose wheels are built there.
    let test_release = ".github/workflows/release-llmlint-test.yml";
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replace("\n  publish-crate:\n", "\n  ship-crate:\n")
        }),
        "does not name its publisher: .github/workflows/release-llmlint-test.yml job `ship-crate`",
    );
    expect(
        ReleaseConfig::real().with_file("llmlint-test/Cargo.toml", |t| {
            t.replacen("name = \"llmlint-test\"", "name = \"llmlint-check\"", 1)
        }),
        "crate:llmlint-check is published by .github/workflows/release-llmlint-test.yml",
    );
    expect(
        ReleaseConfig::real().with_file("llmlint-test/pyproject.toml", |t| {
            t.replacen(
                "name = \"llmlint-test-cli\"",
                "name = \"llmlint-test-bin\"",
                1,
            )
        }),
        "pypi:llmlint-test-cli is declared but nothing in the workflows publishes it",
    );
    // Its crate published from the root instead: the wrong manifest.
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replace("        working-directory: llmlint-test\n        run: bash ../.github/scripts/publish-crate.sh\n", "        run: bash .github/scripts/publish-crate.sh\n")
        }),
        "crate:llmlint-test is declared but nothing in the workflows publishes it",
    );
    // Its wheels built from the root: it would publish llmlint's distribution.
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replacen("          working-directory: llmlint-test\n", "", 1)
        }),
        "pypi:llmlint-cli's published_by",
    );
    // Its npm publishing job renamed.
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replace("\n  publish-npm:\n", "\n  ship-npm:\n")
        }),
        "does not name its publisher: .github/workflows/release-llmlint-test.yml job `ship-npm`",
    );
    // Its SDKs: one's publishing step gone, the other's wheel built elsewhere.
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replace(
                "        run: node npm/publish.mjs test-sdk --dist npm-sdk-dist\n",
                "        run: true\n",
            )
        }),
        "npm:@llmlint/test-sdk is declared but nothing in the workflows publishes it",
    );
    expect(
        ReleaseConfig::real().with_workflow(test_release, |t| {
            t.replace(
                "path: dist/python/llmlint-test-sdk/*.whl",
                "path: dist/python/llmlint-sdk/*.whl",
            )
        }),
        "pypi:llmlint-test-sdk is declared but nothing in the workflows publishes it",
    );
    // llmlint-test's release-plz configuration turned into a crate publisher.
    expect(
        ReleaseConfig::real().with_file("llmlint-test/release-plz.toml", |t| {
            t.replace("publish = false", "publish = true")
        }),
        "crate:llmlint-test's published_by",
    );
}

/// Network tier: the schema [`schema`] restates has not moved upstream.
///
/// The restatement is of a contract this repository does not own, so it is the
/// one thing here that can drift silently. It is reconciled against the
/// *implementation* a consumer's reader enforces — its constants, its version-1
/// and version-2 key lists, and the expressions its rules are made of — and against the
/// readable range, so the day onevcs stops reading `schema_version = 2` this
/// fails rather than a consumer refusing what this repository publishes.
/// `#[ignore]`-d like the other network test; run via `just test-release-targets`.
#[test]
#[ignore = "network: reads nickderobertis/onevcs; run via `just test-release-targets`"]
fn the_restated_schema_matches_the_canonical_definition() {
    const CANONICAL: &str =
        "https://raw.githubusercontent.com/nickderobertis/onevcs/HEAD/crates/onevcs/src";

    fn upstream(file: &str) -> String {
        let url = format!("{CANONICAL}/{file}");
        let output = std::process::Command::new("curl")
            .args(["-q", "--silent", "--show-error", "--fail", "--location"])
            .args(["--max-time", "30", &url])
            .output()
            .unwrap_or_else(|e| panic!("curl is needed to read {url}: {e}"));
        assert!(
            output.status.success(),
            "could not read the canonical schema at {url}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("the canonical schema is UTF-8")
    }

    /// The value of `const <name>` in a Rust source file, from `=` to `;`,
    /// joined across lines.
    fn constant(source: &str, origin: &str, name: &str) -> String {
        let start = [format!("\nconst {name}:"), format!("\npub const {name}:")]
            .iter()
            .find_map(|decl| source.find(decl.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "{origin} no longer declares `{name}`; reread this suite's schema against it"
                )
            });
        // After the `=`, so a `;` in the type (`[&str; 4]`) is not the end.
        let rest = &source[start..];
        let rest = &rest[rest.find('=').unwrap() + 1..];
        let value = &rest[..rest.find(';').unwrap()];
        value.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn number(source: &str, origin: &str, name: &str) -> i64 {
        constant(source, origin, name)
            .parse()
            .unwrap_or_else(|e| panic!("{origin}'s `{name}` is not a number: {e}"))
    }

    /// Every quoted string of a Rust array literal.
    fn strings(literal: &str) -> Vec<String> {
        literal
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    let (declaration, declaration_rs) = (upstream("declaration.rs"), "declaration.rs");
    let (releases, releases_rs) = (upstream("releases.rs"), "releases.rs");

    let oldest = number(&declaration, declaration_rs, "OLDEST_SCHEMA_VERSION");
    let newest = number(&declaration, declaration_rs, "SCHEMA_VERSION");
    assert!(
        (oldest..=newest).contains(&schema::SCHEMA_VERSION),
        "onevcs reads schema_version {oldest}..={newest}; release-targets.toml declares {}",
        schema::SCHEMA_VERSION
    );
    for (source, origin, name, restated) in [
        (&declaration, declaration_rs, "MAX_PROSE", schema::MAX_PROSE),
        (
            &declaration,
            declaration_rs,
            "MAX_IDENTIFIER",
            schema::MAX_IDENTIFIER,
        ),
        (
            &releases,
            releases_rs,
            "MAX_TARGET_NAME",
            schema::MAX_TARGET_NAME,
        ),
    ] {
        let canonical = number(source, origin, name);
        assert_eq!(
            restated as i64, canonical,
            "{origin} declares {name} = {canonical}"
        );
    }
    for (name, restated) in [
        ("TOP_LEVEL_KEYS", &schema::TOP_LEVEL_KEYS[..]),
        ("TARGET_KEYS", &schema::TARGET_KEYS[..]),
        ("RETIRED_KEYS", &schema::RETIRED_KEYS[..]),
    ] {
        let canonical = strings(&constant(&declaration, declaration_rs, name));
        assert_eq!(
            restated, canonical,
            "{declaration_rs} declares {name} = {canonical:?}"
        );
    }
    // The rules themselves: each is the expression one canonical check is made
    // of, restated verbatim in `schema`.
    for (source, origin, expression) in [
        (
            &declaration,
            declaration_rs,
            "c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'",
        ),
        (
            &declaration,
            declaration_rs,
            "c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/')",
        ),
        (
            &releases,
            releases_rs,
            "c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')",
        ),
        (&declaration, declaration_rs, "match name.strip_prefix('@')"),
        (
            &declaration,
            declaration_rs,
            ".is_some_and(|(scope, package)| is_name_segment(scope) && is_name_segment(package))",
        ),
        (&declaration, declaration_rs, "value.trim().is_empty()"),
        (
            &declaration,
            declaration_rs,
            "value.chars().any(char::is_control)",
        ),
        (
            &declaration,
            declaration_rs,
            "const SEPARATORS: [char; 2] = ['/', '\\\\'];",
        ),
        (&declaration, declaration_rs, "component == \"..\""),
        (
            &declaration,
            declaration_rs,
            "(Some(drive), Some(':')) if drive.is_ascii_alphabetic()",
        ),
    ] {
        assert!(
            source.contains(expression),
            "{origin} no longer contains `{expression}`; the canonical rule changed and \
             `schema` restates the one it replaced"
        );
    }
}

/// A document missing what the schema requires is refused with a message
/// naming the defect.
#[test]
fn a_document_that_does_not_conform_is_refused() {
    let good = declaration_text();
    let cases: [(&str, String, &str); 13] = [
        (
            "no version",
            good.replace("schema_version = 2\n", ""),
            "declares no schema_version",
        ),
        (
            "older version",
            good.replace("schema_version = 2", "schema_version = 0"),
            "reads schema_version 1 and newer",
        ),
        (
            "misspelled key",
            good.replacen("manifest =", "manifset =", 1),
            "\"manifset\"",
        ),
        (
            "misspelled key at version 1",
            good.replace("schema_version = 2", "schema_version = 1")
                .replacen("manifest =", "manifset =", 1),
            "which schema_version 1 does not declare",
        ),
        (
            "bare scope",
            good.replace("\"npm:@llmlint/cli\"", "\"npm:@\""),
            "not a name a registry serves",
        ),
        (
            "scope with no name",
            good.replace("\"npm:@llmlint/cli\"", "\"npm:@llmlint/\""),
            "not a name a registry serves",
        ),
        (
            "name with no scope",
            good.replace("\"npm:@llmlint/cli\"", "\"npm:@/cli\""),
            "not a name a registry serves",
        ),
        (
            "second slash in a scoped name",
            good.replace(
                "\"npm:@llmlint/cli-linux-x64\"",
                "\"npm:@llmlint/cli/linux-x64\"",
            ),
            "not a name a registry serves",
        ),
        (
            "unqualified id",
            good.replace("\"crate:llmlint\"", "\"llmlint\""),
            "names no registry",
        ),
        (
            "duplicate name",
            good.replace("name = \"cli\"", "name = \"crate\""),
            "taken twice",
        ),
        (
            "absolute probe",
            good.replace("\"scripts/release-probe.sh\"", "\"/usr/bin/probe\""),
            "not a path inside the repository",
        ),
        (
            "blank what",
            good.replacen("what = \"The llmlint crate", "what = \" \" #", 1),
            "may not be blank",
        ),
        (
            "no targets",
            "schema_version = 2\n".to_owned(),
            "declares no [[target]]",
        ),
    ];
    for (case, document, needle) in cases {
        assert_ne!(document, good, "{case}: the edit changed nothing");
        let error = schema::parse(&document, "fixture").expect_err(case);
        assert!(error.contains(needle), "{case}: {error}");
    }
    // Version 1 is still read, scoped names included, as onevcs reads it.
    let first = good.replace("schema_version = 2", "schema_version = 1");
    schema::parse(&first, "fixture").expect("version 1 is still read");
    // A later schema's unknown keys are read leniently.
    let later = good
        .replace("schema_version = 2", "schema_version = 3")
        .replacen("manifest =", "channel = \"stable\"\nmanifest =", 1);
    schema::parse(&later, "fixture").expect("a later schema is read leniently");
}

/// The probe, driven for real: a bash script run with a scrubbed environment
/// against a stand-in registry on localhost. Unix-only, like the repo's other
/// subprocess-script tests.
#[cfg(unix)]
mod probe {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Output, Stdio};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use tempfile::TempDir;
    use wait_timeout::ChildExt;

    use super::repo_root;

    const CRATES_URL: &str = "LLMLINT_RELEASE_PROBE_CRATES_URL";
    const PYPI_URL: &str = "LLMLINT_RELEASE_PROBE_PYPI_URL";
    const NPM_URL: &str = "LLMLINT_RELEASE_PROBE_NPM_URL";
    /// A probe still running after this has hung: it is stopped and the test
    /// fails. Only a guard; no test asserts how long an answer took.
    const HANG_GUARD: Duration = Duration::from_secs(60);

    /// How the stand-in registry answers every request.
    #[derive(Clone)]
    enum Reply {
        Status(u16, &'static str),
        /// Accept the connection, read the request, and never respond.
        Stall,
    }

    /// A stand-in registry on 127.0.0.1 that records every request it receives.
    struct Registry {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    fn registry(reply: Reply) -> Registry {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        thread::spawn(move || {
            let mut held: Vec<TcpStream> = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request).into_owned());
                match &reply {
                    Reply::Stall => held.push(stream),
                    Reply::Status(status, body) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    }
                }
            }
        });
        Registry { url, requests }
    }

    /// Run the real probe from the repository root with nothing in its
    /// environment but PATH, a scratch HOME, and `extra`.
    fn run(args: &[&str], extra: &[(&str, &str)]) -> (Output, TempDir) {
        let home = TempDir::new().unwrap();
        let mut command = Command::new(repo_root().join("scripts/release-probe.sh"));
        command
            .args(args)
            .current_dir(repo_root())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", home.path());
        // Under the shell coverage run (tools/coverage/shcov.sh), the cleared
        // environment would also drop what measures the probe; shcov hands it
        // over as SHCOV_BASH_ENV for exactly this, and bash reads BASH_ENV.
        if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
            command.env("BASH_ENV", snippet);
        }
        for (key, value) in extra {
            command.env(key, value);
        }
        // Its own process group, so a hung probe is stopped with the curl it
        // started, which would otherwise hold the output pipes open.
        let mut child = command
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawning scripts/release-probe.sh");
        if child.wait_timeout(HANG_GUARD).unwrap().is_none() {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .status();
            let output = child.wait_with_output().unwrap();
            panic!(
                "release-probe.sh {args:?} hung and was stopped; stderr: {}",
                stderr(&output)
            );
        }
        (child.wait_with_output().unwrap(), home)
    }

    fn against(registry: &Registry, id: &str) -> Output {
        let (output, _home) = run(
            &[id],
            &[
                (CRATES_URL, &registry.url),
                (PYPI_URL, &registry.url),
                (NPM_URL, &registry.url),
            ],
        );
        output
    }

    fn stdout(output: &Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn assert_version(output: &Output, version: &str) {
        assert!(output.status.success(), "stderr: {}", stderr(output));
        assert_eq!(stdout(output), format!("{version}\n"));
    }

    fn assert_no_release_yet(output: &Output) {
        assert!(output.status.success(), "stderr: {}", stderr(output));
        assert_eq!(stdout(output), "", "no release yet is empty stdout");
    }

    fn assert_not_answered(output: &Output, reason: &str) {
        assert!(!output.status.success(), "not answered must exit non-zero");
        assert_eq!(stdout(output), "", "not answered must leave stdout empty");
        let err = stderr(output);
        assert!(
            err.contains(reason),
            "expected {reason:?} on stderr, got {err:?}"
        );
    }

    const CRATE_BODY: &str = r#"{"crate":{"name":"llmlint","max_stable_version":"0.4.2","newest_version":"0.5.0-rc.1"}}"#;
    const PYPI_BODY: &str = r#"{"info":{"name":"llmlint-cli","version":"0.4.2"}}"#;
    const NPM_BODY: &str = r#"{"name":"@llmlint/cli","dist-tags":{"latest":"0.4.2","next":"0.5.0-rc.1"},"versions":{"0.4.2":{},"0.5.0-rc.1":{}}}"#;

    /// The probe answers exactly what release-targets.toml declares: every
    /// declared id is looked up at its registry's path for its name.
    #[test]
    fn every_declared_target_is_looked_up_at_its_registry() {
        let declaration =
            super::schema::parse(&super::declaration_text(), "release-targets.toml").unwrap();
        assert_eq!(declaration.targets.len(), 13);
        for target in &declaration.targets {
            let (kind, name) = target.id.split_once(':').unwrap();
            let (body, path) = match kind {
                "crate" => (CRATE_BODY, format!("/api/v1/crates/{name}")),
                "pypi" => (PYPI_BODY, format!("/pypi/{name}/json")),
                "npm" => (NPM_BODY, format!("/{}", name.replace('/', "%2f"))),
                other => panic!("{other}: a registry the probe does not read"),
            };
            let registry = registry(Reply::Status(200, body));
            assert_version(&against(&registry, &target.id), "0.4.2");
            let requests = registry.requests.lock().unwrap();
            assert!(
                requests[0].starts_with(&format!("GET {path} HTTP/1.1\r\n")),
                "{}: {requests:?}",
                target.id
            );
        }
    }

    #[test]
    fn the_crate_answers_the_stable_version_crates_io_serves() {
        let registry = registry(Reply::Status(200, CRATE_BODY));
        let output = against(&registry, "crate:llmlint");
        assert_version(&output, "0.4.2");
        let requests = registry.requests.lock().unwrap();
        assert!(
            requests[0].starts_with("GET /api/v1/crates/llmlint HTTP/1.1\r\n"),
            "{requests:?}"
        );
    }

    #[test]
    fn a_crate_with_only_prereleases_answers_its_newest_version() {
        let registry = registry(Reply::Status(
            200,
            r#"{"crate":{"max_stable_version":null,"newest_version":"0.1.0-alpha.1"}}"#,
        ));
        let output = against(&registry, "crate:llmlint");
        assert_version(&output, "0.1.0-alpha.1");
    }

    #[test]
    fn the_wheel_answers_the_version_pypi_serves() {
        let registry = registry(Reply::Status(200, PYPI_BODY));
        let output = against(&registry, "pypi:llmlint-cli");
        assert_version(&output, "0.4.2");
        let requests = registry.requests.lock().unwrap();
        assert!(
            requests[0].starts_with("GET /pypi/llmlint-cli/json HTTP/1.1\r\n"),
            "{requests:?}"
        );
    }

    /// npm answers the version its `latest` dist-tag points at, which is what
    /// `npm install` resolves, at the registry's escaped scoped-package path.
    #[test]
    fn the_npm_package_answers_the_latest_version_npm_serves() {
        let registry = registry(Reply::Status(200, NPM_BODY));
        let output = against(&registry, "npm:@llmlint/test");
        assert_version(&output, "0.4.2");
        let requests = registry.requests.lock().unwrap();
        assert!(
            requests[0].starts_with("GET /@llmlint%2ftest HTTP/1.1\r\n"),
            "{requests:?}"
        );
    }

    #[test]
    fn a_registry_with_no_release_answers_no_release_yet() {
        for id in ["crate:llmlint", "pypi:llmlint-cli", "npm:@llmlint/cli"] {
            let registry = registry(Reply::Status(404, r#"{"errors":[{"detail":"Not Found"}]}"#));
            let output = against(&registry, id);
            assert_no_release_yet(&output);
        }
    }

    #[test]
    fn a_registry_error_status_is_not_answered() {
        for status in [500, 403] {
            let registry = registry(Reply::Status(status, "{}"));
            let output = against(&registry, "pypi:llmlint-cli");
            assert_not_answered(&output, &format!("answered HTTP {status}"));
        }
    }

    #[test]
    fn an_unreadable_version_is_not_answered() {
        for body in [
            "not json",
            r#"{"info":{}}"#,
            r#"{"info":{"version":""}}"#,
            r#"{"info":{"version":"1.0\n2.0"}}"#,
        ] {
            let registry = registry(Reply::Status(200, body));
            let output = against(&registry, "pypi:llmlint-cli");
            assert_not_answered(&output, "with no version this probe could read");
        }
        // A packument with no `latest` (every version unpublished) names no
        // version npm would install, which is not evidence of no release.
        for body in [
            r#"{"name":"@llmlint/cli","time":{"unpublished":{}}}"#,
            r#"{"dist-tags":{"latest":null}}"#,
        ] {
            let registry = registry(Reply::Status(200, body));
            let output = against(&registry, "npm:@llmlint/cli");
            assert_not_answered(&output, "with no version this probe could read");
        }
    }

    #[test]
    fn an_unreachable_registry_is_not_answered() {
        // Bind then drop: nothing listens on the port, so the connection is refused.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("http://127.0.0.1:{port}");
        let (output, _home) = run(&["crate:llmlint"], &[(CRATES_URL, &url)]);
        assert_not_answered(&output, "could not read");
    }

    #[test]
    fn a_registry_that_stalls_is_not_answered() {
        let registry = registry(Reply::Stall);
        let output = against(&registry, "crate:llmlint");
        assert_not_answered(&output, "could not read");
        assert!(
            !registry.requests.lock().unwrap().is_empty(),
            "the connection was accepted"
        );
    }

    /// Every run above already has every credential variable unset (the
    /// environment is cleared); this one asserts it answers regardless, and that
    /// credentials planted in the environment, a ~/.curlrc, and a ~/.netrc never
    /// reach the registry.
    #[test]
    fn it_answers_with_no_credential_and_sends_none_it_finds() {
        let npm_registry = registry(Reply::Status(200, NPM_BODY));
        let registry = registry(Reply::Status(200, CRATE_BODY));
        let (output, _home) = run(&["crate:llmlint"], &[(CRATES_URL, &registry.url)]);
        assert_version(&output, "0.4.2");

        const SECRET: &str = "sekrit-probe-credential";
        let home = TempDir::new().unwrap();
        std::fs::write(
            home.path().join(".curlrc"),
            format!("header = \"Authorization: Bearer {SECRET}\"\nnetrc\n"),
        )
        .unwrap();
        std::fs::write(
            home.path().join(".netrc"),
            format!("machine 127.0.0.1 login user password {SECRET}\n"),
        )
        .unwrap();
        std::fs::write(
            home.path().join(".npmrc"),
            format!("//127.0.0.1/:_authToken={SECRET}\n"),
        )
        .unwrap();
        let home_path = home.path().to_str().unwrap().to_owned();
        let mut env = vec![
            (CRATES_URL, registry.url.as_str()),
            ("HOME", home_path.as_str()),
        ];
        for var in [
            "CARGO_REGISTRY_TOKEN",
            "CARGO_REGISTRIES_CRATES_IO_TOKEN",
            "PYPI_TOKEN",
            "PYPI_API_TOKEN",
            "NPM_TOKEN",
            "NODE_AUTH_TOKEN",
            "NPM_CONFIG__AUTHTOKEN",
            "TWINE_USERNAME",
            "TWINE_PASSWORD",
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
        ] {
            env.push((var, SECRET));
        }
        let (output, _scratch) = run(&["crate:llmlint"], &env);
        assert_version(&output, "0.4.2");
        // The same credentials around an npm lookup.
        let npm = npm_registry;
        env.retain(|(key, _)| *key != CRATES_URL);
        env.push((NPM_URL, npm.url.as_str()));
        let (output, _scratch) = run(&["npm:@llmlint/cli"], &env);
        assert_version(&output, "0.4.2");
        let mut requests = registry.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        requests.extend(npm.requests.lock().unwrap().iter().cloned());
        assert_eq!(requests.len(), 3);
        for request in requests.iter() {
            assert!(
                !request.contains(SECRET),
                "a credential reached the registry: {request}"
            );
            assert!(
                !request.to_ascii_lowercase().contains("authorization:"),
                "{request}"
            );
        }
    }

    /// No registry is involved: each of these is refused before any lookup.
    #[test]
    fn an_identifier_other_than_the_declared_ones_is_not_answered() {
        // A registry that would answer, so a wrong answer could not hide behind a
        // lookup failure.
        let registry = registry(Reply::Status(200, CRATE_BODY));
        for (id, reason) in [
            ("llmlint", "expected a registry-qualified"),
            ("gem:llmlint", "publishes to crate:, pypi: and npm: only"),
            ("npm:llmlint", "not a release target of this repository"),
            ("npm:@llmlint", "is not a registry artifact name"),
            ("npm:@/cli", "is not a registry artifact name"),
            ("npm:@llmlint/", "is not a registry artifact name"),
            ("npm:@llmlint/cli/x", "is not a registry artifact name"),
            (
                "npm:@llmlint/cli-linux-x64",
                "not a release target of this repository",
            ),
            (
                "npm:oneharness-cli",
                "not a release target of this repository",
            ),
            (
                "crate:@llmlint/cli",
                "not a release target of this repository",
            ),
            ("crate:", "is not a registry artifact name"),
            ("crate:../llmlint", "is not a registry artifact name"),
            ("pypi:llm lint", "is not a registry artifact name"),
            ("crate:serde", "not a release target of this repository"),
            ("pypi:llmlint", "not a release target of this repository"),
            (
                "pypi:llmlint-test",
                "not a release target of this repository",
            ),
            (
                "crate:llmlint-test-cli",
                "not a release target of this repository",
            ),
            (
                "pypi:onejudge-cli",
                "not a release target of this repository",
            ),
        ] {
            let output = against(&registry, id);
            assert_not_answered(&output, reason);
        }
        assert!(
            registry.requests.lock().unwrap().is_empty(),
            "no lookup was made"
        );
    }

    /// A base-URL override is validated at the boundary: anything but a bare
    /// http(s) origin is not answered, and no request is made.
    #[test]
    fn a_malformed_registry_override_is_not_answered() {
        for base in [
            "file:///etc/passwd",
            "http://user:secret@127.0.0.1:9",
            "http://127.0.0.1:9/elsewhere?x=1",
            "crates.io",
            // A scheme with no host, or a value carrying whitespace.
            "https://",
            "http://",
            "https://crates.io /",
            "https://crates .io",
        ] {
            let (output, _home) = run(&["crate:llmlint"], &[(CRATES_URL, base)]);
            assert_not_answered(&output, "is not a bare http(s)://host[:port] origin");
            let (output, _home) = run(&["npm:@llmlint/cli"], &[(NPM_URL, base)]);
            assert_not_answered(&output, "is not a bare http(s)://host[:port] origin");
        }
    }

    /// No scratch file for the registry's answer: not answered, naming TMPDIR,
    /// and no lookup is made.
    #[test]
    fn a_probe_that_cannot_make_its_scratch_file_is_not_answered() {
        let registry = registry(Reply::Status(200, CRATE_BODY));
        let (output, _home) = run(
            &["crate:llmlint"],
            &[(CRATES_URL, &registry.url), ("TMPDIR", "/nonexistent/tmp")],
        );
        assert_not_answered(&output, "check that TMPDIR is writable");
        assert!(registry.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn the_probe_takes_exactly_one_identifier() {
        for args in [&[][..], &["crate:llmlint", "pypi:llmlint-cli"][..]] {
            let (output, _home) = run(args, &[]);
            assert_not_answered(&output, "exactly one argument");
        }
    }

    /// Network tier: the real public registries answer a version or no release
    /// yet for every declared target, never not answered.
    #[test]
    #[ignore = "network: reads crates.io and PyPI; run via `just test-release-targets`"]
    fn the_public_registries_answer_every_declared_target() {
        for id in [
            "crate:llmlint",
            "pypi:llmlint-cli",
            "crate:llmlint-test",
            "pypi:llmlint-test-cli",
        ] {
            let (output, _home) = run(&[id], &[]);
            assert!(output.status.success(), "{id}: {}", stderr(&output));
            let out = stdout(&output);
            assert!(
                out.is_empty() || (out.ends_with('\n') && out.trim().lines().count() == 1),
                "{id}: {out:?}"
            );
        }
    }
}

/// The one Darwin product (Apple Silicon; Intel macOS is no longer released) is
/// built on the one Mac release job and staged before Linux publication.
#[test]
fn darwin_release_stages_archives_and_wheels_before_linux_publication() {
    let root = repo_root();
    let doc: serde_json::Value =
        serde_saphyr::from_str(&read(&root.join(".github/workflows/release.yml"))).unwrap();
    let jobs = &doc["jobs"];
    assert_eq!(jobs["darwin"]["runs-on"].as_str(), Some("macos-latest"));
    let steps = jobs["darwin"]["steps"].as_array().unwrap();
    // This Linux tier cannot execute Darwin. The native builder journey in
    // tests/release-packaging proves the shared pack/install commands; the artifact
    // contract below reconciles the non-native target, and the declared Mac job
    // executes its installed products natively.
    let wrapper = read(&root.join("scripts/release-darwin.sh"));
    let invocation = wrapper
        .lines()
        .find(|line| line.starts_with("bash scripts/release-packages.sh"))
        .unwrap();
    let targets: Vec<_> = invocation
        .split(" ||")
        .next()
        .unwrap()
        .split_whitespace()
        .skip(3)
        .collect();
    assert_eq!(targets, ["aarch64-apple-darwin"]);
    // The rust-toolchain.toml toolchain, which carries the arm64 Apple target.
    assert!(steps
        .iter()
        .any(|s| s["run"].as_str() == Some("rustup toolchain install")));
    // Native only: no Rosetta install, no x86_64 toolchain or translated run.
    let job = serde_json::to_string(&jobs["darwin"]).unwrap();
    for intel in ["rosetta", "x86_64", "arch -"] {
        assert!(!job.to_lowercase().contains(intel), "{intel} in {job}");
    }
    assert!(steps
        .iter()
        .any(|s| s["run"].as_str() == Some("bash scripts/release-darwin.sh dist")));
    assert!(steps
        .iter()
        .any(|s| s["with"]["name"].as_str() == Some("darwin-archives")));
    assert!(steps
        .iter()
        .any(|s| s["with"]["name"].as_str() == Some("wheels-darwin")));
    assert_eq!(
        jobs["upload-darwin"]["runs-on"].as_str(),
        Some("ubuntu-latest")
    );
    assert_eq!(jobs["upload-darwin"]["needs"].as_str(), Some("darwin"));
    assert!(jobs["publish-pypi"]["needs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str() == Some("darwin")));
    for job in ["upload", "build-wheels"] {
        let targets: std::collections::BTreeSet<_> = jobs[job]["strategy"]["matrix"]["include"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["target"].as_str().unwrap())
            .collect();
        assert_eq!(
            targets,
            std::collections::BTreeSet::from([
                "x86_64-unknown-linux-gnu",
                "aarch64-unknown-linux-gnu",
                "x86_64-pc-windows-msvc"
            ])
        );
    }
}

/// No publication reaches the release, crates.io, PyPI or npm for any platform until the
/// one Mac release job has succeeded: every job whose steps publish (found by what
/// they run, so a new publishing job is held to this too) needs `darwin`, directly
/// or through the jobs it needs.
#[test]
fn every_publishing_job_waits_for_the_mac_release_job() {
    let doc: serde_json::Value =
        serde_saphyr::from_str(&read(&repo_root().join(".github/workflows/release.yml"))).unwrap();
    let jobs = doc["jobs"].as_object().unwrap();
    let needs = |job: &str| -> Vec<String> {
        match &jobs[job]["needs"] {
            serde_json::Value::String(n) => vec![n.clone()],
            serde_json::Value::Array(ns) => {
                ns.iter().map(|n| n.as_str().unwrap().to_string()).collect()
            }
            _ => vec![],
        }
    };
    let waits_for_darwin = |job: &str| -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = needs(job);
        while let Some(next) = stack.pop() {
            if next == "darwin" {
                return true;
            }
            if seen.insert(next.clone()) {
                stack.extend(needs(&next));
            }
        }
        false
    };
    let publishes = |job: &serde_json::Value| -> bool {
        job["steps"].as_array().into_iter().flatten().any(|step| {
            let run = step["run"].as_str().unwrap_or_default();
            let uses = step["uses"].as_str().unwrap_or_default();
            run.contains("gh release upload")
                || run.contains("cargo publish")
                || run.contains("publish-crate.sh")
                || run.contains("npm/publish.mjs")
                || uses.starts_with("taiki-e/upload-rust-binary-action")
                || uses.starts_with("pypa/gh-action-pypi-publish")
        })
    };
    let publishing: BTreeSet<&str> = jobs
        .iter()
        .filter(|(_, job)| publishes(job))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        publishing,
        BTreeSet::from([
            "upload",
            "upload-darwin",
            "publish-crate",
            "publish-pypi",
            "publish-npm",
            "publish-sdk-npm",
            "publish-sdk-pypi",
            "publish-ui-crate",
            "publish-ui-npm",
            "publish-ui-pypi"
        ])
    );
    for job in publishing {
        assert!(
            waits_for_darwin(job),
            "release.yml `{job}` publishes before `darwin` succeeds"
        );
    }
}

/// The verifier restates the builder's supported targets and archive members, so this
/// offline drift gate holds the two scripts to one set each.
#[test]
fn release_verifier_accepts_exactly_what_the_builder_packs() {
    let root = repo_root();
    let builder = read(&root.join("scripts/release-packages.sh"));
    let verifier = read(&root.join("scripts/release-verify.sh"));
    let quoted = |text: &str| -> BTreeSet<String> {
        text.split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    };
    let arms = builder
        .split_once("case \"$target\" in")
        .unwrap()
        .1
        .split_once("*)")
        .unwrap()
        .0;
    let built: BTreeSet<String> = arms
        .lines()
        .filter_map(|line| line.trim().split_once(')'))
        .flat_map(|(pattern, _)| pattern.split('|').map(|t| t.trim().to_owned()))
        .collect();
    let accepted = verifier
        .lines()
        .find(|line| line.contains("require(target in ["))
        .unwrap();
    assert_eq!(quoted(accepted.split_once("], ").unwrap().0), built);
    let packed: BTreeSet<String> = builder
        .lines()
        .find(|line| line.trim_start().starts_with("tar -czf"))
        .unwrap()
        .split_once("-C \"$stage\" ")
        .unwrap()
        .1
        .split(" ||")
        .next()
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let members = verifier
        .lines()
        .find(|line| line.contains("set(t.getnames()) == {"))
        .unwrap()
        .split_once("set(t.getnames()) == {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    assert_eq!(quoted(members), packed);
    assert!(verifier.contains(&format!("len(members) == {}", packed.len())));
}

// The release builders run only on the Linux and macOS release runners.
#[cfg(unix)]
#[test]
fn release_builder_refuses_option_shaped_output_paths() {
    let output = std::process::Command::new("bash")
        .args(["scripts/release-packages.sh", "-p", "aarch64-apple-darwin"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("output path must not start"));
}

// The release builders run only on the Linux and macOS release runners.
#[cfg(unix)]
#[test]
fn darwin_wrapper_names_its_failure_after_the_builders_diagnostic() {
    let temp = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("bash")
        .arg("scripts/release-darwin.sh")
        .arg(temp.path())
        .current_dir(repo_root())
        .env("GITHUB_REF_NAME", "v0.0.0-wrong")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("tag does not match"), "{stderr}");
    assert!(
        stderr.contains("release-darwin: Darwin packaging into"),
        "{stderr}"
    );
}

/// Linux holds the Darwin release scripts and job to the arm64-only contract
/// without building or running a Darwin binary: the builder and verifier refuse
/// the Intel target, the job's staging step names exactly the arm64 bundle, and
/// the macOS CI lane runs the native journey
/// (`darwin_release_job_packs_and_ships_exactly_the_arm64_set` in
/// tests/release-packaging) that builds, stages and uploads the real products.
#[cfg(unix)]
#[test]
fn darwin_release_is_arm64_only_and_proved_natively_on_the_macos_lane() {
    let root = repo_root();
    let manifest: toml::Value = toml::from_str(&read(&root.join("Cargo.toml"))).unwrap();
    let version = manifest["package"]["version"].as_str().unwrap();
    let tag = format!("v{version}");
    let release: serde_json::Value =
        serde_saphyr::from_str(&read(&root.join(".github/workflows/release.yml"))).unwrap();
    let steps = release["jobs"]["darwin"]["steps"].as_array().unwrap();
    // The job installs the rust-toolchain.toml toolchain, whose one Apple target
    // is arm64.
    assert!(
        steps
            .iter()
            .any(|s| s["run"].as_str() == Some("rustup toolchain install")),
        "release.yml's darwin job installs the pinned toolchain"
    );
    let pin: toml::Value = toml::from_str(&read(&root.join("rust-toolchain.toml"))).unwrap();
    let apple: Vec<&str> = pin["toolchain"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.as_str())
        .filter(|t| t.ends_with("-apple-darwin"))
        .collect();
    assert_eq!(apple, ["aarch64-apple-darwin"]);
    let temp = tempfile::tempdir().unwrap();

    // The builder refuses Intel macOS before compiling anything.
    let refused_out = temp.path().join("intel");
    let refused = std::process::Command::new("bash")
        .arg("scripts/release-packages.sh")
        .arg(&refused_out)
        .arg("x86_64-apple-darwin")
        .current_dir(&root)
        .env("GITHUB_REF_NAME", &tag)
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("unsupported target x86_64-apple-darwin")
            && stderr.contains("Intel macOS is no longer released"),
        "{stderr}"
    );
    assert!(fs::read_dir(&refused_out).unwrap().next().is_none());
    // So does the verifier, before it reads any artifact.
    let missing = temp.path().join("missing");
    let verified = std::process::Command::new("bash")
        .arg("scripts/release-verify.sh")
        .args([&missing, &missing, &missing, &missing])
        .args(["x86_64-apple-darwin", version])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!verified.status.success());
    assert!(
        String::from_utf8_lossy(&verified.stderr)
            .contains("unsupported target x86_64-apple-darwin"),
        "{verified:?}"
    );

    // The staging step names exactly the arm64 bundle.
    let builder = temp.path().join("builder");
    fs::create_dir_all(builder.join("dist")).unwrap();
    let bundle = temp.path().join("bundle.json");
    fs::write(&bundle, "fixture attestation bundle").unwrap();
    let stage = steps
        .iter()
        .find(|s| s["name"].as_str() == Some("Stage attestation bundle"))
        .unwrap();
    let staged = std::process::Command::new("bash")
        .args(["-euo", "pipefail", "-c", stage["run"].as_str().unwrap()])
        .current_dir(&builder)
        .env("GITHUB_REF_NAME", &tag)
        .env("BUNDLE", &bundle)
        .output()
        .unwrap();
    assert!(staged.status.success(), "{staged:?}");
    let named: BTreeSet<String> = fs::read_dir(builder.join("dist"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        named,
        BTreeSet::from([format!("llmlint-{tag}-aarch64-apple-darwin.sigstore.json")])
    );

    // The one macOS CI lane, and no other job, runs the native packaging journeys
    // (`just test-packaging` over its tier), whenever the route selects a project
    // with a `packaging` target.
    let ci: serde_json::Value =
        serde_saphyr::from_str(&read(&root.join(".github/workflows/ci.yml"))).unwrap();
    let packaging: Vec<&str> = ci["jobs"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, job)| {
            job["steps"].as_array().is_some_and(|steps| {
                steps.iter().any(|s| {
                    s["run"]
                        .as_str()
                        .is_some_and(|r| r.contains("just test-packaging"))
                        && s["if"].as_str() == Some("needs.policy.outputs.packaging == 'true'")
                })
            })
        })
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(packaging, ["macos"]);
    assert_eq!(
        ci["jobs"]["macos"]["runs-on"].as_str(),
        Some("macos-latest")
    );
}
