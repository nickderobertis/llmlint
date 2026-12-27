//! Config discovery (nested: up the tree *and* down into the subtree), parsing
//! (anchors + `<<` merge keys), and recursive `plugins:` resolution — local files
//! and remote/versioned URLs (see [`crate::io::plugins`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_saphyr::Spanned;

use crate::discovery::{self, DiscoveryPlugin};
use crate::domain::config::{
    Config, FileFilter, HistoryCfg, Provenance, ProvenanceBuilder, Rule, RuleMetadata,
};
use crate::domain::version::{Version, VersionReq};
use crate::errors::{io_err, Error, Result};
use crate::io::assets;
use crate::io::history::registered;
use crate::io::plugins::{self, PluginRef, PluginResolution, ResolveOpts};

/// Maximum depth of transitive `plugins:` resolution. A config's `plugins`
/// pull in further configs, whose own `plugins` are pulled in turn, and so on.
/// Cycles are already made safe by the visited-set dedup (a key is loaded once),
/// so this is a defense-in-depth bound that stops a pathologically deep *acyclic*
/// include graph from exhausting the stack — it surfaces a clear error instead.
const MAX_PLUGIN_DEPTH: usize = 100;

/// Config file names searched for, in priority order, when walking up the tree.
pub const CONFIG_NAMES: &[&str] = &[
    "llmlint.yml",
    "llmlint.yaml",
    ".llmlint.yml",
    ".llmlint.yaml",
];

/// The merged config plus the ordered list of sources that contributed to it
/// (file paths and plugin URLs), for provenance, and the per-rule directory
/// scopes (where each rule's file globs are rooted — see [`RuleScope`]).
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub sources: Vec<SourceKey>,
    /// Per-item provenance: which source contributed each rule, agent, and
    /// top-level setting in `config`. Lets `llmlint config` show where an item
    /// is defined, so a rule can be traced to the file that must be edited.
    pub provenance: Provenance,
    /// What each remote (`plugins:`) URL resolved to — its pin, the version the
    /// fetched document declares, and whether it came from the bundle, the cache,
    /// or the origin. A diagnostic about a rule nothing declares names these, so
    /// a stale cached plugin is read off the message instead of hunted for.
    pub plugins: Vec<PluginResolution>,
    /// Maps each rule name to every directory its file globs are rooted at, each
    /// with the fallback file filter of the config rooted there. With nested
    /// discovery a rule from `a/b/llmlint.yml` is rooted at `a/b`, so its `*.txt`
    /// means `a/b/*.txt`; a rule set several subtree configs include (as a
    /// plugin) is rooted at each of them, and applies under every one. Never
    /// empty for a loaded rule. For explicit `--config` every rule is rooted at
    /// `cwd` alone.
    pub scopes: BTreeMap<String, Vec<RuleScope>>,
    /// Every local file the load read, in load order: each config file (found
    /// by discovery or named by `--config`) and each local `plugins:` file with
    /// the config that named it and the spec as written. `llmlint config
    /// --sources` reports it, so a tool can resolve exactly the files a run
    /// reads without re-implementing discovery (llmlint-test does).
    pub local_files: Vec<LocalFile>,
    /// What each entry of `sources` held when it was read, by that entry.
    pub documents: BTreeMap<SourceKey, Document>,
}

/// One config file or plugin, as the load read it.
#[derive(Debug, Clone)]
pub struct Document {
    pub text: String,
    /// Where it was read from.
    pub read_from: PluginRef,
    /// The version it declares.
    pub version: Option<Version>,
}

/// One local file a config load read (see [`Loaded::local_files`]). A plugin
/// always carries the config that named it and its entry as written; a config
/// never does. In `llmlint config --sources` it is written with `kind` naming
/// the variant (`config` or `plugin`) beside the variant's own fields, so
/// `discovered` appears on a config alone.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalFile {
    /// An llmlint config file.
    Config {
        /// The file's absolute, lexically normalized path.
        path: PathBuf,
        /// Whether llmlint found it by its directory (nested discovery),
        /// rather than a `--config` flag naming it.
        discovered: bool,
    },
    /// A local file a `plugins:` entry loads.
    Plugin {
        /// The file's absolute, lexically normalized path.
        path: PathBuf,
        /// What named it in its `plugins:` list: a config's or local plugin's
        /// path, or a remote plugin's `url[@req]` key.
        referenced_by: String,
        /// The `plugins:` entry as written; when relative, it resolves
        /// against the directory of `referenced_by`.
        reference: String,
    },
}

/// Where a rule's file globs are rooted, and the fallback file filter to use when
/// the rule (and its agent) declare no `files` of their own.
#[derive(Debug, Clone)]
pub struct RuleScope {
    /// The directory the rule's config lived in; globs resolve relative to it.
    pub dir: PathBuf,
    /// The origin config's effective `files` filter (after its own plugins fold
    /// in), used when neither the rule nor its agent overrides `files`.
    pub files: FileFilter,
}

/// Walk up from `start` to the filesystem root, returning the nearest config.
pub fn discover(start: &Path) -> Option<PathBuf> {
    discover_all(start).into_iter().next()
}

/// Walk up from `start` to the filesystem root, collecting **every** config file
/// found along the way, **nearest first**. Within a single directory the first
/// name in [`CONFIG_NAMES`] priority order wins (at most one config per dir).
///
/// This is what makes configs *nest*: a config beside the files being linted, a
/// project config above it, and a user-level config higher still all layer
/// together, with the most-local one treated as the include root so it wins (see
/// [`load`]) — each parent directory's config fills only what nearer ones leave
/// unset, exactly as a plugin would.
pub fn discover_all(start: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dir = Some(start);
    while let Some(d) = dir {
        for name in CONFIG_NAMES {
            let p = d.join(name);
            if p.is_file() {
                found.push(p);
                break; // one config per directory (highest-priority name)
            }
        }
        dir = d.parent();
    }
    found
}

/// Walk **down** through `cwd`'s subtree (gitignore-aware), collecting the config
/// file in each directory *strictly below* `cwd` (one per directory, highest
/// `CONFIG_NAMES` priority). This is the cascade half of nested discovery: a
/// config in a subdirectory governs the files under it ("parts of a project"),
/// with its globs rooted at its own directory. `cwd`'s own config is found by
/// [`discover_all`], so it is excluded here. Returns paths sorted for determinism.
pub fn discover_subtree(cwd: &Path) -> Vec<PathBuf> {
    let prio = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| CONFIG_NAMES.iter().position(|c| *c == n))
    };
    // One chosen config per directory; keep the highest-priority name present.
    let mut by_dir: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for entry in WalkBuilder::new(cwd).hidden(false).build().flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(p) = prio(path) else { continue };
        let Some(dir) = path.parent() else { continue };
        if dir == cwd {
            continue; // cwd's own config is discover_all's job
        }
        match by_dir.get(dir) {
            Some(existing) if prio(existing).unwrap_or(usize::MAX) <= p => {}
            _ => {
                by_dir.insert(dir.to_path_buf(), path.to_path_buf());
            }
        }
    }
    by_dir.into_values().collect()
}

/// Parse one YAML document into a [`Config`]. The YAML parser resolves anchors
/// and merge keys; the map adapter only rejects the retired top-level `include`.
pub fn parse(text: &str, origin: &str) -> Result<Config> {
    if holds_discovery(text) {
        // First, for the messages that repeat nothing of what an entry holds.
        discovery_entries(text, origin)?;
    }
    serde_saphyr::from_str::<ConfigDocument>(text)
        .map(|document| document.0)
        .map_err(|error| match unknown_metadata(text) {
            Some(message) => Error::ConfigParse {
                path: origin.to_string(),
                message,
            },
            None => parse_error(text, origin, &error),
        })
}

/// What is wrong with the first rule whose `metadata` holds a key llmlint does not
/// know. The parser's own error shows the line and not whose it is.
fn unknown_metadata(text: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Rules {
        rules: Vec<MetadataKeys>,
    }
    #[derive(Deserialize)]
    struct MetadataKeys {
        name: String,
        #[serde(default)]
        metadata: Option<BTreeMap<String, IgnoredAny>>,
    }
    let config: Rules = serde_saphyr::from_str(text).ok()?;
    config.rules.into_iter().find_map(|rule| {
        rule.metadata?.into_keys().find_map(|key| {
            let alone = serde_json::json!({ key: null });
            let error = serde_json::from_value::<RuleMetadata>(alone).err()?;
            Some(format!("rule {:?}: metadata: {error}", rule.name))
        })
    })
}

