//! The settings (`llmlint-test.yaml`) and how they resolve.
//!
//! Every setting resolves with the precedence llmlint uses and skilltest
//! documents: a CLI flag or SDK option (`--set path=value`), then the
//! environment (`LLMLINT_TEST_<PATH>`, the dotted path upper-cased with each
//! `.` written `__`, as skilltest joins nested keys), then the settings file,
//! then the user-level one, then the default. A layer sets any setting by its dotted path, a whole block
//! (`judge`) included; objects merge key by key across layers, and a list or a
//! scalar replaces. A value is JSON, except that a string setting takes its
//! text bare (`LLMLINT_TEST_JUDGE__MODEL=opus`).

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use llmlint::discovery::DiscoveryPlugin;
use schemars::JsonSchema;
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};

use crate::documents::flag;
use crate::error::{Error, Result};
use crate::names::{FileName, Glob, NonBlank, RepoDir, RepoFile, WarningKey};

/// The prefix every setting's environment variable starts with.
pub const ENV_PREFIX: &str = "LLMLINT_TEST_";

/// The settings file found in the working directory when none is named.
pub const DEFAULT_FILE: &str = "llmlint-test.yaml";

/// The user-level settings file, in the home directory.
pub const USER_LEVEL_FILE: &str = ".llmlint-test.yaml";

/// The settings: which cases to run, the llmlint they run, the judge that
/// decides rationale expectations, how instruction files are carried, and what is
/// kept of each suite run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "llmlint-test settings",
    description = "Settings for llmlint-test (llmlint-test.yaml). Every key is also settable \
                   by `--set path=value` (CLI) or the SDK's `set`, and by the environment \
                   (LLMLINT_TEST_<PATH>, `.` written `__`), with the precedence CLI/SDK, \
                   environment, this file, the user-level ~/.llmlint-test.yaml, default."
)]
pub struct Settings {
    /// Globs selecting the case files, relative to this file's directory (or
    /// the working directory when there is no settings file). A file
    /// `.gitignore` excludes is not selected; a symlinked one is read through
    /// its link.
    #[serde(default = "default_cases")]
    pub cases: Vec<Glob>,
    /// The llmlint every case runs.
    #[serde(default)]
    pub llmlint: LlmlintSettings,
    /// The judge that decides `rationale` expectations, through oneharness.
    #[serde(default)]
    pub judge: JudgeSettings,
    /// How many cases run at once (at least 1).
    #[serde(default = "default_max_parallel")]
    pub max_parallel: NonZeroUsize,
    /// How today's instruction files and configs are carried onto each case's
    /// historical tree.
    #[serde(default)]
    pub instructions: InstructionSettings,
    /// Warning keys accepted for every case (such as
    /// `instruction-not-placed:docs/AGENTS.md`): an acknowledged warning is
    /// reported as such and fails nothing, even under `--deny-warnings`.
    #[serde(default)]
    pub acknowledge: Vec<WarningKey>,
    /// What is kept of each suite run, for `llmlint-test history`.
    #[serde(default)]
    pub history: HistorySettings,
}

flag!(
    /// Whether suite runs are kept.
    SuiteRetention,
    true: /// Each is.
    Kept,
    false: /// None is.
    NotKept
);

flag!(
    /// Whether the text of a tested change is kept.
    DiffRetention,
    true: /// It is.
    Kept,
    false: /// It is not.
    NotKept
);

/// What is kept of each suite run. A history question covers every repository, so
/// it reads these from `--set`, the environment and the user-level file, never from
/// a project's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistorySettings {
    /// Whether suite runs are kept.
    #[serde(default = "default_enabled")]
    pub enabled: SuiteRetention,
    /// The directory they are kept in, `~/` standing for the home directory. In a
    /// settings file a relative one is under that file's directory, elsewhere under
    /// the working directory. Unset (`null`), `llmlint-test/history` in the user's
    /// data directory.
    #[serde(default)]
    pub dir: Option<NonBlank>,
    /// How many of its newest suite runs each repository keeps (at least 1); `null`
    /// for no limit.
    #[serde(default)]
    pub max_suites: Option<NonZeroUsize>,
    /// Whether the text of the tested changes is kept.
    #[serde(default = "default_diffs")]
    pub diffs: DiffRetention,
    /// Programs that supply suite runs from somewhere other than this machine. Each
    /// layer's list replaces the one below, and `[]` is this machine alone. A
    /// settings file may hold it only where it is the user-level one,
    /// ~/.llmlint-test.yaml: a repository must not name a program to run.
    #[serde(default, deserialize_with = "plugins")]
    pub discovery: Vec<DiscoveryPlugin>,
}

