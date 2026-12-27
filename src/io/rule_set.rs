//! The rules a loaded config declares, each with the file and line that says so,
//! as the `rule-set` document. The one builder behind `llmlint rules --all` and
//! what every run records.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_saphyr::Spanned;

use crate::commands::ignores::{file_globs, scopes_of};
use crate::domain::config::{validate, Config, Provenance, Relevance, Rule};
use crate::domain::rule_listing::{AgentName, RuleName};
use crate::errors::{Error, Result};
use crate::history::documents::{
    Agent, DeclaredVersion, FieldName, FilePath, Glob, RuleDefinition, RuleFiles, RuleMetadata,
    RuleOverride, RuleSet, SchemaVersion, Source, SourceId, SourceKind, VersionPin,
};
use crate::history::identity::{
    address_source, hosted_file, hosted_source, rule_id, wording_digest,
};
use crate::io::configfs::{self, Document, LocalFile, RuleScope, SourceKey};
use crate::io::env;
use crate::io::plugins::PluginRef;
use crate::io::repository::Checkouts;

/// Every rule the configs a run from `cwd` would load declare. `configs` replaces
/// discovering them.
pub fn declared(cwd: &Path, configs: &[PathBuf]) -> Result<RuleSet> {
    let loaded = configfs::load(configs, cwd)?;
    validate(&loaded.config)?;
    let mut config = loaded.config;
    env::apply_overrides(&mut config)?;
    let declarations = Declarations {
        provenance: loaded.provenance,
        documents: loaded.documents,
        local_files: loaded.local_files,
    };
    declarations.rule_set(cwd, &config, &loaded.scopes, &mut Checkouts::default())
}

/// Where a load found each rule.
#[derive(Debug, Clone)]
pub struct Declarations {
    pub provenance: Provenance,
    pub documents: BTreeMap<SourceKey, Document>,
    pub local_files: Vec<LocalFile>,
}

impl Declarations {
    /// The rules of `config`, which this load gave, as they judge in `cwd`.
    pub fn rule_set(
        &self,
        cwd: &Path,
        config: &Config,
        scopes: &BTreeMap<String, Vec<RuleScope>>,
        checkouts: &mut Checkouts,
    ) -> Result<RuleSet> {
        let mut files = Files {
            declarations: self,
            checkouts,
            read: BTreeMap::new(),
        };
        let mut sources: Vec<Source> = Vec::new();
        let mut agents: Vec<Agent> = Vec::new();
        let mut rules = Vec::with_capacity(config.rules.len());
        for rule in &config.rules {
            let (definition, changed_by) =
                self.definition(cwd, config, scopes, rule, &mut files)?;
            for source in std::iter::once(&definition.source).chain(&changed_by) {
                if !sources.iter().any(|s| s.id == source.id) {
                    sources.push(source.clone());
                }
            }
            if !agents.iter().any(|a| a.name == definition.agent) {
                let agent = config.agent_or_default(&definition.agent.0);
                agents.push(Agent {
                    name: definition.agent.clone(),
                    framing: agent.prompt_template.unwrap_or_default(),
                });
            }
            rules.push(definition);
        }
        Ok(RuleSet {
            schema_version: SchemaVersion,
            repository: files
                .checkouts
                .of(cwd)
                .and_then(|(checkout, _)| checkout.repository),
            sources,
            agents,
            rules,
        })
    }

    /// One rule, and every file whose override changed it.
    fn definition(
        &self,
        cwd: &Path,
        config: &Config,
        scopes: &BTreeMap<String, Vec<RuleScope>>,
        rule: &Rule,
        files: &mut Files,
    ) -> Result<(RuleDefinition, Vec<Source>)> {
        let found = self.provenance.rules.get(&rule.name).ok_or_else(|| {
            Error::Io(format!(
                "rule {:?} was loaded from no known file",
                rule.name
            ))
        })?;
        let (source, line) = {
            let file = files.file(&found.source)?;
            (file.source.clone(), file.lines.base(&rule.name))
        };
        let mut overrides = Vec::with_capacity(found.fields.len());
        for (field, key) in &found.fields {
            let file = files.file(key)?;
            overrides.push(RuleOverride {
                field: held::<FieldName>(field)?,
                source: file.source.clone(),
                line: file.lines.field(&rule.name, field),
                url: None,
            });
        }
        let changed_by = overrides.iter().map(|o| o.source.clone()).collect();
        let relevance = rule.relevance.clone().unwrap_or(Relevance::Always(true));
        let (include, exclude) =
            file_globs(cwd, rule, &scopes_of(scopes, rule, cwd, config), config);
        let globs = |globs: Vec<String>| -> Result<Vec<Glob>> {
            globs.iter().map(|glob| held(glob)).collect()
        };
        let definition = RuleDefinition {
            id: rule_id(&source.id, &rule.name)
                .ok_or_else(|| Error::Io(format!("rule {:?} has no usable id", rule.name)))?,
            name: RuleName(rule.name.clone()),
            description: rule.description.clone(),
            agent: AgentName(rule.agent.clone().unwrap_or_else(|| "default".to_string())),
            judges: rule.judges(),
            files: RuleFiles {
                include: globs(include)?,
                exclude: globs(exclude)?,
            },
            digest: wording_digest(&rule.description, &relevance),
            relevance,
            rationale: rule.wants_rationale(config.rationales_default()).into(),
            require_line_attribution: rule.requires_line_attribution().into(),
            source,
            line,
            url: None,
            overrides,
            metadata: rule.docs().map(|docs| RuleMetadata {
                docs: Some(docs.clone()),
            }),
        };
        Ok((definition, changed_by))
    }
}