fn parse_error(text: &str, origin: &str, error: &serde_saphyr::Error) -> Error {
    Error::ConfigParse {
        path: origin.to_string(),
        // The lines around a mistake can hold a credential written where a
        // variable's name goes.
        message: match holds_discovery(text) {
            true => error.without_snippet().to_string(),
            false => error.to_string(),
        },
    }
}

/// Whether `text` can hold `history.discovery`: a cheap look before reading it
/// again for that alone. A backslash can spell the key another way.
fn holds_discovery(text: &str) -> bool {
    text.contains("discovery") || text.contains('\\')
}

/// A config with nothing read of it but `history.discovery`, as a `T`.
#[derive(Deserialize)]
struct DiscoveryAlone<T> {
    #[serde(default = "Option::default")]
    history: Option<HistoryAlone<T>>,
}

#[derive(Deserialize)]
struct HistoryAlone<T> {
    #[serde(default = "Option::default")]
    discovery: Option<T>,
}

fn discovery_alone<T: serde::de::DeserializeOwned>(
    text: &str,
) -> std::result::Result<Option<T>, serde_saphyr::Error> {
    Ok(serde_saphyr::from_str::<Option<DiscoveryAlone<T>>>(text)?
        .and_then(|config| config.history)
        .and_then(|history| history.discovery))
}

/// The line `text` holds `history.discovery` at, where it does.
fn discovery_line(text: &str) -> Option<u64> {
    let found: Spanned<IgnoredAny> = discovery_alone(text).ok()??;
    Some(found.referenced.line())
}

/// The entries of `history.discovery` in the config `origin`, a malformed one
/// refused by its line. `None` where it has none, or is no config to begin with,
/// which reading it whole refuses.
fn discovery_entries(text: &str, origin: &str) -> Result<Option<Vec<DiscoveryPlugin>>> {
    if discovery_line(text).is_none() {
        return Ok(None);
    }
    let refused = |message: String, line: Option<u64>| {
        let at = line.map(|line| format!(", line {line}"));
        Error::DiscoveryEntry(format!(
            "{message} (from {origin}{})",
            at.unwrap_or_default()
        ))
    };
    let entries: Vec<Spanned<DiscoveryPlugin>> = discovery_alone(text)
        .map_err(|e| {
            let message = e.without_snippet().to_string();
            let line = e.location().map(|at| at.line());
            // It ends in the place, which is said once and in one way.
            let said = message.split(" at line ").next().unwrap_or(&message);
            refused(said.to_string(), line)
        })?
        .unwrap_or_default();
    let mut plugins: Vec<DiscoveryPlugin> = Vec::new();
    for entry in entries {
        let line = entry.referenced.line();
        plugins.push(entry.value);
        discovery::check(&plugins).map_err(|message| refused(message, Some(line)))?;
    }
    Ok(Some(plugins))
}

/// The user-level config: the one in the home directory.
fn user_level_config() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    CONFIG_NAMES
        .iter()
        .map(|name| home.join(name))
        .find(|path| path.is_file())
}

/// The plugins the user-level config registers, and its path; `None` where it
/// registers none. Any other mistake in that config is for what reads it whole.
pub fn user_level_discovery() -> Result<Option<(PathBuf, Vec<DiscoveryPlugin>)>> {
    let Some(path) = user_level_config() else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| io_err(format!("reading config {}", path.display()), e))?;
    if !holds_discovery(&text) {
        return Ok(None);
    }
    let origin = path.display().to_string();
    if let Err(e) = discovery_alone::<IgnoredAny>(&text) {
        // One that may name plugins, however the key is spelled, must not read as
        // naming none.
        return Err(parse_error(&text, &origin, &e));
    }
    Ok(discovery_entries(&text, &origin)?.map(|plugins| (path, plugins)))
}

/// The `history.dir` of the user-level config, with no other config looked for and
/// nothing else in that one judged. One that is no path, or a config nothing can be read
/// of, is refused.
pub fn user_level_history_dir() -> Result<Option<String>> {
    let Some(path) = user_level_config() else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| io_err(format!("reading config {}", path.display()), e))?;
    history_dir_alone(&text).map_err(|e| parse_error(&text, &path.display().to_string(), &e))
}

/// `history.dir` of the config `text`, by the names [`Config`] gives it.
fn history_dir_alone(text: &str) -> std::result::Result<Option<String>, serde_saphyr::Error> {
    #[derive(Deserialize)]
    struct DirAlone {
        #[serde(default)]
        history: Option<HistoryDir>,
    }
    #[derive(Deserialize)]
    struct HistoryDir {
        #[serde(default)]
        dir: Option<String>,
    }
    Ok(serde_saphyr::from_str::<Option<DirAlone>>(text)?
        .and_then(|config| config.history)
        .and_then(|history| history.dir))
}

/// The settings of the configs at and around `cwd`, for a command about past runs:
/// those stay readable where no config, or a broken one, is. Only a mistake over
/// what history asks is refused.
pub fn load_for_history(cwd: &Path) -> Result<Config> {
    match load(&[], cwd) {
        Ok(loaded) => Ok(loaded.config),
        Err(e @ (Error::DiscoveryMisplaced { .. } | Error::DiscoveryEntry(_))) => Err(e),
        Err(_) => Ok(Config::default()),
    }
}

/// Refuse `history.discovery` in `text`, read from anywhere but the user-level
/// config.
fn refuse_misplaced_discovery(node: &Node, text: &str, origin: &str) -> Result<()> {
    if !holds_discovery(text) {
        return Ok(());
    }
    let Some(line) = discovery_line(text) else {
        return Ok(());
    };
    // Compared as the disk has them: a home can be reached through a link.
    let real = |path: PathBuf| std::fs::canonicalize(path).ok();
    let read = node.local_path().and_then(real);
    if read.is_some() && read == user_level_config().and_then(real) {
        return Ok(());
    }
    Err(Error::DiscoveryMisplaced {
        config: format!("{origin}, line {line}"),
    })
}

/// [`load`], for telling a person where each setting comes from: the user-level
/// config's `history.discovery` holds wherever `cwd` is, with or without a config
/// there.
pub fn load_with_user_level(entries: &[PathBuf], cwd: &Path) -> Result<Loaded> {
    let user_level = user_level_discovery()?;
    let set = user_level.is_some() || std::env::var_os(registered::VARIABLE).is_some();
    let mut loaded = match load(entries, cwd) {
        Err(Error::ConfigNotFound { .. }) if set => Loaded {
            config: Config::default(),
            sources: Vec::new(),
            provenance: Provenance::default(),
            plugins: Vec::new(),
            scopes: BTreeMap::new(),
            local_files: Vec::new(),
            documents: BTreeMap::new(),
        },
        loaded => loaded?,
    };
    if let Some((path, plugins)) = user_level {
        let key = SourceKey::local(&path);
        loaded.config.history.discovery = Some(plugins);
        loaded
            .provenance
            .settings
            .insert("history.discovery".to_string(), key.as_str().to_string());
        if !loaded.sources.contains(&key) {
            loaded.sources.push(key);
        }
    }
    Ok(loaded)
}

struct ConfigDocument(Config);

impl<'de> serde::Deserialize<'de> for ConfigDocument {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct DocumentVisitor;
        impl<'de> serde::de::Visitor<'de> for DocumentVisitor {
            type Value = ConfigDocument;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an llmlint configuration mapping")
            }

            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(ConfigDocument(Config::default()))
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                Config::deserialize(serde::de::value::MapAccessDeserializer::new(ConfigKeys(
                    map,
                )))
                .map(ConfigDocument)
            }
        }
        deserializer.deserialize_any(DocumentVisitor)
    }
}

/// Inspect keys while the typed config consumes the same map, without buffering
/// values (which would discard the parser's field positions on errors).
struct ConfigKeys<M>(M);