/// The entries of `history.discovery`. No refusal repeats what an entry holds but a
/// name, since a person may write a credential where a variable's name goes.
fn plugins<'de, D: Deserializer<'de>>(
    given: D,
) -> std::result::Result<Vec<DiscoveryPlugin>, D::Error> {
    let Value::Array(entries) = Value::deserialize(given)? else {
        return Err(de::Error::custom(
            "it is a list of entries, each with a `name` and a `command`; `[]` for this machine \
             alone",
        ));
    };
    let plugins: Vec<DiscoveryPlugin> = entries
        .into_iter()
        .map(|entry| serde_json::from_value(entry).map_err(de::Error::custom))
        .collect::<std::result::Result<_, _>>()?;
    crate::history::check_plugins(&plugins).map_err(de::Error::custom)?;
    Ok(plugins)
}

/// The llmlint each case runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LlmlintSettings {
    /// The llmlint binary: a path, or a name looked up on PATH. Unset (`null`),
    /// `llmlint` is looked for on PATH, then beside llmlint-test's own binary.
    #[serde(default)]
    pub bin: Option<NonBlank>,
    /// Extra `llmlint lint` arguments, such as `--rationales`. One that would
    /// change the judged diff (`--diff`, `--diff-base`, FILES), the config
    /// discovery (`--config`, `--cwd`) or the report (`--format`,
    /// `--unknown-rule-ignores`, `--plan-only`) is refused, and so is one that would
    /// change what is kept (`--history`, `--history-dir`, `--history-max-runs`,
    /// `--history-diffs`, `--no-history-diffs`): `history` holds that.
    /// `--no-history` is accepted and does nothing.
    #[serde(default)]
    pub args: Vec<String>,
    /// Which rules each case's llmlint run judges: `expected`, only the rules
    /// the case's `expect:` entries name, or `all`, every rule llmlint selects
    /// on its own. Either way, an `--rule` in `args` is the selection and
    /// llmlint-test adds none. `run --all-rules` is `all` for that run.
    #[serde(default)]
    pub rules: RuleSelection,
}

/// Which rules a case's llmlint run judges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RuleSelection {
    /// Only the rules the case's expectations name, each passed as `--rule`.
    #[default]
    Expected,
    /// Every rule llmlint selects, as a plain `llmlint lint` would.
    All,
}

/// The judge for `rationale` expectations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JudgeSettings {
    /// The oneharness binary: a path, or a name looked up on PATH. Unset
    /// (`null`), `oneharness` is looked for on PATH, then beside llmlint-test's
    /// own binary.
    #[serde(default)]
    pub oneharness_bin: Option<NonBlank>,
    /// The harness oneharness runs the judge on; `null` lets oneharness choose.
    #[serde(default = "default_harness")]
    pub harness: Option<NonBlank>,
    /// The judge's model; `null` lets the harness choose.
    #[serde(default)]
    pub model: Option<NonBlank>,
    /// Seconds one judge call may take (at least 1).
    #[serde(default = "default_timeout")]
    pub timeout_secs: NonZeroU64,
}

/// How instruction files are found and carried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstructionSettings {
    /// The file names that are instruction files, found in every directory of
    /// the working tree that git does not ignore.
    #[serde(default = "default_names")]
    pub names: Vec<FileName>,
    /// A current file (repository-relative, `/`-separated) mapped to the
    /// historical directory it is placed in (`""` or `.` for the root),
    /// overriding where moves would place it.
    #[serde(default)]
    pub map: BTreeMap<RepoFile, RepoDir>,
    /// Globs of current files (repository-relative) never carried.
    #[serde(default)]
    pub ignore: Vec<Glob>,
}

fn default_cases() -> Vec<Glob> {
    vec![Glob::try_from("llmlint-tests/**/*.yaml").expect("a glob")]
}
fn default_max_parallel() -> NonZeroUsize {
    NonZeroUsize::new(4).expect("4 is not zero")
}
fn default_harness() -> Option<NonBlank> {
    Some(NonBlank::try_from("claude-code").expect("not blank"))
}
fn default_timeout() -> NonZeroU64 {
    NonZeroU64::new(300).expect("300 is not zero")
}
fn default_enabled() -> SuiteRetention {
    SuiteRetention::Kept
}
fn default_diffs() -> DiffRetention {
    DiffRetention::Kept
}
fn default_names() -> Vec<FileName> {
    ["AGENTS.md", "CLAUDE.md"]
        .into_iter()
        .map(|name| FileName::try_from(name).expect("a file name"))
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            cases: default_cases(),
            llmlint: LlmlintSettings::default(),
            judge: JudgeSettings::default(),
            max_parallel: default_max_parallel(),
            instructions: InstructionSettings::default(),
            acknowledge: Vec::new(),
            history: HistorySettings::default(),
        }
    }
}

impl Default for HistorySettings {
    fn default() -> Self {
        HistorySettings {
            enabled: default_enabled(),
            dir: None,
            max_suites: None,
            diffs: default_diffs(),
            discovery: Vec::new(),
        }
    }
}

impl Default for JudgeSettings {
    fn default() -> Self {
        JudgeSettings {
            oneharness_bin: None,
            harness: default_harness(),
            model: None,
            timeout_secs: default_timeout(),
        }
    }
}

