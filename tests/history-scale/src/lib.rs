//! A made-up history of a chosen size, the same for one seed, written through the
//! recorder a real `lint` ends in. Every name and text in it is invented.

use std::path::Path;
use std::time::{Duration, SystemTime};

use llmlint::domain::config::{MaxRuns, Relevance};
use llmlint::domain::report::Report;
use llmlint::domain::rule_listing::{AgentName, RuleName};
use llmlint::domain::verdict;
use llmlint::errors::{Error, Result};
use llmlint::history::documents::{
    Agent, Conversation, ConversationState, Outcome, PatchRetention, RuleDefinition, RuleFiles,
    RuleOutcome, RuleSet, SchemaVersion, Source, SourceKind, Violation, Votes,
};
use llmlint::history::identity::{hosted_source, rule_id, wording_digest};
use llmlint::history::recording::{JudgedDiff, Position, Recording};
use llmlint::history::History;
use llmlint::io::configfs::SourceKey;

/// How large a history to make.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    pub runs: usize,
    pub repositories: usize,
    /// Distinct rules over all repositories.
    pub rules: usize,
    /// Rules each run evaluates.
    pub outcomes: usize,
    /// How many of the runs evaluate the one busiest rule.
    pub busiest: usize,
    /// The days the runs are spread over, ending now.
    pub days: u64,
}

impl Shape {
    /// The history `llmlint-history-query-seconds` is measured over.
    pub const BUDGET: Shape = Shape {
        runs: 10_000,
        repositories: 40,
        rules: 400,
        outcomes: 60,
        busiest: 5_000,
        // Within the 90 days a question covers by default, whenever it is asked.
        days: 89,
    };

    /// The same history over `runs` runs, the busiest rule still in half of them.
    pub const fn of_runs(runs: usize) -> Shape {
        Shape {
            runs,
            busiest: runs / 2,
            ..Shape::BUDGET
        }
    }
}

/// The name of the rule [`Shape::busiest`] counts.
pub const BUSIEST_RULE: &str = "rule_0";

/// A small generator of repeatable numbers (SplitMix64).
#[derive(Debug, Clone)]
pub struct Seeded(u64);

impl Seeded {
    pub fn new(seed: u64) -> Self {
        Seeded(seed)
    }

    /// A number below `bound`.
    pub fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % bound.max(1) as u64) as usize
    }

    /// `count` words of review prose.
    pub fn words(&mut self, count: usize) -> String {
        const WORDS: [&str; 64] = [
            "the",
            "change",
            "adds",
            "a",
            "function",
            "that",
            "reads",
            "its",
            "input",
            "without",
            "checking",
            "it",
            "first",
            "so",
            "an",
            "empty",
            "value",
            "reaches",
            "parser",
            "and",
            "error",
            "names",
            "no",
            "file",
            "or",
            "next",
            "step",
            "test",
            "drives",
            "only",
            "happy",
            "path",
            "while",
            "failure",
            "is",
            "never",
            "asserted",
            "comment",
            "restates",
            "what",
            "code",
            "already",
            "says",
            "each",
            "caller",
            "must",
            "now",
            "handle",
            "both",
            "cases",
            "documented",
            "default",
            "still",
            "holds",
            "for",
            "existing",
            "configs",
            "because",
            "new",
            "option",
            "stays",
            "unset",
            "until",
            "asked",
        ];
        let words: Vec<&str> = (0..count).map(|_| WORDS[self.below(WORDS.len())]).collect();
        words.join(" ")
    }

    fn commit(&mut self) -> String {
        const DIGITS: &[u8] = b"0123456789abcdef";
        (0..40).map(|_| DIGITS[self.below(16)] as char).collect()
    }
}

/// Hold made-up text to the form a document gives it.
fn held<T: TryFrom<String, Error = String>>(text: impl Into<String>) -> Result<T> {
    T::try_from(text.into()).map_err(Error::History)
}

