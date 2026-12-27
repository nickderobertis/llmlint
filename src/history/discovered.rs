//! What a discovery plugin gives llmlint, and how it is told apart from this
//! machine's own. Everything in it is data: a path, a session or a directory it
//! names is on another machine and is shown, never opened. Pure.

use std::collections::HashSet;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::documents::{
    Directory, DiscoveredBy, HistoryRun, RuleDefinition, RuleId, RuleSet, RunId, SourceId,
};
use crate::discovery::{Discovered, Invalid, PluginName};

/// llmlint's part of an answer to `discover`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Found {
    pub runs: Vec<HistoryRun>,
    pub rule_sets: Vec<RuleSet>,
}

impl<'de> Deserialize<'de> for Found {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Members {
            runs: Vec<HistoryRun>,
            rule_sets: Vec<RuleSet>,
        }
        let Opened(Members { runs, rule_sets }) = Opened::deserialize(deserializer)?;
        Ok(Found { runs, rule_sets })
    }
}

impl Discovered for Found {
    fn check(&self) -> Result<(), Invalid> {
        for set in &self.rule_sets {
            declared(set)?;
        }
        self.runs.iter().try_for_each(check_run)
    }
}

/// A rule as it is told apart once it has its id here: the several ways to write one
/// file of the plugin's own machine are one.
#[derive(PartialEq, Eq, Hash)]
enum Told<'a> {
    InFile { path: &'a str, name: &'a str },
    Hosted(&'a RuleId),
}

fn told(id: &RuleId) -> Told<'_> {
    match machine_path(id.source()) {
        Some(path) => Told::InFile {
            path,
            name: id.name(),
        },
        None => Told::Hosted(id),
    }
}

/// Whether two ids are of one source, however each writes a file of the plugin's own
/// machine.
fn same_source(one: &str, other: &str) -> bool {
    machine_path(one).unwrap_or(one) == machine_path(other).unwrap_or(other)
}

/// The rules of `set`, each declared once, by an id made of its source's and its name.
fn declared(set: &RuleSet) -> Result<HashSet<Told<'_>>, Invalid> {
    let mut rules = HashSet::new();
    for rule in &set.rules {
        if rule.id.name() != rule.name.0 || !same_source(rule.id.source(), rule.source.id.as_str())
        {
            let id = rule.id.as_str();
            return Err(Invalid(format!("{id} is not its source's id and its name")));
        }
        if !rules.insert(told(&rule.id)) {
            let id = rule.id.as_str();
            return Err(Invalid(format!("a rule set declares {id} twice")));
        }
    }
    Ok(rules)
}

/// Hold everything `run` names by id or by place to what it has.
fn check_run(run: &HistoryRun) -> Result<(), Invalid> {
    let wrong = |what: String| Err(Invalid(format!("run {}: {what}", run.row.id.as_str())));
    let declared = run.rule_set.as_ref().map(declared).transpose()?;
    let known = |id: &RuleId| {
        declared
            .as_ref()
            .is_none_or(|rules| rules.contains(&told(id)))
    };
    let asked: Vec<HashSet<Told>> = run
        .conversations
        .iter()
        .map(|conversation| conversation.rules.iter().map(told).collect())
        .collect();
    let mut judged = HashSet::new();
    for outcome in &run.outcomes {
        let id = &outcome.rule_id;
        if !known(id) || !judged.insert(told(id)) {
            return wrong(format!("{} is not one of its rules, once", id.as_str()));
        }
        for index in &outcome.conversations {
            let there = asked.get(*index as usize);
            if !there.is_some_and(|rules| rules.contains(&told(id))) {
                return wrong(format!("no conversation {index} judged {}", id.as_str()));
            }
        }
    }
    let mut rules = run.conversations.iter().flat_map(|c| &c.rules);
    match rules.find(|id| !known(id)) {
        Some(id) => wrong(format!("a conversation judged {}", id.as_str())),
        None => Ok(()),
    }
}

/// A `T` a plugin wrote, read once every address in it that no browser should be
/// sent to is gone.
pub(crate) struct Opened<T>(pub T);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Opened<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut given = Value::deserialize(deserializer)?;
        drop_addresses(&mut given);
        serde_json::from_value(given)
            .map(Opened)
            .map_err(de::Error::custom)
    }
}