impl<'de, M: serde::de::MapAccess<'de>> serde::de::MapAccess<'de> for ConfigKeys<M> {
    type Error = M::Error;

    fn next_key_seed<K: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> std::result::Result<Option<K::Value>, M::Error> {
        use serde::de::{Error, IntoDeserializer};
        let Some(key) = self.0.next_key::<String>()? else {
            return Ok(None);
        };
        if key == "include" {
            return Err(M::Error::custom("top-level `include` was renamed to `plugins` (it pulls in other configs; `files.include` is the file glob). Rename the key to `plugins`."));
        }
        seed.deserialize(key.into_deserializer()).map(Some)
    }

    fn next_value_seed<V: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> std::result::Result<V::Value, M::Error> {
        self.0.next_value_seed(seed)
    }
}

/// Load and merge config. With explicit `--config` entries this is
/// `load_explicit` (the files merged into one config, all globs rooted at
/// `cwd`, no cascade); otherwise it is nested `load_discovered` — every config
/// found walking up from `cwd` *and* down through its subtree, with each rule
/// scoped to its own config's directory.
///
/// In both paths a config's `plugins` (local files or remote/versioned URLs) are
/// merged recursively and **nearer the root wins**: a config's own settings take
/// precedence over its plugins', a plugin's over its own plugins', and an
/// earlier-listed plugin over a later sibling (see [`Config::merge_plugin`]). Each
/// pulled-in config's own `plugins` are resolved transitively; diamonds and cycles
/// are de-duplicated by absolute path / plugin key, and the transitive depth is
/// bounded by `MAX_PLUGIN_DEPTH`.
pub fn load(entries: &[PathBuf], cwd: &Path) -> Result<Loaded> {
    load_with_targets(entries, cwd, &[])
}

/// Like [`load`], but the cascade is **relevance-gated** by `explicit_files` (the
/// files named on the command line, relative to `cwd` or absolute). When that list
/// is non-empty, a subtree config is loaded only when at least one passed file
/// lives under its directory — so linting one area never loads (or fetches the
/// plugins of, or trips a name clash in) an unrelated subtree's config. An empty
/// list keeps the full cascade (a discovery run lints everything its configs
/// match). The walk-up half and explicit `--config` are never gated.
pub fn load_with_targets(
    entries: &[PathBuf],
    cwd: &Path,
    explicit_files: &[PathBuf],
) -> Result<Loaded> {
    if entries.is_empty() {
        load_discovered(cwd, explicit_files)
    } else {
        load_explicit(entries, cwd)
    }
}

/// Build a [`Loaded`] from the **bundled config-lint plugin alone** — no config
/// discovery, no network — with every rule rooted at `cwd`. This backs the
/// `llmlint lint-config` subcommand: it lints llmlint config files with the
/// bundled rules without requiring the user to have added the plugin to their own
/// config (that additive path stays available; see [`crate::io::assets`]). The
/// config-lint agent scopes its own rules to config-file globs, so the run always
/// targets configuration rather than source.
pub fn load_config_lint(cwd: &Path) -> Result<Loaded> {
    let mut config = parse(assets::CONFIG_LINT_PLUGIN, assets::CONFIG_LINT_URL)?;
    // The bundled plugin declares no `override` rules, but resolve for parity with
    // the discovery paths so validation downstream sees the same shape.
    crate::domain::config::resolve_overrides(&mut config)?;
    let scope = RuleScope {
        dir: cwd.to_path_buf(),
        files: config.files.clone(),
    };
    let scopes = config
        .rules
        .iter()
        .map(|r| (r.name.clone(), vec![scope.clone()]))
        .collect();
    let mut prov = ProvenanceBuilder::default();
    prov.record(&config, assets::CONFIG_LINT_URL);
    let resolution = PluginResolution {
        url: assets::CONFIG_LINT_URL.to_string(),
        // Force-loaded from the embedded copy rather than requested by a config,
        // so there is no pin to satisfy.
        resolved: plugins::Resolved::Unpinned {
            version: config.version.clone(),
        },
        origin: plugins::Origin::Bundled,
    };
    let key = SourceKey::remote(assets::CONFIG_LINT_URL, None);
    let document = Document {
        text: assets::CONFIG_LINT_PLUGIN.to_string(),
        read_from: PluginRef::Remote {
            url: assets::CONFIG_LINT_URL.to_string(),
            req: None,
        },
        version: config.version.clone(),
    };
    Ok(Loaded {
        config,
        sources: vec![key.clone()],
        provenance: prov.finish(),
        plugins: vec![resolution],
        scopes,
        local_files: Vec::new(),
        documents: BTreeMap::from([(key, document)]),
    })
}

/// The `history` settings a run of `lint-config` in `cwd` records by: those of the
/// configs at `cwd` and above, nearest first. The bundled rules are judged without
/// the project's config, yet what a project says of its history holds for every run
/// in it. A config that does not parse is `lint`'s to refuse, and one's plugins,
/// which may need fetching, are not read.
pub fn history_settings(cwd: &Path) -> HistoryCfg {
    let mut settings = HistoryCfg::default();
    for path in discover_all(cwd) {
        let read = std::fs::read_to_string(&path).ok();
        if let Some(config) = read.and_then(|text| parse(&text, "").ok()) {
            settings.merge_under(config.history);
        }
    }
    settings
}

/// Whether `file` (CLI-given, relative to `cwd` or absolute) lives under `dir`.
fn file_under(cwd: &Path, dir: &Path, file: &Path) -> bool {
    let abs = if file.is_absolute() {
        file.to_path_buf()
    } else {
        cwd.join(file)
    };
    normalize(&abs).starts_with(dir)
}

/// Explicit `--config`: load + merge the given files into one config (no cascade,
/// all globs rooted at `cwd`). The first entry supplies the top-level scalars, the
/// rest contribute rules/agents — exactly the pre-nesting behavior.
fn load_explicit(entries: &[PathBuf], cwd: &Path) -> Result<Loaded> {
    let opts = ResolveOpts::from_env()?;
    // One visited set across every entry: all of them merge into one config
    // rooted at `cwd`, so a plugin two entries share loads once.
    let mut visited: BTreeSet<SourceKey> = BTreeSet::new();
    let mut read = ReadOnce::default();
    let mut sources: Vec<SourceKey> = Vec::new();
    let mut resolutions: Vec<PluginResolution> = Vec::new();
    let mut prov = ProvenanceBuilder::default();
    let mut acc: Option<Config> = None;
    let mut origins = Origins::default();

    let mut locals: Vec<LocalFile> = Vec::new();
    for path in entries {
        let node = Node::File(absolutize(path, cwd));
        locals.push(LocalFile::Config {
            path: node.local_path().expect("an entry config is a local file"),
            discovered: false,
        });
        load_node(
            node,
            0,
            &opts,
            &mut visited,
            &mut read,
            &mut sources,
            &mut resolutions,
            &mut prov,
            &mut locals,
            true, // explicit entries are session settings sources
            &mut acc,
            &mut origins,
        )?;
    }

    let mut config = acc.unwrap_or_default();
    // After every plugin is folded in, layer `override` rules onto the base rule
    // they extend (and surface a duplicate name that didn't opt into `override`).
    // Resolve first so `prov.finish()` sees validated rules (one base per name).
    crate::domain::config::resolve_overrides(&mut config)?;
    // Every rule is rooted at cwd against the merged global filter.
    let scope = RuleScope {
        dir: cwd.to_path_buf(),
        files: config.files.clone(),
    };
    let scopes = config
        .rules
        .iter()
        .map(|r| (r.name.clone(), vec![scope.clone()]))
        .collect();
    Ok(Loaded {
        config,
        sources,
        provenance: prov.finish(),
        plugins: resolutions,
        scopes,
        local_files: locals,
        documents: read.documents(),
    })
}

/// One discovered config and its directory, plus how far it sits from `cwd` and
/// in which direction. Drives both ordering (nearest-`cwd` wins) and the
/// settings-vs-scope split (descendants scope rules but never retune the session).
struct Unit {
    path: PathBuf,
    dir: PathBuf,
    distance: usize,
    is_descendant: bool,
}

