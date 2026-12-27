//! What a discovery plugin gives llmlint-test, and how it is told apart from this
//! machine's own. Everything in it is data: a path, a session or a directory it
//! names is on another machine and is shown, never opened. Pure.

use std::collections::{BTreeMap, BTreeSet};

use llmlint::discovery::{Discovered, Invalid, PluginName};
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::origin::Recorded;
use crate::documents::{
    every_wording_is_carried, Digest, Directory, DiscoveredBy, RuleEvaluation, RuleId, RuleRef,
    SourceId, SuiteId, TestSuite, Wording,
};
use crate::names::RuleName;

/// llmlint-test's part of an answer to `discover`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Found {
    suites: Vec<TestSuite>,
    evaluations: Vec<RuleEvaluation>,
    wordings: Vec<Wording>,
}

impl<'de> Deserialize<'de> for Found {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Members {
            suites: Vec<TestSuite>,
            evaluations: Vec<RuleEvaluation>,
            wordings: Vec<Wording>,
        }
        let Opened(members) = Opened::<Members>::deserialize(deserializer)?;
        Ok(Found {
            suites: members.suites,
            evaluations: members.evaluations,
            wordings: members.wordings,
        })
    }
}

impl Discovered for Found {
    fn check(&self) -> Result<(), Invalid> {
        every_wording_is_carried(&self.evaluations, &self.wordings).map_err(Invalid)?;
        let ids: BTreeSet<&SuiteId> = self.suites.iter().map(|suite| &suite.row.id).collect();
        if ids.len() != self.suites.len() {
            return Err(Invalid("it gives a suite run twice".to_string()));
        }
        let mut suites = self.evaluations.iter().map(|e| &e.evaluation.suite);
        if let Some(unknown) = suites.find(|suite| !ids.contains(suite)) {
            let id = unknown.as_str();
            return Err(Invalid(format!(
                "it does not give suite run {id}, judged in"
            )));
        }
        let expected = self
            .suites
            .iter()
            .flat_map(|suite| &suite.cases)
            .flat_map(|case| &case.expectations)
            .map(|expectation| &expectation.rule);
        let judged = self.evaluations.iter().map(|evaluation| &evaluation.rule);
        let worded = self.wordings.iter().map(|wording| &wording.rule);
        if let Some(rule) = expected.chain(judged).chain(worded).find(|r| !is_one(r)) {
            return Err(Invalid(format!(
                "the id of rule {:?} is not its source's id and its name",
                &*rule.name
            )));
        }
        for recorded in self.clone().recorded() {
            let id = recorded.suite.row.id.clone();
            if recorded.held_to(&id).is_none() {
                return Err(Invalid(format!(
                    "suite run {} does not agree with itself",
                    id.as_str()
                )));
            }
        }
        Ok(())
    }
}

/// Whether a rule's id is made of its name and the id of its source.
fn is_one(rule: &RuleRef) -> bool {
    rule.id.as_ref().is_none_or(|id| {
        let own = |source: &str| machine_path(source).map(String::from);
        id.name() == &*rule.name
            && rule.source.as_ref().is_none_or(|source| {
                let (one, other) = (id.source(), source.id.as_str());
                one == other || (own(one).is_some() && own(one) == own(other))
            })
    })
}

type Worded<'a> = (&'a Option<RuleId>, &'a RuleName, &'a Digest);