/// Hold text from a config to the form a document gives it.
fn held<T: TryFrom<String, Error = String>>(text: &str) -> Result<T> {
    T::try_from(text.to_string()).map_err(Error::InvalidConfig)
}

/// The files of a load, each looked into once.
struct Files<'a> {
    declarations: &'a Declarations,
    checkouts: &'a mut Checkouts,
    read: BTreeMap<SourceKey, DeclaringFile>,
}

struct DeclaringFile {
    source: Source,
    lines: Lines,
}

impl Files<'_> {
    fn file(&mut self, key: &str) -> Result<&DeclaringFile> {
        if !self.read.contains_key(key) {
            let (source, document) = self
                .declarations
                .documents
                .get_key_value(key)
                .ok_or_else(|| Error::Io(format!("{key} was loaded and its text was not kept")))?;
            let file = DeclaringFile {
                source: self.source(source, document)?,
                lines: Lines::of(&document.text),
            };
            self.read.insert(source.clone(), file);
        }
        Ok(&self.read[key])
    }

    fn source(&mut self, key: &SourceKey, document: &Document) -> Result<Source> {
        let mut source = match &document.read_from {
            PluginRef::Remote { url, .. } => {
                match (hosted_file(url), url.strip_prefix("file://")) {
                    (Some(file), _) => Source {
                        repository: Some(file.repository.clone()),
                        path: Some(file.path.clone()),
                        r#ref: Some(file.revision),
                        ..source_at(hosted_source(&file.repository, &file.path), key)?
                    },
                    (None, Some(path)) => self.local(&file_path(path), key)?,
                    (None, None) => source_at(address_source(url), key)?,
                }
            }
            PluginRef::Local(path) => self.local(path, key)?,
        };
        let named_as_plugin = |path: &Path| {
            let files = self.declarations.local_files.iter();
            files
                .into_iter()
                .any(|file| matches!(file, LocalFile::Plugin { path: named, .. } if named == path))
        };
        let (kind, pin) = match &document.read_from {
            PluginRef::Remote { req, .. } => (SourceKind::Plugin, req.as_ref()),
            PluginRef::Local(path) if named_as_plugin(path) => (SourceKind::Plugin, None),
            PluginRef::Local(_) => (SourceKind::File, None),
        };
        source.kind = kind;
        source.pin = pin.and_then(|pin| VersionPin::try_from(pin.to_string()).ok());
        let version = document.version.as_ref().map(ToString::to_string);
        source.version = version.and_then(|v| DeclaredVersion::try_from(v).ok());
        Ok(source)
    }

    /// A file on this machine: the hosted repository's, where it is in a checkout
    /// of one, and so the same file a plugin address naming that repository reads.
    fn local(&mut self, path: &Path, key: &SourceKey) -> Result<Source> {
        let place = path.parent().zip(path.file_name()).and_then(|(dir, name)| {
            let (checkout, inside) = self.checkouts.of(dir)?;
            let name = name.to_string_lossy();
            let path = match inside {
                Some(inside) => format!("{}/{name}", inside.as_str()),
                None => name.into_owned(),
            };
            let path = FilePath::try_from(path).ok()?;
            Some((checkout.repository?, path, checkout.held))
        });
        match place {
            Some((repository, inside, held_at)) => Ok(Source {
                path: Some(inside.clone()),
                r#ref: held_at.and_then(|commit| commit.as_str().to_string().try_into().ok()),
                ..source_at(hosted_source(&repository, &inside), key).map(|source| Source {
                    repository: Some(repository),
                    ..source
                })?
            }),
            None => {
                let shown = path.display().to_string();
                let id = SourceId::try_from(format!("local:{shown}")).ok();
                Ok(Source {
                    path: FilePath::try_from(shown).ok(),
                    ..source_at(id, key)?
                })
            }
        }
    }
}

/// The path in a `file://` address: `/srv/x`, and on Windows `C:/x` from `/C:/x`.
fn file_path(path: &str) -> PathBuf {
    let drive = path
        .strip_prefix('/')
        .filter(|rest| cfg!(windows) && rest.as_bytes().get(1) == Some(&b':'));
    PathBuf::from(drive.unwrap_or(path))
}