/// Nested discovery: merge **every** config found walking up from `cwd` to the
/// filesystem root *and* down through `cwd`'s subtree. Settings (model, timeout,
/// template, rationales, default `files`) come from `cwd`-and-up only, nearest
/// wins; agents and rules come from all configs. Each rule is **scoped to its own
/// config's directory** — its globs root there (so a subtree config's `*.txt`
/// means `<that dir>/*.txt`) — while resolved paths stay relative to `cwd`. Rule
/// names share one namespace, so `override` extends across the chain and a genuine
/// duplicate name is still an error.
fn load_discovered(cwd: &Path, explicit_files: &[PathBuf]) -> Result<Loaded> {
    let ancestors = discover_all(cwd);
    let all_descendants = discover_subtree(cwd);
    // "Is the project configured at all?" is decided on the *full* discovered set,
    // so a project whose only config sits in an unrelated subtree is still a valid
    // (zero-rule) run rather than a ConfigNotFound when that subtree is gated out.
    if ancestors.is_empty() && all_descendants.is_empty() {
        return Err(Error::ConfigNotFound {
            names: CONFIG_NAMES.join(", "),
            dir: cwd.display().to_string(),
        });
    }
    // Relevance-gate the cascade: with explicit CLI files, keep only the subtree
    // configs that actually govern a passed file (its directory contains one). With
    // no explicit files every subtree config stays — each one decides what its own
    // area lints, so none can be ruled out up front.
    let descendants: Vec<PathBuf> = if explicit_files.is_empty() {
        all_descendants
    } else {
        all_descendants
            .into_iter()
            .filter(|path| {
                let dir = path.parent().unwrap_or(cwd);
                explicit_files.iter().any(|f| file_under(cwd, dir, f))
            })
            .collect()
    };

    // Order all units nearest-`cwd` first; on a tie, ancestors (the broader,
    // project-level configs) before descendants, then by path for determinism.
    let mut units: Vec<Unit> = Vec::new();
    for path in &ancestors {
        let dir = path.parent().unwrap_or(cwd).to_path_buf();
        let distance = cwd.strip_prefix(&dir).map_or(0, |r| r.components().count());
        units.push(Unit {
            path: path.clone(),
            dir,
            distance,
            is_descendant: false,
        });
    }
    for path in &descendants {
        let dir = path.parent().unwrap_or(cwd).to_path_buf();
        let distance = dir.strip_prefix(cwd).map_or(0, |r| r.components().count());
        units.push(Unit {
            path: path.clone(),
            dir,
            distance,
            is_descendant: true,
        });
    }
    units.sort_by(|a, b| {
        a.distance
            .cmp(&b.distance)
            .then(a.is_descendant.cmp(&b.is_descendant))
            .then_with(|| a.path.cmp(&b.path))
    });

    let opts = ResolveOpts::from_env()?;
    // Each unit walks its own include chain with its own visited set, so a rule
    // set several units include folds into every one of them (and its rules are
    // rooted at each); a diamond or cycle *within* one chain still loads once.
    // What a file holds is read, fetched and recorded once across all units.
    let mut read = ReadOnce::default();
    let mut sources: Vec<SourceKey> = Vec::new();
    let mut resolutions: Vec<PluginResolution> = Vec::new();
    // Provenance is recorded across units in the same nearest-`cwd`-first order, so
    // first-writer-wins for settings/agents matches the merge; subtree units record
    // only their items (settings come from `cwd`-and-up only).
    let mut prov = ProvenanceBuilder::default();

    let mut session = Config::default();
    // Each rule declaration once, keyed by the file that declares it, with every
    // unit scope it reaches, in nearest-`cwd`-first order. A rule set two units
    // include is one entry holding both scopes, never two same-named rules; the
    // same name declared by two *different* files stays two entries, which
    // `resolve_overrides` refuses as a duplicate.
    let mut scoped: Vec<ScopedRule> = Vec::new();
    // Where each agent's *winning* definition came from: the file declaring it,
    // and every unit whose include chain reached that file (see [`AgentSite`]).
    // Used to reject a descendant agent leaking into a rule outside its
    // directory — see the footgun check after the merge.
    let mut agent_origin: BTreeMap<String, (Option<SourceKey>, Vec<AgentSite>)> = BTreeMap::new();

    let mut locals: Vec<LocalFile> = Vec::new();
    for unit in &units {
        let mut acc: Option<Config> = None;
        let mut origins = Origins::default();
        let node = Node::File(unit.path.clone());
        locals.push(LocalFile::Config {
            path: node.local_path().expect("an entry config is a local file"),
            discovered: true,
        });
        load_node(
            node,
            0,
            &opts,
            &mut BTreeSet::new(),
            &mut read,
            &mut sources,
            &mut resolutions,
            &mut prov,
            &mut locals,
            !unit.is_descendant,
            &mut acc,
            &mut origins,
        )?;
        let Some(unit_cfg) = acc else { continue };
        let scope = RuleScope {
            dir: unit.dir.clone(),
            files: unit_cfg.files.clone(),
        };
        // Agents from every config; nearest-`cwd` wins on a name clash. Record the
        // winner's origin the same way (first write wins) so the footgun check
        // below sees where each effective agent was actually defined.
        // A unit that reaches the winning definition's own file (a rule set
        // several units include) is one more site of that same agent.
        for (name, agent) in &unit_cfg.agents {
            let site = AgentSite {
                dir: unit.dir.clone(),
                is_descendant: unit.is_descendant,
                path: unit.path.clone(),
            };
            let origin = origins.agents.get(name).cloned();
            match agent_origin.get_mut(name) {
                None => {
                    session.agents.insert(name.clone(), agent.clone());
                    agent_origin.insert(name.clone(), (origin, vec![site]));
                }
                Some((winner, sites)) if *winner == origin => sites.push(site),
                Some(_) => {}
            }
        }
        // Session-level settings only from `cwd`-and-up, nearest wins.
        if !unit.is_descendant {
            fold_session_settings(&mut session, &unit_cfg);
        }
        // `load_node` records one origin per rule, in the order it folds rules in.
        debug_assert_eq!(origins.rules.len(), unit_cfg.rules.len());
        // A declaration is its file, its name, and which occurrence of that name
        // in that file it is — so a file naming one rule twice stays two
        // declarations (the duplicate error), while a later unit reaching the same
        // file matches each one up.
        let mut nth: BTreeMap<(&SourceKey, &str), usize> = BTreeMap::new();
        for (rule, origin) in unit_cfg.rules.iter().zip(&origins.rules) {
            let n = nth.entry((origin, rule.name.as_str())).or_default();
            let occurrence = *n;
            *n += 1;
            match scoped
                .iter_mut()
                .filter(|s| s.origin == *origin && s.rule.name == rule.name)
                .nth(occurrence)
            {
                Some(seen) => seen.scopes.push(scope.clone()),
                None => scoped.push(ScopedRule {
                    rule: rule.clone(),
                    origin: origin.clone(),
                    scopes: vec![scope.clone()],
                }),
            }
        }
    }

    // Scopes per rule name from its definition (base) site, falling back to the
    // first occurrence — so a rule's globs root where it is defined (at every
    // unit that includes the file defining it), matching the `source` its
    // provenance reports. Then resolve overrides on the global rule list (which
    // keeps that first occurrence).
    let mut scopes: BTreeMap<String, Vec<RuleScope>> = BTreeMap::new();
    for entry in scoped.iter().filter(|s| !s.rule.r#override) {
        scopes
            .entry(entry.rule.name.clone())
            .or_insert_with(|| entry.scopes.clone());
    }
    for entry in &scoped {
        scopes
            .entry(entry.rule.name.clone())
            .or_insert_with(|| entry.scopes.clone());
    }
    session.rules = scoped.into_iter().map(|s| s.rule).collect();
    crate::domain::config::resolve_overrides(&mut session)?;
    scopes.retain(|name, _| session.rules.iter().any(|r| &r.name == name));

    // Footgun guard: a subtree (descendant) config's agent must not silently change
    // how a rule *outside* that subtree is judged. Agents share one namespace across
    // the whole cascade (a descendant rule may use a descendant agent), but a rule
    // whose own config sits outside the agent's directory picking up that agent's
    // harness/model/prompt would let a nested folder retune linting for files it
    // doesn't own. Reject it: the agent must live at or above the rule (move it up,
    // or define one where the rule lives). Session settings are already gated to
    // `cwd`-and-up; this closes the same leak for the agent namespace.
    let mut leaks: Vec<String> = Vec::new();
    for rule in &session.rules {
        let agent_name = rule.agent.as_deref().unwrap_or("default");
        let Some((_, sites)) = agent_origin.get(agent_name) else {
            continue; // implicit/undefined agent — synthesized default, no origin
        };
        if sites.iter().any(|site| !site.is_descendant) {
            continue; // defined at `cwd`-or-above: legitimately shared downward
        }
        let fallback = [cwd.to_path_buf()];
        let rule_dirs: Vec<&Path> = match scopes.get(&rule.name) {
            Some(all) => all.iter().map(|s| s.dir.as_path()).collect(),
            None => fallback.iter().map(PathBuf::as_path).collect(),
        };
        let first = &sites[0];
        for rule_dir in rule_dirs {
            if !sites.iter().any(|site| rule_dir.starts_with(&site.dir)) {
                leaks.push(format!(
                    "  rule {:?} uses agent {:?} defined in the subtree config {} — a \
                     subtree config's agent may only be used by rules under its own \
                     directory ({}); move the agent to a config at or above the rule, or \
                     define the agent where the rule lives",
                    rule.name,
                    agent_name,
                    first.path.display(),
                    first.dir.display(),
                ));
            }
        }
    }
    if !leaks.is_empty() {
        leaks.sort();
        leaks.dedup();
        return Err(Error::InvalidConfig(format!(
            "a subtree config's agent leaks into rules outside its directory:\n{}",
            leaks.join("\n")
        )));
    }

    Ok(Loaded {
        config: session,
        sources,
        provenance: prov.finish(),
        plugins: resolutions,
        scopes,
        local_files: locals,
        documents: read.documents(),
    })
}