impl Default for InstructionSettings {
    fn default() -> Self {
        InstructionSettings {
            names: default_names(),
            map: BTreeMap::new(),
            ignore: Vec::new(),
        }
    }
}

/// The settings file format's version: the one value its optional
/// `schema_version` may hold, read and stated in the schema from here.
pub const SCHEMA_VERSION: u32 = 1;

/// The settings JSON Schema, generated from [`Settings`], with the optional
/// `schema_version: 1` a settings file may carry.
pub fn schema() -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(Settings)).expect("schema is JSON");
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        let mut with_version = Map::new();
        with_version.insert(
            "schema_version".to_string(),
            json!({
                "description": format!(
                    "The settings format's version; only {SCHEMA_VERSION} exists. Optional."
                ),
                "const": SCHEMA_VERSION
            }),
        );
        with_version.extend(std::mem::take(properties));
        *properties = with_version;
    }
    schema
}

fn dereference<'a>(node: &'a Value, root: &'a Value) -> &'a Value {
    node.get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.strip_prefix('#'))
        .and_then(|pointer| root.pointer(pointer))
        .unwrap_or(node)
}

fn collect(node: &Value, root: &Value, prefix: &str, out: &mut BTreeMap<String, Value>) {
    let node = dereference(node, root);
    if !prefix.is_empty() {
        out.insert(prefix.to_string(), node.clone());
    }
    if let Some(properties) = node.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            collect(property, root, &path, out);
        }
    }
}

/// Every settable path (`judge`, `judge.model`, ...), with its schema node.
pub fn paths() -> BTreeMap<String, Value> {
    let root = serde_json::to_value(schemars::schema_for!(Settings)).expect("schema is JSON");
    let mut out = BTreeMap::new();
    collect(&root, &root, "", &mut out);
    out
}

/// Every leaf setting: a path no other path extends.
pub fn leaves() -> Vec<String> {
    let all = paths();
    all.keys()
        .filter(|path| {
            !all.keys()
                .any(|other| other.starts_with(&format!("{path}.")))
        })
        .cloned()
        .collect()
}

/// The environment variable a setting path is read from.
pub fn env_name(path: &str) -> String {
    format!("{ENV_PREFIX}{}", path.replace('.', "__").to_uppercase())
}

fn takes_string(node: &Value) -> bool {
    match node.get("type") {
        Some(Value::String(kind)) => kind == "string",
        Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "string"),
        // An enum whose variants carry docs (`llmlint.rules`) is one string
        // `const` per variant.
        _ => node
            .get("oneOf")
            .and_then(Value::as_array)
            .is_some_and(|variants| variants.iter().any(takes_string)),
    }
}

/// Parse a layer's text for `path`: JSON, or bare text for a string setting.
fn parse_value(path: &str, raw: &str, node: &Value) -> std::result::Result<Value, String> {
    let bare = takes_string(node) && raw != "null" && !raw.starts_with('"');
    if bare {
        return Ok(Value::String(raw.to_string()));
    }
    serde_json::from_str(raw).map_err(|e| match path {
        // It may hold what no message may repeat.
        "history" | "history.discovery" => format!(
            "needs a JSON value; this is none from line {}, column {}",
            e.line(),
            e.column()
        ),
        _ => format!("needs a JSON value; got `{raw}`"),
    })
}

fn merge(target: &mut Value, patch: Value) {
    match (target.as_object_mut(), patch) {
        (Some(target), Value::Object(patch)) => {
            for (key, value) in patch {
                match target.get_mut(&key) {
                    Some(existing) if existing.is_object() && value.is_object() => {
                        merge(existing, value)
                    }
                    _ => {
                        target.insert(key, value);
                    }
                }
            }
        }
        (_, patch) => *target = patch,
    }
}

fn nested(path: &str, value: Value) -> Value {
    path.split('.')
        .rev()
        .fold(value, |value, key| json!({ key: value }))
}

/// The settings `value` holds, or why not, naming the setting at fault
/// (`instructions.names[0]: ...`) unless it is `assigned`, the setting the
/// layer just set, which the error already names.
fn typed(value: &Value, assigned: Option<&str>) -> std::result::Result<Settings, String> {
    serde_path_to_error::deserialize(value.clone()).map_err(|e| {
        let path = e.path().to_string();
        if path == "." || Some(path.as_str()) == assigned {
            e.inner().to_string()
        } else {
            format!("{path}: {}", e.inner())
        }
    })
}

/// The user-level settings file, when there is one.
pub fn user_level_file() -> Option<PathBuf> {
    let path = std::env::home_dir()?.join(USER_LEVEL_FILE);
    path.is_file().then_some(path)
}

/// `history.dir` as `written`, where a relative one is under `base`.
pub(crate) fn placed(written: &str, base: &Path) -> PathBuf {
    let home = written
        .strip_prefix("~/")
        .and_then(|rest| Some(std::env::home_dir()?.join(rest)));
    home.unwrap_or_else(|| base.join(written))
}