/// Write a history of `shape` into `directory`, the same for one `seed` but for its
/// ids and for ending now.
pub fn generate(directory: &Path, shape: Shape, seed: u64) -> Result<()> {
    let mut seeded = Seeded::new(seed);
    let history = History::open(directory)?;
    let rules = (0..shape.rules)
        .map(|n| rule(n, &mut seeded))
        .collect::<Result<Vec<_>>>()?;
    let now = SystemTime::now();
    let step = Duration::from_secs(shape.days * 24 * 60 * 60) / shape.runs.max(1) as u32;
    for n in 0..shape.runs {
        let repository = n % shape.repositories;
        // Each repository's own share of the rules, the busiest among them for as
        // many runs as asked, spread evenly.
        let busy = n * shape.busiest / shape.runs != (n + 1) * shape.busiest / shape.runs;
        let first = 1 + repository * (shape.rules - 1) / shape.repositories;
        let own = usize::from(busy);
        let judged: Vec<&RuleDefinition> = (0..own)
            .map(|_| 0)
            .chain((0..shape.outcomes - own).map(|i| 1 + (first - 1 + i) % (shape.rules - 1)))
            .map(|i| &rules[i])
            .collect();
        let at = now - step * (shape.runs - n) as u32;
        let recording = run(repository, &judged, at, &mut seeded)?;
        history.record(&recording, PatchRetention::Kept, MaxRuns::Unlimited)?;
    }
    Ok(())
}

fn rule(n: usize, seeded: &mut Seeded) -> Result<RuleDefinition> {
    let repository = held(format!("github.com/example/rules-{}", n % 8))?;
    let path = held(format!("rules/{}.yml", n % 3))?;
    let source = Source {
        id: hosted_source(&repository, &path)
            .ok_or_else(|| Error::History("a made-up source has no id".into()))?,
        kind: SourceKind::Plugin,
        repository: Some(repository),
        path: Some(path),
        r#ref: Some(held("v1.2.0")?),
        version: Some(held("1.2.0")?),
        pin: Some(held("1")?),
        url: None,
    };
    let name = format!("rule_{n}");
    let description = format!("true when {}; false otherwise.", seeded.words(80));
    let relevance = Relevance::Always(true);
    Ok(RuleDefinition {
        id: rule_id(&source.id, &name)
            .ok_or_else(|| Error::History("a made-up rule has no id".into()))?,
        name: RuleName(name),
        digest: wording_digest(&description, &relevance),
        description,
        agent: AgentName("default".into()),
        judges: 1,
        files: RuleFiles {
            include: vec![held("src/**")?],
            exclude: Vec::new(),
        },
        relevance,
        rationale: true.into(),
        require_line_attribution: true.into(),
        source,
        line: Some(4 + n as u64),
        url: None,
        overrides: Vec::new(),
        metadata: None,
    })
}