/// Which file (or plugin key) each item folded into one include chain's config
/// came from: one entry per rule, index for index with its `rules`, and the
/// winning definition of each agent.
#[derive(Default)]
struct Origins {
    rules: Vec<SourceKey>,
    agents: BTreeMap<String, SourceKey>,
}

/// The identity of one config file or plugin a load reads: a local file's
/// absolute, lexically normalized path, or a remote plugin's `url[@pin]` key.
/// Only [`SourceKey::local`] and [`SourceKey::remote`] build one, so the visited
/// set, the read cache, and every rule and agent declaration compare by that one
/// normalization — the identity that decides whether two units reached the *same*
/// declaration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct SourceKey(String);

impl SourceKey {
    /// The file at `path`.
    pub fn local(path: &Path) -> Self {
        SourceKey(normalize(path).display().to_string())
    }

    /// The plugin at `url`, by the version it is pinned to.
    pub fn remote(url: &str, pin: Option<&VersionReq>) -> Self {
        SourceKey(match pin {
            Some(pin) => format!("{url}@{pin}"),
            None => url.to_string(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Provenance names a source by the same text, which finds what was read of it.
impl std::borrow::Borrow<str> for SourceKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// One discovered unit whose include chain reached an agent's winning
/// definition: its directory, whether it is a subtree descendant, and its config
/// path for diagnostics.
struct AgentSite {
    dir: PathBuf,
    is_descendant: bool,
    path: PathBuf,
}

/// One rule declaration in a discovered load: the rule, the file (or plugin
/// key) declaring it, and the scope of every unit whose include chain reached
/// that file.
struct ScopedRule {
    rule: Rule,
    origin: SourceKey,
    scopes: Vec<RuleScope>,
}

/// What each config file or plugin key held, read (and, for a URL, fetched) once
/// per load however many include chains reach it. Its source, URL resolution and
/// provenance are recorded on that first read; `settings_recorded` notes whether
/// its top-level settings were recorded too, so a file first reached by a
/// subtree chain and later by a session one still traces its settings.
#[derive(Default)]
struct ReadOnce {
    files: BTreeMap<SourceKey, ReadFile>,
}

struct ReadFile {
    text: String,
    read_from: PluginRef,
    version: Option<Version>,
    base_dir: Option<PathBuf>,
    settings_recorded: bool,
}

impl ReadOnce {
    fn documents(self) -> BTreeMap<SourceKey, Document> {
        self.files
            .into_iter()
            .map(|(key, file)| {
                let document = Document {
                    text: file.text,
                    read_from: file.read_from,
                    version: file.version,
                };
                (key, document)
            })
            .collect()
    }
}

/// Fold a `cwd`-or-ancestor config's session-level settings under `session`
/// (first-writer-wins, so the nearer-`cwd` config already in `session` keeps its
/// values). Agents and rules are handled by the caller; this is scalars + the
/// default file filter only. `oneharness.config` is layered, not replaced: the
/// ancestor's files go beneath the nearer config's (see
/// [`crate::domain::config::OneharnessCfg::merge_under`]).
fn fold_session_settings(session: &mut Config, unit: &Config) {
    session.version = session.version.take().or_else(|| unit.version.clone());
    session.prompt_template = session
        .prompt_template
        .take()
        .or_else(|| unit.prompt_template.clone());
    if session.files.is_empty() {
        session.files = unit.files.clone();
    }
    session.oneharness.merge_under(unit.oneharness.clone());
    session.rationales = session.rationales.or(unit.rationales);
    session.rationale_placeholder_pattern = session
        .rationale_placeholder_pattern
        .take()
        .or_else(|| unit.rationale_placeholder_pattern.clone());
    session.diff_base = session.diff_base.take().or_else(|| unit.diff_base.clone());
    session.max_prompt_chars = session.max_prompt_chars.or(unit.max_prompt_chars);
    session.unknown_rule_ignores = session.unknown_rule_ignores.or(unit.unknown_rule_ignores);
    session.history.merge_under(unit.history.clone());
}

enum Node {
    File(PathBuf),
    /// A URL plugin: the bare URL and an optional version pin. The text is
    /// fetched in [`Node::read`] — after the visited check — so a diamond never
    /// refetches.
    Remote {
        url: String,
        req: Option<VersionReq>,
    },
}

impl Node {
    /// Parse a `plugins:` spec into a node. Pure: no I/O happens here (so a
    /// duplicate is skipped before any fetch).
    fn resolve(spec: &str, base_dir: Option<&Path>) -> Result<Node> {
        match plugins::parse_spec(spec)? {
            plugins::PluginRef::Local(p) => {
                let abs = if p.is_absolute() {
                    p
                } else {
                    match base_dir {
                        Some(d) => d.join(p),
                        None => {
                            return Err(Error::InvalidConfig(format!(
                                "cannot resolve relative plugin {spec:?} from a remote plugin"
                            )))
                        }
                    }
                };
                Ok(Node::File(abs))
            }
            plugins::PluginRef::Remote { url, req } => Ok(Node::Remote { url, req }),
        }
    }

    fn key(&self) -> SourceKey {
        match self {
            Node::File(path) => SourceKey::local(path),
            Node::Remote { url, req } => SourceKey::remote(url, req.as_ref()),
        }
    }

    fn read_from(&self) -> PluginRef {
        match self {
            Node::File(path) => PluginRef::Local(normalize(path)),
            Node::Remote { url, req } => PluginRef::Remote {
                url: url.clone(),
                req: req.clone(),
            },
        }
    }

    /// A local file's absolute, lexically normalized path; `None` for a remote
    /// plugin.
    fn local_path(&self) -> Option<PathBuf> {
        match self {
            Node::File(p) => Some(normalize(p)),
            Node::Remote { .. } => None,
        }
    }

    /// Returns `(text, base_dir_for_relative_plugins, resolution)`. The third
    /// element is `Some` only for a URL plugin, and records what it resolved to.
    fn read(
        &self,
        opts: &ResolveOpts,
    ) -> Result<(String, Option<PathBuf>, Option<PluginResolution>)> {
        match self {
            Node::File(p) => {
                let text = std::fs::read_to_string(p)
                    .map_err(|e| io_err(format!("reading config {}", p.display()), e))?;
                Ok((text, p.parent().map(Path::to_path_buf), None))
            }
            // Remote plugins can pull in further URL plugins, but not relative
            // file paths (there is no local base directory).
            Node::Remote { url, req } => {
                let resolved = plugins::load_remote(url, req, opts)?;
                Ok((resolved.text, None, Some(resolved.info)))
            }
        }
    }
}

// One recursive walk threads every accumulator a load builds — sources, plugin
// resolutions, provenance, the merged config — through each node in one order.
// Bundling them into a context struct would only rename the same arguments while
// hiding that each is `&mut` and written in that order, so the list stands.
#[allow(clippy::too_many_arguments)]
fn load_node(
    node: Node,
    depth: usize,
    opts: &ResolveOpts,
    // The keys already loaded along this include chain (a diamond or cycle in
    // it loads once).
    visited: &mut BTreeSet<SourceKey>,
    // What every file the load has read holds; see [`ReadOnce`].
    read: &mut ReadOnce,
    sources: &mut Vec<SourceKey>,
    // What each URL plugin resolved to, in load order (for diagnostics).
    resolutions: &mut Vec<PluginResolution>,
    prov: &mut ProvenanceBuilder,
    // Every local file read, and each local plugin reference (see
    // `Loaded::local_files`); a reference is recorded even when its file was
    // already loaded, so every config naming a file is listed.
    locals: &mut Vec<LocalFile>,
    // Whether this node's top-level settings count as a setting's source. True for
    // entry files and `cwd`-and-up discovered configs; false for a cascaded subtree
    // config, whose settings never retune the session (only its items count).
    record_settings: bool,
    acc: &mut Option<Config>,
    // Where each rule and agent folded into `acc` came from.
    origins: &mut Origins,
) -> Result<()> {
    // Entry files are depth 0; their `plugins` are depth 1, and so on. Bound the
    // transitive chain before doing any I/O so a pathological graph fails fast.
    if depth > MAX_PLUGIN_DEPTH {
        return Err(Error::PluginDepthExceeded {
            max: MAX_PLUGIN_DEPTH,
        });
    }

    let key = node.key();
    if !visited.insert(key.clone()) {
        return Ok(()); // already loaded along this chain (diamond/cycle) — skip
    }
    let origin = key.as_str().to_string();
    let first_read = !read.files.contains_key(&key);
    if first_read {
        sources.push(key.clone());
        let (text, base_dir, resolution) = node.read(opts)?;
        if let Some(r) = resolution {
            resolutions.push(r);
        }
        read.files.insert(
            key.clone(),
            ReadFile {
                text,
                read_from: node.read_from(),
                version: None,
                base_dir,
                settings_recorded: false,
            },
        );
    }
    let file = read
        .files
        .get_mut(&key)
        .expect("the file was read above or by an earlier chain");
    refuse_misplaced_discovery(&node, &file.text, &origin)?;
    let cfg = parse(&file.text, &origin)?;
    file.version = cfg.version.clone();
    let base_dir = file.base_dir.clone();
    let child_specs = cfg.plugins.clone();

    // Record provenance in merge order (before folding in), so first-writer-wins
    // entries match the value that survives the merge. A cascaded subtree config
    // records only its items, never its settings. A file reached again by a later
    // chain records nothing more (its rules are one declaration), except settings
    // a subtree chain withheld that a session chain now contributes.
    if first_read {
        prov.record_items(&cfg, &origin);
    }
    if record_settings && !file.settings_recorded {
        prov.record_settings(&cfg, &origin);
        file.settings_recorded = true;
    }

    origins.rules.extend(cfg.rules.iter().map(|_| key.clone()));
    for name in cfg.agents.keys() {
        // First writer wins, as in `merge_plugin`.
        origins
            .agents
            .entry(name.clone())
            .or_insert_with(|| key.clone());
    }
    match acc {
        None => *acc = Some(cfg),
        Some(a) => a.merge_plugin(cfg),
    }

    for spec in child_specs {
        let child = Node::resolve(&spec, base_dir.as_deref())?;
        if let Some(path) = child.local_path() {
            let local = LocalFile::Plugin {
                path,
                referenced_by: origin.clone(),
                reference: spec.clone(),
            };
            // A file several include chains reach names its plugins once.
            if !locals.contains(&local) {
                locals.push(local);
            }
        }
        // A subtree config's plugins are part of that subtree, so they inherit its
        // settings-exclusion too.
        load_node(
            child,
            depth + 1,
            opts,
            visited,
            read,
            sources,
            resolutions,
            prov,
            locals,
            record_settings,
            acc,
            origins,
        )?;
    }
    Ok(())
}

fn absolutize(p: &Path, cwd: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// Lexically normalize a path (collapse `.`/`..`) without touching the
/// filesystem, so the dedup key is stable even for not-yet-read files.
pub(crate) fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn parse_resolves_anchors_and_merge_keys() {
        let yaml = r#"
x-prompts:
  shared: &shared "be terse"
agents:
  a:
    prompt_template: *shared
  b:
    <<: &defaults { harness: claude-code }
    model: opus
rules:
  - name: only_rule
    description: "true when ok; false otherwise."
"#;
        let cfg = parse(yaml, "test").unwrap();
        assert_eq!(cfg.agents["a"].prompt_template.as_deref(), Some("be terse"));
        assert_eq!(cfg.agents["b"].harness.as_deref(), Some("claude-code"));
        assert_eq!(cfg.agents["b"].model.as_deref(), Some("opus"));
    }

    #[test]
    fn parse_rejects_unknown_nested_field() {
        let yaml = "rules:\n  - name: r\n    description: d\n    bogus: 1\n";
        assert!(matches!(parse(yaml, "t"), Err(Error::ConfigParse { .. })));
    }

    #[test]
    fn load_config_lint_yields_the_bundled_rules_rooted_at_cwd() {
        let dir = tempdir().unwrap();
        let loaded = load_config_lint(dir.path()).unwrap();
        // The bundled plugin is the sole source and contributes its config-lint
        // rules, each scoped to `cwd`.
        assert_eq!(
            loaded.sources,
            [SourceKey::remote(assets::CONFIG_LINT_URL, None)]
        );
        assert!(loaded
            .config
            .rules
            .iter()
            .any(|r| r.name == "name_describes_what_the_rule_checks"));
        let scope = &loaded.scopes["name_describes_what_the_rule_checks"][0];
        assert_eq!(scope.dir, dir.path());
        // The config is valid (the same check `lint` runs before planning).
        crate::domain::config::validate(&loaded.config).unwrap();
    }

    #[test]
    fn the_history_dir_read_alone_is_the_one_a_whole_config_holds() {
        let mut config = Config::default();
        config.history.dir = Some("/srv/history".to_string());
        // JSON is YAML too.
        let written = serde_json::to_string(&config).unwrap();
        assert_eq!(history_dir_alone(&written).unwrap(), config.history.dir);
        assert_eq!(
            parse(&written, "written").unwrap().history.dir,
            config.history.dir
        );
        // Whatever else is wrong in it is for what reads it whole.
        let mistaken = "rules: 3\nhistory: { max_runs: few, dir: d }\n";
        assert_eq!(history_dir_alone(mistaken).unwrap().as_deref(), Some("d"));
        assert_eq!(history_dir_alone("# nothing\n").unwrap(), None);
        assert!(history_dir_alone("history: { dir: [a] }\n").is_err());
    }

    #[test]
    fn discover_walks_up() {
        let dir = tempdir().unwrap();
        let nested = dir.path().join("a/b/c");
        fs::create_dir_all(&nested).unwrap();
        fs::write(dir.path().join("llmlint.yml"), "version: 1\n").unwrap();
        let found = discover(&nested).unwrap();
        assert_eq!(found, dir.path().join("llmlint.yml"));
    }

    #[test]
    fn discover_all_collects_every_ancestor_nearest_first() {
        let dir = tempdir().unwrap();
        let mid = dir.path().join("a");
        let leaf = mid.join("b");
        fs::create_dir_all(&leaf).unwrap();
        fs::write(dir.path().join("llmlint.yml"), "version: 1\n").unwrap();
        fs::write(mid.join("llmlint.yml"), "version: 1\n").unwrap();
        fs::write(leaf.join("llmlint.yml"), "version: 1\n").unwrap();
        // Nearest first: leaf, then mid, then the root — one config per directory.
        let found = discover_all(&leaf);
        assert_eq!(
            found,
            vec![
                leaf.join("llmlint.yml"),
                mid.join("llmlint.yml"),
                dir.path().join("llmlint.yml"),
            ]
        );
    }

    #[test]
    fn nested_configs_merge_with_most_local_winning() {
        // A user/project/local layout discovered by walking up: a user-level
        // config at the root, a project config a level down, a local config in the
        // leaf where linting starts. The most-local config wins each scalar; every
        // config contributes its rules; a deeper config fills only the gaps.
        let dir = tempdir().unwrap();
        let proj = dir.path().join("proj");
        let leaf = proj.join("src");
        fs::create_dir_all(&leaf).unwrap();
        // User level (root): sets timeout + a rule; rationales true.
        fs::write(
            dir.path().join("llmlint.yml"),
            "version: 1\nrationales: true\noneharness:\n  model: user-model\n  timeout: 9\n\
             rules:\n  - name: user_rule\n    description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        // Project level: overrides the model, leaves timeout unset, adds a rule.
        fs::write(
            proj.join("llmlint.yml"),
            "oneharness:\n  model: proj-model\nrules:\n  - name: proj_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        // Local level (where linting runs): flips rationales, adds a rule.
        fs::write(
            leaf.join("llmlint.yml"),
            "rationales: false\nrules:\n  - name: local_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();

        let cfg = load(&[], &leaf).unwrap().config;
        // Local set rationales -> local wins over both ancestors.
        assert_eq!(cfg.rationales, Some(false));
        // Local left model unset; project is nearer than user -> project wins.
        assert_eq!(cfg.oneharness.model.as_deref(), Some("proj-model"));
        // Only the user level set timeout -> it fills through.
        assert_eq!(cfg.oneharness.timeout, Some(9));
        // Every config contributes its rule, most-local first.
        let names: Vec<&str> = cfg.rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["local_rule", "proj_rule", "user_rule"]);
    }

    #[test]
    fn discover_subtree_finds_descendant_configs_one_per_dir() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        fs::write(dir.path().join("llmlint.yml"), "rules: []\n").unwrap(); // cwd: excluded
        fs::write(dir.path().join("a/llmlint.yml"), "rules: []\n").unwrap();
        // Two names in one dir -> highest priority (`llmlint.yaml` before dotfiles).
        fs::write(dir.path().join("a/b/llmlint.yaml"), "rules: []\n").unwrap();
        fs::write(dir.path().join("a/b/.llmlint.yml"), "rules: []\n").unwrap();
        let found: BTreeSet<PathBuf> = discover_subtree(dir.path()).into_iter().collect();
        let expected: BTreeSet<PathBuf> = [
            dir.path().join("a/llmlint.yml"),
            dir.path().join("a/b/llmlint.yaml"), // highest priority in a/b
        ]
        .into_iter()
        .collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn cascade_scopes_each_rule_to_its_config_directory() {
        // A cwd config and a subtree config; each rule is rooted at its own
        // config's directory, and both rules are contributed.
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub")).unwrap();
        fs::write(
            dir.path().join("llmlint.yml"),
            "version: 1\nfiles:\n  include: [\"**/*.rs\"]\nrules:\n  - name: root_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("sub/llmlint.yml"),
            "files:\n  include: [\"*.txt\"]\nrules:\n  - name: sub_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();

        let loaded = load(&[], dir.path()).unwrap();
        let names: Vec<&str> = loaded
            .config
            .rules
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["root_rule", "sub_rule"]);
        // root_rule is rooted at cwd; sub_rule at the subtree directory.
        assert_eq!(loaded.scopes["root_rule"][0].dir, dir.path());
        assert_eq!(loaded.scopes["sub_rule"][0].dir, dir.path().join("sub"));
        // The subtree rule's fallback filter is its own config's `files`.
        assert_eq!(loaded.scopes["sub_rule"][0].files.include, vec!["*.txt"]);
    }

    #[test]
    fn descendant_configs_scope_rules_but_do_not_retune_session_settings() {
        // A descendant sets a different model + its own agent; the session model
        // stays the cwd config's, while the descendant's agent and rule are still
        // contributed (and the rule is scoped to the subtree).
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub")).unwrap();
        fs::write(
            dir.path().join("llmlint.yml"),
            "version: 1\ndiff_base: main\noneharness:\n  model: root-model\nrules:\n  \
             - name: root_rule\n    description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("sub/llmlint.yml"),
            "diff_base: develop\noneharness:\n  model: sub-model\nagents:\n  scoped:\n    model: x\n\
             rules:\n  - name: sub_rule\n    agent: scoped\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();

        let loaded = load(&[], dir.path()).unwrap();
        // Session model + diff_base come from cwd-and-up only -> the descendant's
        // values are ignored as session settings.
        assert_eq!(
            loaded.config.oneharness.model.as_deref(),
            Some("root-model")
        );
        assert_eq!(loaded.config.diff_base.as_deref(), Some("main"));
        // The descendant's agent is still available (rules reference it)...
        assert!(loaded.config.agents.contains_key("scoped"));
        // ...and its rule is contributed, scoped to the subtree.
        assert_eq!(loaded.scopes["sub_rule"][0].dir, dir.path().join("sub"));
    }

    #[test]
    fn discovery_succeeds_with_only_a_descendant_config() {
        // No config at cwd or above, but a subtree config exists: the run is still
        // configured (the configured subtree), not a ConfigNotFound.
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub")).unwrap();
        fs::write(
            dir.path().join("sub/llmlint.yml"),
            "rules:\n  - name: only_sub\n    description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        let loaded = load(&[], dir.path()).unwrap();
        let names: Vec<&str> = loaded
            .config
            .rules
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["only_sub"]);
        assert_eq!(loaded.scopes["only_sub"][0].dir, dir.path().join("sub"));
    }

    #[test]
    fn explicit_files_relevance_gate_the_subtree_cascade() {
        // With explicit CLI files, a subtree config joins only when a passed file
        // lives under it; the walk-up (root) config is never gated. No explicit
        // files keeps the whole cascade.
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("frontend")).unwrap();
        fs::create_dir_all(dir.path().join("backend")).unwrap();
        fs::write(
            dir.path().join("llmlint.yml"),
            "version: 1\nrules:\n  - name: root_rule\n    description: \"d\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("frontend/llmlint.yml"),
            "rules:\n  - name: front_rule\n    description: \"d\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("backend/llmlint.yml"),
            "rules:\n  - name: back_rule\n    description: \"d\"\n",
        )
        .unwrap();
        let names = |l: &Loaded| -> BTreeSet<String> {
            l.config.rules.iter().map(|r| r.name.clone()).collect()
        };

        // A relative file under frontend → only frontend's subtree loads.
        let loaded =
            load_with_targets(&[], dir.path(), &[PathBuf::from("frontend/app.js")]).unwrap();
        assert_eq!(
            names(&loaded),
            ["front_rule", "root_rule"].map(String::from).into()
        );

        // An absolute file under backend → only backend's subtree loads (this
        // exercises the absolute-path branch of the gate).
        let loaded =
            load_with_targets(&[], dir.path(), &[dir.path().join("backend/svc.py")]).unwrap();
        assert_eq!(
            names(&loaded),
            ["back_rule", "root_rule"].map(String::from).into()
        );

        // No explicit files → the full cascade (both subtrees).
        let loaded = load(&[], dir.path()).unwrap();
        assert_eq!(
            names(&loaded),
            ["back_rule", "front_rule", "root_rule"]
                .map(String::from)
                .into()
        );
    }

    #[test]
    fn explicit_file_with_only_an_unrelated_subtree_is_a_zero_rule_run() {
        // The only config sits in a subtree that no passed file lives under: the
        // project *is* configured (no ConfigNotFound), but the run contributes no
        // rules rather than wrongly applying the subtree's rules to the file.
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("backend")).unwrap();
        fs::write(
            dir.path().join("backend/llmlint.yml"),
            "rules:\n  - name: back_rule\n    description: \"d\"\n",
        )
        .unwrap();
        let loaded = load_with_targets(&[], dir.path(), &[PathBuf::from("app.rs")]).unwrap();
        assert!(loaded.config.rules.is_empty());
    }

    #[test]
    fn load_missing_config_errors() {
        let dir = tempdir().unwrap();
        let err = load(&[], dir.path()).unwrap_err();
        assert!(matches!(err, Error::ConfigNotFound { .. }));
    }

    #[test]
    fn load_merges_file_and_bundled_plugins() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("team.yml"),
            "rules:\n  - name: team_rule\n    description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        let plugin = format!("{}@1", crate::io::assets::CONFIG_LINT_URL);
        let root = dir.path().join("llmlint.yml");
        fs::write(
            &root,
            format!(
                "version: 1\nplugins:\n  - ./team.yml\n  - {plugin}\nrules:\n  \
                 - name: root_rule\n    description: \"true when ok; false otherwise.\"\n"
            ),
        )
        .unwrap();
        let loaded = load(&[root], dir.path()).unwrap();
        let names: Vec<&str> = loaded
            .config
            .rules
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert!(names.contains(&"root_rule"));
        assert!(names.contains(&"team_rule"));
        assert!(names.contains(&"name_describes_what_the_rule_checks")); // from the bundled plugin
        assert!(loaded.sources.iter().any(|s| s.as_str() == plugin));
    }

    #[test]
    fn removed_llmlint_scheme_errors() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("llmlint.yml");
        fs::write(&root, "plugins:\n  - llmlint:config-lint\n").unwrap();
        assert!(matches!(
            load(&[root], dir.path()),
            Err(Error::PluginSpec(_))
        ));
    }

    #[test]
    fn renamed_include_key_is_a_clear_error() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("llmlint.yml");
        fs::write(&root, "include:\n  - ./team.yml\n").unwrap();
        let err = load(&[root], dir.path()).unwrap_err();
        assert!(err.to_string().contains("renamed to `plugins`"));
    }

    #[test]
    fn plugins_resolve_transitively() {
        // root -> mid -> leaf: each config's own `plugins` are pulled in, so a
        // rule three levels deep lands in the merged config.
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("leaf.yml"),
            "rules:\n  - name: leaf_rule\n    description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("mid.yml"),
            "plugins:\n  - ./leaf.yml\nrules:\n  - name: mid_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();
        let root = dir.path().join("llmlint.yml");
        fs::write(
            &root,
            "version: 1\nplugins:\n  - ./mid.yml\nrules:\n  - name: root_rule\n    \
             description: \"true when ok; false otherwise.\"\n",
        )
        .unwrap();

        let loaded = load(&[root], dir.path()).unwrap();
        let names: Vec<&str> = loaded
            .config
            .rules
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["root_rule", "mid_rule", "leaf_rule"]);
    }

    #[test]
    fn top_level_scalars_resolve_nearest_root_wins() {
        // root -> mid -> leaf. Each sets a different scalar; the nearest config to
        // set one wins, and a deeper plugin only fills what shallower ones left
        // unset.
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("leaf.yml"),
            "rationales: true\noneharness:\n  model: leaf-model\n  timeout: 7\n\
             prompt_template: leaf-tmpl\nrules: []\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("mid.yml"),
            "plugins:\n  - ./leaf.yml\noneharness:\n  model: mid-model\nrules: []\n",
        )
        .unwrap();
        let root = dir.path().join("llmlint.yml");
        fs::write(
            &root,
            "version: 1\nplugins:\n  - ./mid.yml\nrationales: false\nrules: []\n",
        )
        .unwrap();

        let cfg = load(&[root], dir.path()).unwrap().config;
        // root set rationales -> root wins over both plugins.
        assert_eq!(cfg.rationales, Some(false));
        // root left model unset; mid is nearer than leaf -> mid wins.
        assert_eq!(cfg.oneharness.model.as_deref(), Some("mid-model"));
        // only leaf set these -> they fill through.
        assert_eq!(cfg.oneharness.timeout, Some(7));
        assert_eq!(cfg.prompt_template.as_deref(), Some("leaf-tmpl"));
    }

    #[test]
    fn provenance_traces_each_item_to_its_source() {
        // root -> mid -> leaf. Each contributes rules/agents/settings; provenance
        // must name the file each item came from, with first-writer-wins for
        // settings/agents and every source for a rule (base + override).
        let desc = "    description: \"true when ok; false otherwise.\"\n";
        let dir = tempdir().unwrap();
        let leaf = dir.path().join("leaf.yml");
        fs::write(
            &leaf,
            format!(
                "rationales: true\nagents:\n  shared:\n    harness: codex\nrules:\n  \
                 - name: leaf_rule\n{desc}  - name: shared_rule\n{desc}"
            ),
        )
        .unwrap();
        let mid = dir.path().join("mid.yml");
        fs::write(
            &mid,
            format!(
                "plugins:\n  - ./leaf.yml\noneharness:\n  model: mid-model\nagents:\n  \
                 shared:\n    harness: claude-code\nrules:\n  - name: mid_rule\n{desc}"
            ),
        )
        .unwrap();
        let root = dir.path().join("llmlint.yml");
        fs::write(
            &root,
            format!(
                "version: 1\nplugins:\n  - ./mid.yml\nrationales: false\nrules:\n  \
                 - name: root_rule\n{desc}  - name: shared_rule\n    override: true\n    judges: 3\n"
            ),
        )
        .unwrap();

        let prov = load(std::slice::from_ref(&root), dir.path())
            .unwrap()
            .provenance;
        let key = |p: &Path| normalize(p).display().to_string();

        // Settings: root set version + rationales; only mid set the model; only
        // the leaf set rationales originally but root wins (first writer).
        assert_eq!(prov.settings["version"], key(&root));
        assert_eq!(prov.settings["rationales"], key(&root));
        assert_eq!(prov.settings["oneharness.model"], key(&mid));

        // Agent declared by both mid and leaf -> nearest-root (mid) wins.
        assert_eq!(prov.agents["shared"], key(&mid));

        // Each rule names its definition site; a rule with no override has no
        // per-field entries.
        assert_eq!(prov.rules["root_rule"].source, key(&root));
        assert!(prov.rules["root_rule"].fields.is_empty());
        assert_eq!(prov.rules["mid_rule"].source, key(&mid));
        assert_eq!(prov.rules["leaf_rule"].source, key(&leaf));

        // `shared_rule` is defined in the leaf, but the root override changed
        // `judges` -> provenance points `judges` at the root file while the
        // definition (and the inherited description) stays the leaf.
        let shared = &prov.rules["shared_rule"];
        assert_eq!(shared.source, key(&leaf));
        assert_eq!(shared.fields["judges"], key(&root));
        assert!(!shared.fields.contains_key("description"));
    }

    #[test]
    fn plugin_chain_deeper_than_max_depth_errors() {
        // A straight, acyclic chain longer than MAX_PLUGIN_DEPTH can't be
        // dedup'd away (every file is distinct), so it trips the depth bound.
        let dir = tempdir().unwrap();
        let total = MAX_PLUGIN_DEPTH + 2;
        for i in 0..total {
            let path = dir.path().join(format!("c{i}.yml"));
            let body = if i + 1 < total {
                format!("plugins:\n  - ./c{}.yml\nrules: []\n", i + 1)
            } else {
                "rules: []\n".to_string()
            };
            fs::write(&path, body).unwrap();
        }
        let err = load(&[dir.path().join("c0.yml")], dir.path()).unwrap_err();
        assert!(matches!(err, Error::PluginDepthExceeded { .. }));
    }

    #[test]
    fn plugin_cycle_is_safe() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.yml");
        let b = dir.path().join("b.yml");
        fs::write(&a, "plugins:\n  - ./b.yml\nrules: []\n").unwrap();
        fs::write(&b, "plugins:\n  - ./a.yml\nrules: []\n").unwrap();
        // Must terminate rather than recurse forever.
        let loaded = load(&[a], dir.path()).unwrap();
        assert_eq!(loaded.sources.len(), 2);
    }
}

#[cfg(test)]
mod yaml_compat_tests {
    #[test]
    fn committed_yaml_keeps_baseline_meaning() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let paths: Vec<String> =
            serde_json::from_str(include_str!("../../tests/fixtures/yaml_compat/corpus.json"))
                .unwrap();
        let mut expected = serde_json::Map::new();
        for path in paths {
            let text = std::fs::read_to_string(root.join(&path)).unwrap();
            let config = super::parse(&text, &path).unwrap();
            expected.insert(path, serde_json::to_value(config).unwrap());
        }
        let baseline: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            include_str!("../../tests/fixtures/yaml_compat/configs.json"),
        )
        .unwrap();
        assert_eq!(expected.len(), baseline.len());
        for (path, actual) in expected {
            let actual: crate::domain::config::Config = serde_json::from_value(actual).unwrap();
            let original: crate::domain::config::Config =
                serde_json::from_value(baseline[&path].clone()).unwrap();
            assert_eq!(actual, original, "{path}");
        }
    }
}