impl Found {
    /// Each suite run with what was judged in it.
    pub fn recorded(self) -> Vec<Recorded> {
        let texts: BTreeMap<Worded, &String> = self
            .wordings
            .iter()
            .map(|w| ((&w.rule.id, &w.rule.name, &w.digest), &w.description))
            .collect();
        let mut judged: BTreeMap<&SuiteId, (Vec<RuleEvaluation>, Vec<Wording>)> = BTreeMap::new();
        for told in &self.evaluations {
            let (evaluations, wordings) = judged.entry(&told.evaluation.suite).or_default();
            evaluations.push(told.clone());
            let Some(digest) = &told.evaluation.definition_digest else {
                continue;
            };
            let text = texts.get(&(&told.rule.id, &told.rule.name, digest));
            // Under the rule as it was judged: a wording given once for several suite
            // runs can name another revision of its file.
            let is_known = |w: &Wording| w.digest == *digest && w.rule == told.rule;
            if let (Some(text), false) = (text, wordings.iter().any(is_known)) {
                wordings.push(Wording {
                    rule: told.rule.clone(),
                    digest: digest.clone(),
                    description: text.to_string(),
                });
            }
        }
        self.suites
            .iter()
            .map(|suite| {
                let (evaluations, wordings) = judged.remove(&suite.row.id).unwrap_or_default();
                Recorded::of(suite, &evaluations, &wordings)
            })
            .collect()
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

/// Every member of `value`, at any depth, given to `each` with its name. A harness's
/// `records` are a transcript, which is given back as it came.
fn each_member(value: &mut Value, each: &mut impl FnMut(&str, &mut Value)) {
    match value {
        Value::Object(members) => {
            for (name, member) in members.iter_mut().filter(|(name, _)| *name != "records") {
                each(name, member);
                each_member(member, each);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| each_member(item, each)),
        _ => {}
    }
}

/// Take out each address that is not `http` or `https`.
fn drop_addresses(value: &mut Value) {
    each_member(value, &mut |name, member| {
        let is_address = name == "url" || name.ends_with("_url");
        let opens = |text: &str| text.starts_with("https://") || text.starts_with("http://");
        if is_address && member.as_str().is_some_and(|text| !opens(text)) {
            *member = Value::Null;
        }
    });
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

/// `source` where it names a file of plugin `from`'s own machine: under the plugin's
/// name in place of `local`, so that no two machines' files are one.
fn placed(from: &PluginName, source: &str) -> Option<String> {
    let named = format!("{from}:{}", machine_path(source)?);
    SourceId::try_from(named.clone()).ok().map(|_| named)
}

/// The same of a rule's id.
fn placed_rule(from: &PluginName, id: &str) -> Option<String> {
    let (source, name) = id.rsplit_once('#')?;
    Some(format!("{}#{name}", placed(from, source)?))
}

fn place_rule(from: &PluginName, id: &mut RuleId) {
    let placed = placed_rule(from, id.as_str()).and_then(|id| RuleId::try_from(id).ok());
    if let Some(placed) = placed {
        *id = placed;
    }
}

fn place_ref(from: &PluginName, rule: &mut RuleRef) {
    if let Some(id) = &mut rule.id {
        place_rule(from, id);
    }
    if let Some(source) = &mut rule.source {
        let placed = placed(from, source.id.as_str()).and_then(|id| SourceId::try_from(id).ok());
        if let Some(placed) = placed {
            source.id = placed;
        }
    }
}

/// Make `recorded` one of plugin `from`'s, whatever it says of where it came from.
pub(crate) fn place(from: &PluginName, recorded: &mut Recorded) {
    recorded.suite.row.discovered_by = DiscoveredBy::Plugin(from.clone().into());
    for case in &mut recorded.suite.cases {
        for expectation in &mut case.expectations {
            place_ref(from, &mut expectation.rule);
        }
        for conversation in &mut case.conversations {
            for rule in &mut conversation.rules {
                place_rule(from, rule);
            }
        }
    }
    for rule in &mut recorded.rules {
        place_ref(from, rule);
    }
}

/// The same of one of llmlint's documents, which is carried unread: each rule and
/// source it names by id.
pub(crate) fn place_document(from: &PluginName, document: &mut Value) {
    let place = |id: &mut Value| {
        let text = id.as_str().unwrap_or_default();
        if let Some(placed) = placed_rule(from, text).or_else(|| placed(from, text)) {
            *id = Value::String(placed);
        }
    };
    each_member(document, &mut |name, member| match (name, member) {
        ("id" | "rule_id", id) => place(id),
        ("rules", Value::Array(rules)) => rules.iter_mut().for_each(place),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Here and not in a journey: each spelling would be another plugin to start.
    #[test]
    fn a_file_of_another_machine_goes_under_its_name_and_a_hosted_one_stays() {
        let from = PluginName::try_from("laptop".to_string()).unwrap();
        for (given, expected) in [
            ("local:/srv/a b.yml", Some("laptop:/srv/a b.yml")),
            (r"local:C:\a.yml", Some(r"laptop:C:\a.yml")),
            ("file:///srv/a.yml", Some("laptop:/srv/a.yml")),
            ("file:///C:/a.yml", Some("laptop:C:/a.yml")),
            ("another:/srv/a.yml", Some("laptop:/srv/a.yml")),
            ("github.example.com/acme/shared/a.yml", None),
            ("localhost:8080/acme/shared/a.yml", None),
            ("https://rules.example.com/a.yml", None),
        ] {
            assert_eq!(placed(&from, given).as_deref(), expected, "{given}");
        }
    }
}