fn run(
    repository: usize,
    judged: &[&RuleDefinition],
    at: SystemTime,
    seeded: &mut Seeded,
) -> Result<Recording> {
    let mut outcomes = Vec::with_capacity(judged.len());
    let mut tallied = Vec::with_capacity(judged.len());
    for rule in judged {
        // About one judgment in ten fails, and a few rules are not judged.
        let outcome = match seeded.below(20) {
            0 | 1 => Outcome::Fail,
            2 => Outcome::NotRelevant,
            3 => Outcome::Skipped,
            _ => Outcome::Pass,
        };
        let rationale = (outcome != Outcome::Skipped).then(|| seeded.words(30));
        let line = 1 + seeded.below(400) as u64;
        let message = seeded.words(12);
        let failed = outcome == Outcome::Fail;
        tallied.push(verdict::RuleOutcome {
            name: rule.name.0.clone(),
            rationale: rationale.clone(),
            outcome: match outcome {
                Outcome::Fail => verdict::Outcome::Fail,
                Outcome::NotRelevant => verdict::Outcome::NotRelevant,
                Outcome::Skipped => verdict::Outcome::Skipped,
                _ => verdict::Outcome::Pass,
            },
            votes_total: 1,
            votes_hold: u32::from(!failed),
            judges: Vec::new(),
            violations: failed
                .then(|| verdict::Violation {
                    file: Some("src/lib.rs".into()),
                    line: Some(line),
                    end_line: None,
                    message: Some(message.clone()),
                })
                .into_iter()
                .collect(),
        });
        outcomes.push(RuleOutcome {
            rule_id: rule.id.clone(),
            outcome,
            rationale,
            votes: (outcome != Outcome::Skipped).then_some(Votes {
                total: 1,
                hold: u32::from(!failed),
            }),
            judges: Vec::new(),
            violations: match failed {
                true => vec![Violation {
                    file: Some(held("src/lib.rs")?),
                    line: Some(line),
                    end_line: None,
                    message: Some(message),
                }],
                false => Vec::new(),
            },
            skip_reason: None,
            conversations: vec![0],
        });
    }
    let mut sources: Vec<Source> = Vec::new();
    for rule in judged {
        if !sources.iter().any(|s| s.id == rule.source.id) {
            sources.push(rule.source.clone());
        }
    }
    let commit = seeded.commit();
    let changed = seeded.words(12);
    let conversation = Conversation {
        rules: judged.iter().map(|rule| rule.id.clone()).collect(),
        harness: Some(held("claude-code")?),
        model: Some(held("example-model")?),
        session: Some(held(format!("judge-{commit}"))?),
        project: Some(held(format!("/srv/example/project-{repository}"))?),
        history_dir: Some(held("/srv/example/sessions")?),
        history_ids: vec![held(seeded.commit())?],
        state: ConversationState::Recorded,
    };
    Ok(Recording {
        at,
        command: held("lint")?,
        directory: format!("/srv/example/project-{repository}").into(),
        exit_code: 1,
        config_files: vec![SourceKey::local(Path::new("/srv/example/llmlint.yml"))],
        labels: Default::default(),
        harness_labels: Default::default(),
        report: Report::new(tallied, Vec::new()),
        rule_set: RuleSet {
            schema_version: SchemaVersion,
            repository: Some(held(format!("github.com/example/project-{repository}"))?),
            sources,
            agents: vec![Agent {
                name: AgentName("default".into()),
                framing: String::new(),
            }],
            rules: judged.iter().map(|rule| (*rule).clone()).collect(),
        },
        position: Some(Position {
            directory: None,
            commit: Some(held(&*commit)?),
            held: Some(held(&*commit)?),
        }),
        diff: Some(JudgedDiff {
            base: Some(held(seeded.commit())?),
            head: Some(held(commit)?),
            files: vec![(
                held("src/lib.rs")?,
                format!(
                    "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n\
                     @@ -1,0 +2 @@\n+// {changed}\n"
                ),
            )],
        }),
        outcomes,
        conversations: vec![conversation],
    })
}

#[cfg(test)]
mod tests {
    use llmlint::history::query::{Page, RuleQuery, RulesQuery, RunsQuery};

    use super::*;

    #[test]
    fn a_history_has_the_shape_asked_for_and_is_the_same_for_one_seed() {
        let shape = Shape {
            runs: 60,
            repositories: 6,
            rules: 40,
            outcomes: 8,
            busiest: 30,
            days: 89,
        };
        let all = || Page {
            cursor: None,
            limit: std::num::NonZeroUsize::new(1_000),
        };
        let made = |seed: u64| {
            let directory = tempfile::tempdir().unwrap();
            generate(directory.path(), shape, seed).unwrap();
            let history = History::open(directory.path()).unwrap();
            let runs = history.runs(&RunsQuery {
                page: all(),
                ..RunsQuery::default()
            });
            let runs = runs.unwrap().document;
            assert_eq!(runs.total, 60, "every run is in the default 90 days");
            for run in &runs.rows {
                let counts = &run.counts;
                let judged = counts.pass + counts.fail + counts.not_relevant + counts.skipped;
                assert_eq!(judged, 8);
            }
            let overview = history.overview(&Default::default()).unwrap();
            assert_eq!(overview.repositories.len(), 6);
            assert_eq!(overview.totals.rules, 40);
            let rules = history.rules(&RulesQuery {
                page: all(),
                ..RulesQuery::default()
            });
            assert_eq!(rules.unwrap().document.total, 40);
            let busiest = history.rule(&RuleQuery {
                rule: BUSIEST_RULE.parse().unwrap(),
                filters: Default::default(),
                sort: Default::default(),
                page: all(),
            });
            let busiest = busiest.unwrap().document;
            assert_eq!(busiest.total, 30);
            busiest
                .evaluations
                .into_iter()
                .map(|e| (e.repository, e.outcome, e.rationale))
                .collect::<Vec<_>>()
        };
        assert!(made(1) == made(1));
        assert!(made(1) != made(2));
    }
}