/// Where a layer holds `history.discovery`.
const DISCOVERY: &str = "/history/discovery";

/// Whether the settings file at `path` is the user-level one, as the disk has them:
/// a home can be reached through a link.
fn is_user_level(path: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let own = user_level_file().and_then(|own| real(&own));
    own.is_some() && own == real(path)
}

/// The discovery plugins the user-level file registers.
pub(crate) fn user_level_discovery() -> Result<Vec<DiscoveryPlugin>> {
    let Some(path) = user_level_file() else {
        return Ok(Vec::new());
    };
    match file_layer(&path)?.pointer(DISCOVERY) {
        Some(entries) => plugins(entries).map_err(|e| Error::File {
            path,
            reason: format!("history.discovery: {e}"),
        }),
        None => Ok(Vec::new()),
    }
}

/// What the settings file at `path` sets.
fn file_layer(path: &Path) -> Result<Value> {
    let failed = |reason: String| Error::File {
        path: path.to_path_buf(),
        reason,
    };
    let text = std::fs::read_to_string(path).map_err(|e| failed(e.to_string()))?;
    let mut layer: Value = if text.trim().is_empty() {
        json!({})
    } else {
        serde_saphyr::from_str(&text).map_err(|e| {
            // The text at fault may be an entry of `history.discovery`, however its key
            // is spelled.
            failed(match text.contains("discovery") || text.contains('\\') {
                true => e.without_snippet().to_string(),
                false => e.to_string(),
            })
        })?
    };
    if layer.is_null() {
        layer = json!({});
    }
    let Some(fields) = layer.as_object_mut() else {
        return Err(failed(
            "a settings file is a mapping of settings".to_string(),
        ));
    };
    if let Some(version) = fields.remove("schema_version") {
        if version != json!(SCHEMA_VERSION) {
            return Err(failed(format!(
                "schema_version is {version}; only {SCHEMA_VERSION} exists"
            )));
        }
    }
    if layer.pointer(DISCOVERY).is_some() && !is_user_level(path) {
        return Err(failed(format!(
            "`history.discovery` belongs in the user-level file alone (`{USER_LEVEL_FILE}` in your \
             home directory): a repository must not name a program to run. Move it there"
        )));
    }
    // Once the layers are merged, nothing says which file a directory came from.
    if let Some(Value::String(dir)) = layer.pointer_mut("/history/dir") {
        if let Some(base) = path.parent().filter(|_| !dir.trim().is_empty()) {
            if let Some(placed) = placed(dir, base).to_str() {
                *dir = placed.to_string();
            }
        }
    }
    Ok(layer)
}