/// Take out each address that is not `http` or `https`. A harness's `records` are
/// a transcript, which is given back as it came.
fn drop_addresses(value: &mut Value) {
    match value {
        Value::Object(members) => {
            for (name, member) in members.iter_mut().filter(|(name, _)| *name != "records") {
                let address = name == "url" || name.ends_with("_url");
                match member.as_str() {
                    Some(text) if address => {
                        if !(text.starts_with("https://") || text.starts_with("http://")) {
                            *member = Value::Null;
                        }
                    }
                    _ => drop_addresses(member),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(drop_addresses),
        _ => {}
    }
}

/// The id run `theirs` of plugin `from` has here: its own where that is unlike any
/// other machine's, which ids of the older form do not promise.
pub(crate) fn run_id(from: &PluginName, theirs: &RunId) -> RunId {
    static UNLIKE_ANY: LazyLock<Regex> = LazyLock::new(|| {
        // What `io::history::generate_id` makes.
        Regex::new(r"^[0-9]{8}T[0-9]{6}Z-[0-9a-f]{8}-[0-9a-f]{24}$")
            .expect("the pattern is a constant")
    });
    if UNLIKE_ANY.is_match(theirs.as_str()).unwrap_or(false) {
        return theirs.clone();
    }
    RunId::try_from(format!("{from}:{}", theirs.as_str()))
        .expect("a name and an id hold no whitespace")
}

/// The path in `source` where it names a file of its writer's own machine.
fn machine_path(source: &str) -> Option<&str> {
    let path = match source.strip_prefix("file://") {
        // `file:///C:/x` is `C:/x`.
        Some(path) => match path.strip_prefix('/') {
            Some(drive) if drive.get(1..2) == Some(":") => drive,
            _ => path,
        },
        None => {
            let (machine, path) = source.split_once(':')?;
            let named = PluginName::try_from(machine.to_string()).is_ok();
            (machine == "local" || named).then_some(path)?
        }
    };
    // `localhost:8080/…` is a host and its port.
    Directory::try_from(path.to_string()).ok()?;
    Some(path)
}

/// `source` where it names a file of plugin `from`'s own machine: under the
/// plugin's name in place of `local`, so that no two machines' files are one.
fn machine_source(from: &PluginName, source: &str) -> Option<String> {
    let named = format!("{from}:{}", machine_path(source)?);
    SourceId::try_from(named.clone()).ok().map(|_| named)
}

fn place_source(from: &PluginName, id: &mut SourceId) {
    let placed = machine_source(from, id.as_str()).and_then(|id| SourceId::try_from(id).ok());
    if let Some(placed) = placed {
        *id = placed;
    }
}

fn place_rule(from: &PluginName, id: &mut RuleId) {
    let placed = machine_source(from, id.source())
        .and_then(|source| RuleId::try_from(format!("{source}#{}", id.name())).ok());
    if let Some(placed) = placed {
        *id = placed;
    }
}

fn place_definition(from: &PluginName, rule: &mut RuleDefinition) {
    place_rule(from, &mut rule.id);
    place_source(from, &mut rule.source.id);
    for change in &mut rule.overrides {
        place_source(from, &mut change.source.id);
    }
}

/// Tell the files `set` names on its own machine from this one's.
pub(crate) fn place_rule_set(from: &PluginName, set: &mut RuleSet) {
    for source in &mut set.sources {
        place_source(from, &mut source.id);
    }
    for rule in &mut set.rules {
        place_definition(from, rule);
    }
}

/// Make `run` one of plugin `from`'s, whatever it says of where it came from.
pub(crate) fn place_run(from: &PluginName, run: &mut HistoryRun) {
    run.row.id = run_id(from, &run.row.id);
    run.row.discovered_by = DiscoveredBy::Plugin(from.clone().into());
    run.count_outcomes();
    if let Some(set) = &mut run.rule_set {
        place_rule_set(from, set);
    }
    for outcome in &mut run.outcomes {
        place_rule(from, &mut outcome.rule_id);
    }
    for conversation in &mut run.conversations {
        for rule in &mut conversation.rules {
            place_rule(from, rule);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_another_machine_goes_under_its_name_and_a_hosted_one_stays() {
        let from = PluginName::try_from("laptop".to_string()).unwrap();
        let placed = |id: &str| {
            let mut id = SourceId::try_from(id.to_string()).unwrap();
            place_source(&from, &mut id);
            String::from(id)
        };
        for (given, expected) in [
            ("local:/srv/a b.yml", "laptop:/srv/a b.yml"),
            (r"local:C:\a.yml", r"laptop:C:\a.yml"),
            ("file:///srv/a.yml", "laptop:/srv/a.yml"),
            ("file:///C:/a.yml", "laptop:C:/a.yml"),
            ("another:/srv/a.yml", "laptop:/srv/a.yml"),
            (
                "github.example.com/acme/shared/a.yml",
                "github.example.com/acme/shared/a.yml",
            ),
            (
                "127.0.0.1:8080/acme/shared/a.yml",
                "127.0.0.1:8080/acme/shared/a.yml",
            ),
            (
                "localhost:8080/acme/shared/a.yml",
                "localhost:8080/acme/shared/a.yml",
            ),
            (
                "https://rules.example.com/a.yml",
                "https://rules.example.com/a.yml",
            ),
        ] {
            assert_eq!(placed(given), expected, "{given}");
        }
    }
}
