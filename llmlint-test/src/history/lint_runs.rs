//! The lint runs behind suite runs: llmlint's own history of them, which only
//! llmlint reads and removes, and what it says of one with the facts of the real
//! checkout in place of the throwaway snapshot's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::origin::LintAnswer;
use super::store::{CheckoutRule, LintRuns, Record, Removed};
use crate::documents::{
    CaseRun, LintPart, LintUnavailable, PruneMode, RepositoryId, RuleId, RunId, SuiteId,
    ToolVersion, Violation,
};
use crate::documents::{ConversationState, Digest, Outcome};
use crate::error::{Error, Program, Result};
use crate::links;
use crate::llmlint::Llmlint;
use crate::locate::{self, Located};
use crate::settings::Settings;

/// The label each lint run carries: the id of its suite run.
pub(crate) const SUITE_LABEL: &str = "llmlint-test.suite";

/// The most the ids given to one llmlint may take: Windows ends a command line at
/// 32,767 characters, and Linux and macOS at some hundreds of thousands.
const IDS_LENGTH: usize = if cfg!(windows) { 24_000 } else { 200_000 };

/// What llmlint says of a lint run it kept.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct LintRun {
    pub rule_set: Option<JudgedRules>,
    pub outcomes: Vec<RuleOutcome>,
    pub conversations: Vec<Conversation>,
}