/// Resolve the settings from their layers: the default, `files` from the weakest
/// to the strongest, the environment `env` reads, then the `set` assignments in
/// order.
pub fn resolve(
    files: &[&Path],
    env: &dyn Fn(&str) -> Option<String>,
    set: &[String],
) -> Result<Settings> {
    let known = paths();
    let mut value = serde_json::to_value(Settings::default()).expect("settings serialize");

    for path in files {
        merge(&mut value, file_layer(path)?);
        typed(&value, None).map_err(|reason| Error::File {
            path: path.to_path_buf(),
            reason,
        })?;
    }

    // The environment, parents before children, so a block and one of its
    // keys set together resolve the same whatever the variables' order.
    for (path, node) in &known {
        let name = env_name(path);
        let Some(raw) = env(&name) else { continue };
        let parsed = parse_value(path, &raw, node).map_err(|reason| Error::Setting {
            setting: format!("{name} ({path})"),
            reason,
        })?;
        merge(&mut value, nested(path, parsed));
        typed(&value, Some(path)).map_err(|reason| Error::Setting {
            setting: format!("{name} ({path})"),
            reason,
        })?;
    }

    for assignment in set {
        let (path, raw) = assignment.split_once('=').ok_or_else(|| Error::Setting {
            // Its path alone: what follows may be an entry of `history.discovery`.
            setting: assignment
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
                .collect(),
            reason: "a --set assignment is `path=value`".to_string(),
        })?;
        let node = known.get(path).ok_or_else(|| Error::Setting {
            setting: path.to_string(),
            reason: format!(
                "no such setting; settings are {}",
                known.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
        })?;
        let parsed = parse_value(path, raw, node).map_err(|reason| Error::Setting {
            setting: path.to_string(),
            reason,
        })?;
        merge(&mut value, nested(path, parsed));
        typed(&value, Some(path)).map_err(|reason| Error::Setting {
            setting: path.to_string(),
            reason,
        })?;
    }

    let settings = typed(&value, None).map_err(|reason| Error::Setting {
        setting: "settings".to_string(),
        reason,
    })?;
    settings.validate()?;
    Ok(settings)
}

/// `llmlint lint` options that take a value, so the token after one is its
/// value, not a FILES argument. The e2e suite holds this, [`FLAG_OPTIONS`],
/// [`REFUSED_FLAGS`] and [`HISTORY_FLAGS`] to the built llmlint's `lint --help`: together they are
/// exactly its options, and each entry here takes a value there.
pub const VALUE_FLAGS: &[&str] = &[
    "--exclude",
    "--oneharness-config",
    "--oneharness-bin",
    "--prompt-template",
    "--model",
    "--schema-max-retries",
    "--max-prompt-chars",
    "--agent",
    "--rule",
    "--color",
    "--progress",
    "--max-parallel",
    "--timeout",
    "--label",
];

/// `llmlint lint` options that take no value and that `llmlint.args` may pass.
pub const FLAG_OPTIONS: &[&str] = &[
    "--rationales",
    "--no-rationales",
    "--verbose",
    "-v",
    NO_HISTORY,
    "--no-ignore-check",
];

/// Accepted since before llmlint-test kept a history, when every case ran with it;
/// it is never passed on.
pub const NO_HISTORY: &str = "--no-history";

/// `llmlint lint` options about what is kept, and the setting each belongs in.
pub const HISTORY_FLAGS: &[(&str, &str)] = &[
    ("--history", "history.enabled"),
    ("--history-dir", "history.dir"),
    ("--history-max-runs", "history.max_suites"),
    ("--history-diffs", "history.diffs"),
    ("--no-history-diffs", "history.diffs"),
];

/// `llmlint lint` options llmlint-test sets itself, and what each would change.
pub const REFUSED_FLAGS: &[(&str, &str)] = &[
    ("--diff", "the judged diff"),
    ("--diff-base", "the judged diff's base"),
    ("--config", "the config discovery"),
    ("-c", "the config discovery"),
    ("--cwd", "the config discovery"),
    ("--format", "the report format"),
    ("--unknown-rule-ignores", "the report's warnings"),
    ("--plan-only", "the report"),
    ("--help", "the report"),
    ("-h", "the report"),
];

impl Settings {
    /// Hold the resolved settings to what no layer may set.
    pub fn validate(&self) -> Result<()> {
        refuse_args(&self.llmlint.args)
    }

    /// The `llmlint.args` each case's `llmlint lint` gets.
    pub fn lint_args(&self) -> Vec<String> {
        let mut passed = Vec::new();
        let mut tokens = self.llmlint.args.iter();
        while let Some(token) = tokens.next() {
            if token == NO_HISTORY {
                continue;
            }
            passed.push(token.clone());
            if VALUE_FLAGS.contains(&token.as_str()) {
                passed.extend(tokens.next().cloned());
            }
        }
        passed
    }

    /// Whether `llmlint.args` turn rationales on (`Some(true)`) or off
    /// (`Some(false)`) for the run; the last of `--rationales` and
    /// `--no-rationales` wins, as in llmlint.
    /// An option's value (`--model --rationales`) is never read as one.
    pub fn args_rationales(&self) -> Option<bool> {
        let mut found = None;
        let mut tokens = self.llmlint.args.iter();
        while let Some(token) = tokens.next() {
            match token.as_str() {
                "--rationales" => found = Some(true),
                "--no-rationales" => found = Some(false),
                valued if VALUE_FLAGS.contains(&valued) => {
                    tokens.next();
                }
                _ => {}
            }
        }
        found
    }

    /// Whether `llmlint.args` select rules themselves (`--rule NAME` or
    /// `--rule=NAME`). No option's value can look like one: llmlint refuses
    /// `--model --rule` as a missing value.
    pub fn args_select_rules(&self) -> bool {
        self.llmlint
            .args
            .iter()
            .any(|arg| arg == "--rule" || arg.starts_with("--rule="))
    }

    /// The `--rule` arguments llmlint-test adds for a case whose expectations
    /// name `expected`: one per rule, under `expected` selection, unless
    /// `llmlint.args` select rules themselves or the case names none.
    pub fn rule_args<'a>(&self, expected: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        if self.llmlint.rules == RuleSelection::All || self.args_select_rules() {
            return Vec::new();
        }
        let expected: BTreeSet<&str> = expected.into_iter().collect();
        expected
            .into_iter()
            .flat_map(|rule| ["--rule".to_string(), rule.to_string()])
            .collect()
    }
}