fn source_at(id: Option<SourceId>, key: &SourceKey) -> Result<Source> {
    Ok(Source {
        id: id.ok_or_else(|| {
            Error::Io(format!(
                "{:?} cannot be named as a rule's source",
                key.as_str()
            ))
        })?,
        kind: SourceKind::File,
        repository: None,
        path: None,
        r#ref: None,
        version: None,
        pin: None,
        url: None,
    })
}

/// Where in a config each of its rules is.
struct Lines {
    rules: Vec<RuleLines>,
}

/// Whether an entry defines its rule or changes one defined elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "bool")]
enum Entry {
    #[default]
    Definition,
    Override,
}

impl From<bool> for Entry {
    fn from(is_override: bool) -> Self {
        match is_override {
            true => Entry::Override,
            false => Entry::Definition,
        }
    }
}

struct RuleLines {
    name: RuleName,
    entry: Entry,
    first: u64,
    fields: BTreeMap<&'static str, u64>,
}

#[derive(Deserialize)]
struct RawConfig {
    #[serde(default)]
    rules: Vec<Spanned<RawRule>>,
}

#[derive(Deserialize)]
struct RawRule {
    name: RuleName,
    #[serde(default, rename = "override")]
    entry: Entry,
    description: Option<Spanned<IgnoredAny>>,
    agent: Option<Spanned<IgnoredAny>>,
    judges: Option<Spanned<IgnoredAny>>,
    files: Option<Spanned<IgnoredAny>>,
    rationale: Option<Spanned<IgnoredAny>>,
    relevance: Option<Spanned<IgnoredAny>>,
    require_line_attribution: Option<Spanned<IgnoredAny>>,
    metadata: Option<Spanned<IgnoredAny>>,
}

impl Lines {
    /// Read them from a config that parsed; one this cannot read has none.
    fn of(text: &str) -> Lines {
        let raw: Vec<Spanned<RawRule>> =
            serde_saphyr::from_str::<RawConfig>(text).map_or_else(|_| Vec::new(), |raw| raw.rules);
        let written: Vec<&str> = text.lines().collect();
        let rules = raw
            .into_iter()
            .map(|entry| {
                let first = entry.referenced.line();
                let rule = entry.value;
                let fields = [
                    ("description", rule.description),
                    ("agent", rule.agent),
                    ("judges", rule.judges),
                    ("files", rule.files),
                    ("rationale", rule.rationale),
                    ("relevance", rule.relevance),
                    ("require_line_attribution", rule.require_line_attribution),
                    ("metadata", rule.metadata),
                ]
                .into_iter()
                .filter_map(|(field, value)| {
                    let line = value?.referenced.line();
                    Some((field, key_line(&written, field, first, line)))
                })
                .collect();
                RuleLines {
                    name: rule.name,
                    entry: rule.entry,
                    first,
                    fields,
                }
            })
            .collect();
        Lines { rules }
    }

    /// The line of the entry that defines `rule`.
    fn base(&self, rule: &str) -> Option<u64> {
        self.rules
            .iter()
            .find(|r| r.name.0 == rule && r.entry == Entry::Definition)
            .map(|r| r.first)
    }

    /// The line an override of `rule` gives `field` on.
    fn field(&self, rule: &str, field: &str) -> Option<u64> {
        self.rules
            .iter()
            .filter(|r| r.name.0 == rule && r.entry == Entry::Override)
            .find_map(|r| r.fields.get(field))
            .copied()
    }
}

/// The line `field:` itself is on: a value written as a block starts below it.
fn key_line(written: &[&str], field: &str, first: u64, value: u64) -> u64 {
    let key = format!("{field}:");
    (first..=value)
        .rev()
        .find(|line| {
            let text = written.get(*line as usize - 1).copied().unwrap_or("");
            text.trim_start_matches([' ', '-', '{']).starts_with(&key)
        })
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::RULE_FIELDS;

    /// [`RawRule`] names each field a rule can be changed by.
    #[test]
    fn every_field_an_override_can_change_has_its_line() {
        for field in RULE_FIELDS.iter().filter(|field| **field != "name") {
            let lines = Lines::of(&format!(
                "rules:\n  - name: one\n    override: true\n    {field}: []\n"
            ));
            assert_eq!(lines.field("one", field), Some(4), "{field}");
        }
    }

    #[test]
    fn a_rule_and_each_field_it_changes_are_found_at_their_lines() {
        let lines = Lines::of(
            "version: 1\nrules:\n  - name: one\n    description: >-\n      It\n      holds.\n  \
             # why\n  - description: Two holds.\n    name: two\n  - name: two\n    override: true\n    \
             files:\n      include: [a]\n    judges: 3\n  - { name: three, description: d }\n",
        );
        assert_eq!(lines.base("one"), Some(3));
        assert_eq!(lines.base("two"), Some(8));
        assert_eq!(lines.base("three"), Some(15));
        assert_eq!(lines.field("two", "files"), Some(12));
        assert_eq!(lines.field("two", "judges"), Some(14));
        assert_eq!(lines.field("two", "agent"), None);
        assert_eq!(lines.base("four"), None);
    }
}