/// The rules a lint run was judged by.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct JudgedRules {
    pub rules: Vec<JudgedRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct JudgedRule {
    pub id: RuleId,
    pub digest: Digest,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RuleOutcome {
    pub rule_id: RuleId,
    pub outcome: Outcome,
    pub rationale: Option<String>,
    pub violations: Vec<Violation>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Conversation {
    pub rules: Vec<RuleId>,
    pub session: Option<super::query::SessionId>,
    pub history_ids: Vec<super::query::SessionId>,
    pub state: ConversationState,
}

/// llmlint's history in one directory.
pub(crate) struct LintHistory {
    directory: PathBuf,
    settings: Settings,
    /// Found when first needed: most questions need none.
    llmlint: OnceLock<Llmlint>,
}

/// The llmlint `settings` name, else the first on PATH, else the one beside
/// llmlint-test, and the PATH it is given so that it finds a oneharness found only
/// there.
pub(crate) fn locate_llmlint(
    settings: &Settings,
) -> Result<(Located, Option<std::ffi::OsString>, Result<Located>)> {
    let bin = locate::locate(Program::Llmlint, settings.llmlint.bin.as_ref())?;
    let oneharness = locate::locate(Program::Oneharness, settings.judge.oneharness_bin.as_ref());
    let path = match oneharness.as_ref().ok().and_then(Located::beside_dir) {
        Some(dir) => Some(locate::path_with(std::env::var_os("PATH").as_deref(), dir)?),
        None => None,
    };
    Ok((bin, path, oneharness))
}

impl LintHistory {
    pub fn new(directory: PathBuf, settings: Settings) -> Self {
        LintHistory {
            directory,
            settings,
            llmlint: OnceLock::new(),
        }
    }

    /// [`LintHistory::new`], asked through an llmlint already at hand.
    pub fn through(directory: PathBuf, settings: Settings, llmlint: Llmlint) -> Self {
        LintHistory {
            directory,
            settings,
            llmlint: OnceLock::from(llmlint),
        }
    }

    fn llmlint(&self) -> Result<&Llmlint> {
        if self.llmlint.get().is_none() {
            let (bin, path, _) = locate_llmlint(&self.settings)?;
            let llmlint = Llmlint::at(&bin.program, path, &self.directory)?;
            return Ok(self.llmlint.get_or_init(|| llmlint));
        }
        self.llmlint.get().ok_or_else(|| {
            Error::Usage("no llmlint is at hand to ask about its lint runs".to_string())
        })
    }

    /// Ask `llmlint history` a question about this directory.
    fn ask(&self, question: &[&str], format: &str) -> Result<std::result::Result<String, String>> {
        let directory = self.directory.to_str().ok_or_else(|| Error::Setting {
            setting: "history.dir".to_string(),
            reason: format!("{} is not UTF-8", self.directory.display()),
        })?;
        // From its own directory, so that no project's llmlint config is read.
        let how = ["--dir", directory, "--no-discovery", "--format", format];
        self.llmlint()?
            .history(&[question, &how].concat(), &self.directory)
    }

    fn failed(&self, question: &[&str], reason: String) -> Error {
        // The ids of a prune can run to pages.
        let shown = question.iter().take(3).copied().collect::<Vec<_>>();
        Error::Llmlint {
            command: format!("history {}", shown.join(" ")),
            cwd: self.directory.clone(),
            reason,
        }
    }

    fn read<T: serde::de::DeserializeOwned>(&self, question: &[&str], said: &str) -> Result<T> {
        serde_json::from_str(said)
            .map_err(|e| self.failed(question, format!("its output is malformed: {e}")))
    }

    /// Lint run `id`, as llmlint kept it.
    pub fn run(&self, id: &RunId) -> Result<LintRun> {
        let question = ["run", id.as_str()];
        let said = self
            .ask(&question, "json")?
            .map_err(|reason| self.failed(&question, reason))?;
        self.read(&question, &said)
    }

    /// Part `what` of `case`'s lint run in `format`, or why there is none to have.
    fn part(
        &self,
        record: &Record,
        case: &CaseRun,
        what: LintPart,
        index: Option<u32>,
        format: &str,
    ) -> Result<std::result::Result<String, LintAnswer>> {
        let missing = || LintAnswer::Unavailable(LintUnavailable::Missing, None);
        let Some(id) = &case.lint_run else {
            return Ok(Err(LintAnswer::Unavailable(
                LintUnavailable::NoLintRun,
                None,
            )));
        };
        if !self.directory.exists() {
            return Ok(Err(missing()));
        }
        let row = &record.recorded.suite.row;
        if let Some(needs) = &row.llmlint_version {
            if self
                .llmlint()?
                .release()
                .is_some_and(|here| older(&here, needs))
            {
                return Ok(Err(LintAnswer::Unavailable(
                    LintUnavailable::OlderLlmlint,
                    Some(needs.clone()),
                )));
            }
        }
        let index = index.map(|index| index.to_string());
        let mut question = vec![
            match what {
                LintPart::Run => "run",
                LintPart::Diff => "diff",
                LintPart::Conversation => "conversation",
            },
            id.as_str(),
        ];
        question.extend(index.as_deref());
        match self.ask(&question, format)? {
            Ok(said) => Ok(Ok(said)),
            // Whether it is gone, llmlint's list says and its message only words.
            Err(_) if !self.of_suite(&row.id)?.contains(id) => Ok(Err(missing())),
            Err(reason) => Err(self.failed(&question, reason)),
        }
    }

    /// Part `what` of `case`'s lint run, with the facts of the real checkout.
    pub fn document(
        &self,
        record: &Record,
        case: &CaseRun,
        what: LintPart,
        index: Option<u32>,
    ) -> Result<LintAnswer> {
        let said = match self.part(record, case, what, index, "json")? {
            Ok(said) => said,
            Err(answer) => return Ok(answer),
        };
        let mut document: Map<String, Value> = self.read(&["the lint run"], &said)?;
        let real = RealCheckout::of(record, case);
        match what {
            LintPart::Run => real.stand_in_run(&mut document),
            LintPart::Diff => real.stand_in_diff(&mut document),
            LintPart::Conversation => {
                if let Some(conversation) = document.get_mut("conversation") {
                    real.stand_in_conversation(conversation);
                }
            }
        }
        Ok(LintAnswer::Document(document))
    }

    /// A conversation as its harness writes it for a person; `None` where there is
    /// none to have.
    pub fn transcript(
        &self,
        record: &Record,
        case: &CaseRun,
        index: u32,
    ) -> Result<Option<String>> {
        let part = self.part(record, case, LintPart::Conversation, Some(index), "human")?;
        Ok(part.ok())
    }
}

/// Whether release `here` came before `other`, by their numbers.
fn older(here: &ToolVersion, other: &ToolVersion) -> bool {
    let numbers = |version: &ToolVersion| -> Vec<u64> {
        version
            .as_str()
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    numbers(here) < numbers(other)
}

impl LintRuns for LintHistory {
    fn of_suite(&self, suite: &SuiteId) -> Result<BTreeSet<RunId>> {
        #[derive(Deserialize)]
        struct Runs {
            rows: Vec<Row>,
        }
        #[derive(Deserialize)]
        struct Row {
            id: RunId,
        }
        if !self.directory.exists() {
            return Ok(BTreeSet::new());
        }
        let label = format!("{SUITE_LABEL}={}", suite.as_str());
        let mut question = vec!["runs", "--label", &label, "--since", "1970-01-01"];
        question.extend(["--limit", "1000000"]);
        let said = self
            .ask(&question, "json")?
            .map_err(|reason| self.failed(&question, reason))?;
        let runs: Runs = self.read(&question, &said)?;
        Ok(runs.rows.into_iter().map(|row| row.id).collect())
    }

    fn remove(&self, runs: &BTreeSet<RunId>, mode: PruneMode) -> Result<Removed> {
        #[derive(Deserialize)]
        struct Pruned {
            runs: u64,
            bytes: u64,
        }
        let mut removed = Removed::default();
        if runs.is_empty() || !self.directory.exists() {
            return Ok(removed);
        }
        self.llmlint()?.check_history(&self.directory)?;
        let mut left = runs.iter().peekable();
        while left.peek().is_some() {
            let mut question = vec!["prune"];
            if mode == PruneMode::Applied {
                question.push("--yes");
            }
            question.push("--run");
            let mut length = 0;
            while let Some(id) = left.next_if(|id| length + id.as_str().len() < IDS_LENGTH) {
                length += id.as_str().len() + 1;
                question.push(id.as_str());
            }
            let said = self
                .ask(&question, "json")?
                .map_err(|reason| self.failed(&question, reason))?;
            let pruned: Pruned = self.read(&question, &said)?;
            removed.runs += pruned.runs;
            removed.bytes += pruned.bytes;
        }
        Ok(removed)
    }
}

/// What a case's snapshot could not say: the repository, the commit and the rules
/// of the real checkout.
struct RealCheckout<'a> {
    repository: Option<&'a RepositoryId>,
    case: &'a CaseRun,
    rules: BTreeMap<&'a str, &'a CheckoutRule>,
}

impl<'a> RealCheckout<'a> {
    fn of(record: &'a Record, case: &'a CaseRun) -> Self {
        RealCheckout {
            repository: record.recorded.suite.row.repository.as_ref(),
            case,
            rules: record
                .checkout
                .iter()
                .map(|rule| (&*rule.name, rule))
                .collect(),
        }
    }

    /// The rule a snapshot's id names: a config names each rule once, so by name.
    fn rule(&self, id: &Value) -> Option<&'a CheckoutRule> {
        let name = id.as_str()?.rsplit_once('#')?.1;
        self.rules.get(name).copied()
    }

    fn stand_in_id(&self, id: &mut Value) {
        if let Some(rule) = self.rule(id) {
            *id = json!(rule.id);
        }
    }

    /// A lint judges a change against its base with the working tree in place, so
    /// there is a base to name and no head.
    fn stand_in_change(&self, diff: Option<&mut Value>) {
        let Some(Value::Object(diff)) = diff else {
            return;
        };
        let base = self.case.base.as_ref();
        let url = self
            .repository
            .zip(base)
            .and_then(|(repository, base)| links::commit(repository, base));
        diff.insert("base".to_string(), json!(base));
        diff.insert("base_url".to_string(), json!(url));
    }

    fn stand_in_diff(&self, document: &mut Map<String, Value>) {
        self.stand_in_change(document.get_mut("diff"));
    }

    fn stand_in_conversation(&self, conversation: &mut Value) {
        let rules = conversation.get_mut("rules").and_then(Value::as_array_mut);
        for id in rules.into_iter().flatten() {
            self.stand_in_id(id);
        }
    }

    fn stand_in_run(&self, document: &mut Map<String, Value>) {
        document.insert("repository".to_string(), json!(self.repository));
        self.stand_in_change(document.get_mut("diff"));
        if let Some(outcomes) = document.get_mut("outcomes").and_then(Value::as_array_mut) {
            for id in outcomes.iter_mut().filter_map(|o| o.get_mut("rule_id")) {
                self.stand_in_id(id);
            }
        }
        if let Some(conversations) = document
            .get_mut("conversations")
            .and_then(Value::as_array_mut)
        {
            for conversation in conversations {
                self.stand_in_conversation(conversation);
            }
        }
        if let Some(Value::Object(rule_set)) = document.get_mut("rule_set") {
            self.stand_in_rules(rule_set);
        }
    }

    fn stand_in_rules(&self, rule_set: &mut Map<String, Value>) {
        rule_set.insert("repository".to_string(), json!(self.repository));
        let mut sources: Vec<Value> = Vec::new();
        for definition in rule_set
            .get_mut("rules")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let known = definition.get("id").and_then(|id| self.rule(id));
            if let (Some(rule), Value::Object(definition)) = (known, &mut *definition) {
                for (member, real) in [
                    ("id", json!(rule.id)),
                    ("source", json!(rule.source)),
                    ("line", json!(rule.line)),
                    ("url", json!(rule.url)),
                    ("overrides", json!(rule.overrides)),
                ] {
                    definition.insert(member.to_string(), real);
                }
            }
            let own = definition.get("source").cloned();
            let changed = definition
                .get("overrides")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|change| change.get("source").cloned());
            for source in own.into_iter().chain(changed) {
                if !sources.iter().any(|known| known["id"] == source["id"]) {
                    sources.push(source);
                }
            }
        }
        rule_set.insert("sources".to_string(), json!(sources));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_older_by_their_numbers() {
        let older = |here: &str, other: &str| {
            let version = |text: &str| ToolVersion::try_from(text.to_string()).unwrap();
            super::older(&version(here), &version(other))
        };
        assert!(older("0.4.9", "0.4.27"));
        assert!(!older("0.4.27", "0.4.27"));
        assert!(!older("0.10.0", "0.9.9"));
        assert!(!older("0.4.27-rc.1", "0.4.27"));
    }
}