/// Refuse an `llmlint.args` entry that would change the judged diff, its base,
/// the config discovery or the report, naming it, and any entry that is not a
/// `lint` option llmlint-test knows. Each argument is read as clap reads it:
/// `--name value` or `--name=value` for a long option, and a cluster of short
/// options (`-vv`, `-vcx.yml`, `-c=x.yml`) one letter at a time, so no
/// spelling of a refused option gets through.
pub fn refuse_args(args: &[String]) -> Result<()> {
    let refuse = |reason: String| Error::Setting {
        setting: "llmlint.args".to_string(),
        reason,
    };
    let refused = |token: &str, name: &str| {
        REFUSED_FLAGS
            .iter()
            .find(|(flag, _)| *flag == name)
            .map(|(_, changes)| {
                refuse(format!(
                    "`{token}` would change {changes}, which llmlint-test sets itself; remove it"
                ))
            })
            .or_else(|| {
                let (_, setting) = HISTORY_FLAGS.iter().find(|(flag, _)| *flag == name)?;
                Some(refuse(format!(
                    "`{token}` would change what is kept of the run, which the setting \
                     `{setting}` holds; remove it and set that"
                )))
            })
    };
    let mut tokens = args.iter();
    while let Some(token) = tokens.next() {
        if token == "--" || !token.starts_with('-') || token == "-" {
            return Err(refuse(format!(
                "`{token}` names FILES, which would change the judged diff; llmlint-test \
                 judges exactly the commit's change, so remove it"
            )));
        }
        if let Some(long) = token.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((name, _)) => (format!("--{name}"), true),
                None => (token.clone(), false),
            };
            if let Some(err) = refused(token, &name) {
                return Err(err);
            }
            if VALUE_FLAGS.contains(&name.as_str()) {
                if !attached && tokens.next().is_none() {
                    return Err(refuse(format!("`{token}` needs a value")));
                }
            } else if FLAG_OPTIONS.contains(&name.as_str()) {
                if attached {
                    return Err(refuse(format!("`{token}`: `{name}` takes no value")));
                }
            } else {
                return Err(refuse(format!(
                    "`{token}` is not an `llmlint lint` option llmlint-test passes on"
                )));
            }
            continue;
        }
        // A cluster of short options, read a letter at a time as clap reads it.
        // The only short option taking a value, `-c`, is refused, so every
        // letter before it is a flag and the cluster stops there.
        for letter in token[1..].chars() {
            let name = format!("-{letter}");
            if let Some(err) = refused(token, &name) {
                return Err(err);
            }
            if !FLAG_OPTIONS.contains(&name.as_str()) {
                return Err(refuse(format!(
                    "`{token}`: `{name}` is not an `llmlint lint` option llmlint-test passes on"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    /// Three distinct values for a leaf setting, one per layer above the
    /// default (file, environment, CLI/SDK), each valid and unlike the default,
    /// written as each layer writes it.
    fn values_for(path: &str) -> [Value; 3] {
        match path {
            "cases" => [
                json!(["a/*.yaml"]),
                json!(["b/*.yaml"]),
                json!(["c/*.yaml"]),
            ],
            "llmlint.bin" => [
                json!("file-llmlint"),
                json!("env-llmlint"),
                json!("cli-llmlint"),
            ],
            // Two values: each layer sets the one unlike the default.
            "llmlint.rules" => [json!("all"), json!("all"), json!("all")],
            "llmlint.args" => [
                json!(["-v"]),
                json!(["--rationales"]),
                json!(["--no-rationales"]),
            ],
            "judge.oneharness_bin" => [json!("file-oh"), json!("env-oh"), json!("cli-oh")],
            "judge.harness" => [json!("codex"), json!("gemini"), json!(null)],
            "judge.model" => [json!("file-model"), json!("env-model"), json!("cli-model")],
            "judge.timeout_secs" => [json!(10), json!(20), json!(30)],
            "max_parallel" => [json!(2), json!(3), json!(5)],
            "instructions.names" => [json!(["A.md"]), json!(["B.md"]), json!(["C.md"])],
            "instructions.map" => [
                json!({"x/AGENTS.md": "a"}),
                json!({"x/AGENTS.md": "b"}),
                json!({"x/AGENTS.md": "c"}),
            ],
            "instructions.ignore" => [json!(["a/**"]), json!(["b/**"]), json!(["c/**"])],
            "acknowledge" => [
                json!(["config-changed:a"]),
                json!(["config-changed:b"]),
                json!(["config-changed:c"]),
            ],
            "history.enabled" => [json!(false), json!(false), json!(false)],
            "history.dir" => ["file", "environment", "cli"].map(|name| {
                let root = if cfg!(windows) { "C:\\srv" } else { "/srv" };
                json!(Path::new(root).join(name))
            }),
            "history.max_suites" => [json!(7), json!(8), json!(9)],
            "history.diffs" => [json!(false), json!(false), json!(false)],
            "history.discovery" => ["file", "environment", "cli"]
                .map(|name| json!([{"name": name.replace("file", "in-file"), "command": ["x"], "env": []}])),
            other => panic!("no test values for the setting `{other}`: add them here"),
        }
    }

    fn raw(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }

    fn read(settings: &Settings, path: &str) -> Value {
        let mut value = serde_json::to_value(settings).unwrap();
        for key in path.split('.') {
            value = value[key].clone();
        }
        value
    }

    fn write_file(dir: &Path, path: &str, value: &Value) -> std::path::PathBuf {
        let file = dir.join("llmlint-test.yaml");
        let mut document = nested(path, value.clone());
        document["schema_version"] = json!(1);
        // JSON is YAML.
        std::fs::write(&file, document.to_string()).unwrap();
        file
    }

    #[test]
    fn every_setting_resolves_cli_over_environment_over_file_over_default() {
        let dir = tempfile::tempdir().unwrap();
        let leaves = leaves();
        assert!(leaves.len() >= 12, "{leaves:?}");
        for path in &leaves {
            let [file_value, env_value, cli_value] = values_for(path);
            let default = read(&Settings::default(), path);
            for value in [&file_value, &env_value, &cli_value] {
                assert_ne!(*value, default, "{path}: a test value equals the default");
            }
            let file = write_file(dir.path(), path, &file_value);
            if path == "history.discovery" {
                // No file but the user-level one may hold it, whose place among the
                // layers a journey shows.
                let refused = resolve(&[&file], &no_env, &[]).unwrap_err().to_string();
                assert!(refused.contains("user-level file alone"), "{refused}");
                std::fs::write(&file, "").unwrap();
            }
            let name = env_name(path);
            let env_text = raw(&env_value);
            let env = |key: &str| (key == name).then(|| env_text.clone());
            let set = vec![format!("{path}={}", raw(&cli_value))];

            let only_default = resolve(&[], &no_env, &[]).unwrap();
            assert_eq!(read(&only_default, path), default, "{path}: default");
            let with_file = resolve(&[&file], &no_env, &[]).unwrap();
            if path != "history.discovery" {
                assert_eq!(
                    read(&with_file, path),
                    file_value,
                    "{path}: file over default"
                );
            }
            let with_env = resolve(&[&file], &env, &[]).unwrap();
            assert_eq!(
                read(&with_env, path),
                env_value,
                "{path}: environment over file"
            );
            let with_cli = resolve(&[&file], &env, &set).unwrap();
            assert_eq!(
                read(&with_cli, path),
                cli_value,
                "{path}: CLI/SDK over environment"
            );
            let env_only = resolve(&[], &env, &[]).unwrap();
            assert_eq!(
                read(&env_only, path),
                env_value,
                "{path}: environment over default"
            );
            let cli_only = resolve(&[], &no_env, &set).unwrap();
            assert_eq!(
                read(&cli_only, path),
                cli_value,
                "{path}: CLI/SDK over default"
            );
        }
    }

    #[test]
    fn a_whole_block_is_settable_and_its_keys_merge_with_the_lower_layers() {
        let env = |key: &str| (key == "LLMLINT_TEST_JUDGE").then(|| r#"{"model":"m"}"#.into());
        let settings = resolve(&[], &env, &["judge.timeout_secs=9".to_string()]).unwrap();
        assert_eq!(settings.judge.model.as_deref(), Some("m"));
        assert_eq!(settings.judge.timeout_secs.get(), 9);
        assert_eq!(settings.judge.oneharness_bin, None);
    }

    #[test]
    fn a_bad_value_is_refused_naming_its_setting_and_layer() {
        let env = |key: &str| (key == "LLMLINT_TEST_MAX_PARALLEL").then(|| "many".into());
        let err = resolve(&[], &env, &[]).unwrap_err().to_string();
        assert!(
            err.contains("LLMLINT_TEST_MAX_PARALLEL (max_parallel)"),
            "{err}"
        );
        let err = resolve(&[], &no_env, &["max_parallel=0".into()])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("max_parallel") && err.contains("nonzero"),
            "{err}"
        );
        for map in [r#"{"a/AGENTS.md": "../out"}"#, r#"{"/etc/AGENTS.md": "a"}"#] {
            let err = resolve(&[], &no_env, &[format!("instructions.map={map}")])
                .unwrap_err()
                .to_string();
            assert!(err.contains("relative to the repository"), "{map}: {err}");
        }
        for names in [r#"[""]"#, r#"["docs/AGENTS.md"]"#, r#"[".."]"#] {
            let err = resolve(&[], &no_env, &[format!("instructions.names={names}")])
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("instructions.names") && err.contains("not a file name"),
                "{names}: {err}"
            );
        }
        let err = resolve(&[], &no_env, &["nope=1".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("setting nope: no such setting"), "{err}");
        let err = resolve(&[], &no_env, &["judge".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("path=value"), "{err}");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("llmlint-test.yaml");
        std::fs::write(&file, "judge: {modle: x}\n").unwrap();
        let err = resolve(&[&file], &no_env, &[]).unwrap_err().to_string();
        assert!(err.contains("modle"), "{err}");
        std::fs::write(&file, "schema_version: 2\n").unwrap();
        let err = resolve(&[&file], &no_env, &[]).unwrap_err().to_string();
        assert!(err.contains("only 1 exists"), "{err}");
    }

    #[test]
    fn rule_args_name_each_expected_rule_once_unless_args_or_the_setting_select() {
        let with = |args: &[&str], rules: RuleSelection| Settings {
            llmlint: LlmlintSettings {
                args: args.iter().map(|a| a.to_string()).collect(),
                rules,
                ..LlmlintSettings::default()
            },
            ..Settings::default()
        };
        let expected = ["b", "a", "b"];
        let selected = with(&["--rationales"], RuleSelection::Expected).rule_args(expected);
        assert_eq!(selected, ["--rule", "a", "--rule", "b"]);
        for args in [&["--rule", "c"][..], &["-v", "--rule=c"]] {
            let settings = with(args, RuleSelection::Expected);
            assert!(settings.args_select_rules(), "{args:?}");
            assert!(settings.rule_args(expected).is_empty(), "{args:?}");
        }
        assert!(with(&[], RuleSelection::All).rule_args(expected).is_empty());
        assert!(with(&[], RuleSelection::Expected).rule_args([]).is_empty());
    }

    #[test]
    fn llmlint_args_that_change_the_diff_discovery_or_report_are_refused_by_name() {
        let refused: BTreeMap<&str, Vec<&str>> = BTreeMap::from([
            ("`--diff-base`", vec!["--diff-base", "main"]),
            ("`--diff-base=main`", vec!["--diff-base=main"]),
            ("`--diff`", vec!["--diff"]),
            ("`--config`", vec!["--config", "x.yml"]),
            ("`-c`", vec!["-c", "x.yml"]),
            ("`--cwd`", vec!["--cwd", "x"]),
            ("`--format`", vec!["--format", "human"]),
            ("`src/a.rs`", vec!["--rationales", "src/a.rs"]),
            ("`-cother.yml`", vec!["-cother.yml"]),
            ("`-c=other.yml`", vec!["-c=other.yml"]),
            ("`-vc`", vec!["-vc", "other.yml"]),
            ("`-vvcother.yml`", vec!["-vvcother.yml"]),
            ("`-h`", vec!["-h"]),
            ("`--config=x.yml`", vec!["--config=x.yml"]),
            ("`--diff=git`", vec!["--diff=git"]),
            ("`--confi`", vec!["--confi", "x.yml"]),
            ("`-x`", vec!["-x"]),
            ("`--rationales=yes`", vec!["--rationales=yes"]),
            ("`history.enabled`", vec!["--history"]),
            ("`history.dir`", vec!["--history-dir=x"]),
            ("`history.max_suites`", vec!["--history-max-runs", "3"]),
            ("`history.diffs`", vec!["--no-history-diffs"]),
            ("`--model`", vec!["--model"]),
            ("`-`", vec!["-"]),
        ]);
        for (named, args) in refused {
            let args: Vec<String> = args.into_iter().map(String::from).collect();
            let err = refuse_args(&args).unwrap_err().to_string();
            assert!(err.contains(named), "{named}: {err}");
            assert!(err.contains("llmlint.args"), "{err}");
        }
        let ok: Vec<String> = [
            "--rationales",
            "--model",
            "opus",
            "--rule=r",
            "-v",
            "-vv",
            "--exclude",
            "x/**",
            "--no-ignore-check",
            "--no-history",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        refuse_args(&ok).unwrap();
        let settings = Settings {
            llmlint: LlmlintSettings {
                args: ok,
                ..LlmlintSettings::default()
            },
            ..Settings::default()
        };
        assert_eq!(settings.args_rationales(), Some(true));
        let valued = Settings {
            llmlint: LlmlintSettings {
                args: vec![
                    "--no-rationales".into(),
                    "--model".into(),
                    "--rationales".into(),
                ],
                ..LlmlintSettings::default()
            },
            ..Settings::default()
        };
        assert_eq!(valued.args_rationales(), Some(false));
    }

    /// The README's settings block states every default, and states the ones
    /// `Settings::default()` holds.
    #[test]
    fn the_readme_states_the_default_settings() {
        let readme = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"),
        )
        .expect("read the README");
        let block = readme
            .split_once("## Settings (`llmlint-test.yaml`)")
            .and_then(|(_, rest)| rest.split_once("```yaml\n"))
            .and_then(|(_, rest)| rest.split_once("```"))
            .map(|(block, _)| block)
            .expect("the README has a settings block");
        let stated: Value = serde_saphyr::from_str(block).expect("the settings block is YAML");
        let defaults = serde_json::to_value(Settings::default()).expect("settings serialize");
        assert_eq!(stated, defaults, "the README's settings block drifted");
    }

    /// The scripts and the live tier set llmlint-test's settings by their
    /// variables' names; each name they write is one a setting reads.
    #[test]
    fn every_setting_variable_written_elsewhere_names_a_setting() {
        let known: Vec<String> = paths().keys().map(|path| env_name(path)).collect();
        let pattern = regex::Regex::new(r"LLMLINT_TEST_[A-Z_]+__[A-Z_]+").unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in ["budgets/measure-check.sh", "tests/live/live.rs"] {
            let text = std::fs::read_to_string(root.join(file)).expect("read");
            let written: Vec<&str> = pattern.find_iter(&text).map(|m| m.as_str()).collect();
            assert!(!written.is_empty(), "{file} sets no setting variable");
            for name in written {
                assert!(
                    known.iter().any(|k| k == name),
                    "{file}: {name} names no setting"
                );
            }
        }
    }
}
