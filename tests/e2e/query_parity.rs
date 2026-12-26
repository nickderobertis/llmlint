//! Every question, asked on the command line and through the Rust SDK: one answer,
//! which its schema takes, over a history whose every evaluation is known.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); every journey runs the real llmlint, and calls the real library, over a real history directory

use std::path::Path;

use llmlint::history::documents::{schema, DocumentName, Outcome, PruneMode, SessionId, Url};
use llmlint::history::links::{LinkRequest, LinkResolver, LinksUnavailable, NoLinks};
use llmlint::history::query::{
    EvaluationSort, Filters, Page, PruneQuery, PruneRuns, RuleQuery, RuleSort, RulesQuery,
    RunSelector, RunSort, RunsQuery,
};
use llmlint::history::History;
use llmlint::io::transcripts::Oneharness;
use serde::Serialize;
use serde_json::json;

use super::history_support::*;
use super::*;

const RULE_ID: &str = "github.com/acme/shared-rules/rules/shared.yml#errors_say";
const REPOSITORIES: [&str; 3] = [
    "github.com/acme/shop",
    "github.com/acme/billing",
    "github.com/acme/docs",
];
const OUTCOMES: [Outcome; 6] = [
    Outcome::Pass,
    Outcome::Fail,
    Outcome::NotRelevant,
    Outcome::Skipped,
    Outcome::Ignored,
    Outcome::Errored,
];
/// Runs within the last 90 days, one every twelve hours, and older ones.
const RECENT: u32 = 130;
const OLD: u32 = 25;

/// What a seeded evaluation is known to be, by its run.
struct Known {
    run: String,
    outcome: Value,
    /// The one file its diff changed, which no other's did.
    file: String,
}

/// The seeded evaluations, newest first.
fn known(directory: &Path) -> Vec<Known> {
    let mut known: Vec<Known> = (0..RECENT + OLD)
        .map(|n| {
            let age = match n.checked_sub(RECENT) {
                None => DAY / 2 * n + DAY / 24,
                Some(old) => DAY * (95 + old),
            };
            let outcome = OUTCOMES[n as usize % OUTCOMES.len()];
            let label = format!("nth={n}");
            let run = seed(
                directory,
                &Seed {
                    age,
                    repository: REPOSITORIES[n as usize % REPOSITORIES.len()],
                    wording: if n % 2 == 0 { RULE } else { "It holds." },
                    outcome,
                    labels: &[&label],
                },
            );
            Known {
                run,
                outcome: json!(outcome),
                file: format!("src/{}.rs", age.as_secs()),
            }
        })
        .collect();
    known.sort_by(|a, b| b.run.cmp(&a.run));
    known
}

fn sdk(machine: &Machine) -> History {
    let mock = mock_path().display().to_string();
    History::open(machine.history())
        .unwrap()
        .with_conversations(Oneharness::new(Some(&mock)))
        // This process has its user's home, whose config is not this machine's.
        .with_discovery(Vec::new())
}

/// Hold `document` to its schema.
fn valid(name: DocumentName, document: &Value) {
    if let Err(e) = jsonschema::validate(&schema(name), document) {
        panic!("{}: {e} at {}", name.as_str(), e.instance_path());
    }
}

/// Follow a rule's pages from `first` on, `ask` giving the page after a cursor.
fn follow(mut ask: impl FnMut(Option<&str>) -> Value) -> Vec<Value> {
    let mut evaluations = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = ask(cursor.as_deref());
        valid(DocumentName::HistoryRule, &page);
        evaluations.extend(page["evaluations"].as_array().unwrap().iter().cloned());
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_string()),
            None => {
                assert_eq!(page["total"], evaluations.len());
                return evaluations;
            }
        }
    }
}

fn check(evaluations: &[Value], expected: &[&Known]) {
    let runs: Vec<&str> = evaluations
        .iter()
        .map(|e| e["run"].as_str().unwrap())
        .collect();
    let known: Vec<&str> = expected.iter().map(|k| k.run.as_str()).collect();
    assert_eq!(runs, known);
    for (evaluation, known) in evaluations.iter().zip(expected) {
        assert_eq!(evaluation["outcome"], known.outcome, "{evaluation:#}");
        assert_eq!(evaluation["diff"]["files"][0]["path"], known.file.as_str());
        let stamp: String = evaluation["timestamp"]
            .as_str()
            .unwrap()
            .chars()
            .filter(|c| !matches!(c, '-' | ':'))
            .collect();
        assert!(known.run.starts_with(&stamp), "{evaluation:#}");
    }
}

#[test]
fn a_cursor_followed_gives_every_evaluation_once() {
    let machine = Machine::new();
    let known = known(&machine.history());
    let (recent, old) = known.split_at(RECENT as usize);
    let recent: Vec<&Known> = recent.iter().collect();
    let every: Vec<&Known> = known.iter().collect();
    let history = sdk(&machine);

    let cli = |extra: &[&str]| {
        follow(|cursor| {
            let mut args = vec!["history", "rule", RULE_ID];
            args.extend(extra);
            args.extend(cursor.iter().flat_map(|c| ["--cursor", *c]));
            machine.ask(&args)
        })
    };
    let library = |filters: Filters, limit: Option<usize>| {
        follow(|cursor| {
            let query = RuleQuery {
                rule: RULE_ID.parse().unwrap(),
                filters: filters.clone(),
                sort: EvaluationSort::Newest,
                page: Page {
                    cursor: cursor.map(|c| c.to_string().try_into().unwrap()),
                    limit: limit.map(|n| n.try_into().unwrap()),
                },
            };
            json!(history.rule(&query).unwrap().document)
        })
    };

    // The default window and page: 100, then the other 30.
    let first = machine.ask(&["history", "rule", RULE_ID]);
    assert_eq!(first["evaluations"].as_array().unwrap().len(), 100);
    assert_eq!(first["total"], RECENT);
    let count = |outcome: Outcome| {
        let of = recent.iter().filter(|k| k.outcome == json!(outcome));
        of.count()
    };
    for outcome in OUTCOMES {
        let name = json!(outcome);
        assert_eq!(first["counts"][name.as_str().unwrap()], count(outcome));
    }
    check(&cli(&[]), &recent);
    check(&library(Filters::default(), None), &recent);

    // Dates reach the older ones, and a page of another size loses none.
    let since = Filters {
        since: Some("2000-01-01".parse().unwrap()),
        ..Filters::default()
    };
    check(&cli(&["--since", "2000-01-01", "--limit", "7"]), &every);
    check(&library(since, Some(7)), &every);
    let until = &old[0].run[..8];
    let until = format!("{}-{}-{}", &until[..4], &until[4..6], &until[6..]);
    check(&cli(&["--until", &until]), &old.iter().collect::<Vec<_>>());

    // Oldest first is the same evaluations the other way round.
    let mut oldest = cli(&["--sort", "oldest", "--limit", "60"]);
    oldest.reverse();
    check(&oldest, &recent);

    // Runs arriving while a person reads neither repeat a row nor hide one.
    let page = machine.ask(&["history", "runs", "--limit", "50"]);
    let newer = Seed {
        age: std::time::Duration::ZERO,
        repository: REPOSITORIES[0],
        wording: RULE,
        outcome: Outcome::Pass,
        labels: &[],
    };
    seed(&machine.history(), &newer);
    let cursor = page["next_cursor"].as_str().unwrap();
    let rest = machine.runs(&["--cursor", cursor, "--limit", "500"]);
    let seen: Vec<String> = ids(&page["rows"]).into_iter().chain(rest).collect();
    let expected: Vec<&str> = recent.iter().map(|k| k.run.as_str()).collect();
    assert_eq!(seen, expected);

    let refused = machine.refusal(&["history", "runs", "--cursor", "made-up"]);
    assert!(refused.contains("made-up"), "{refused}");
}

/// A moment is compared by time, however finely it is given: a run at `10Z` is
/// before `10.5Z` and at `10.0Z`.
#[test]
fn a_moment_bounds_an_answer_to_the_fraction_of_a_second() {
    let machine = Machine::new();
    let known = known(&machine.history());
    let every: Vec<&Known> = known.iter().collect();
    let history = sdk(&machine);
    let nth = 40;
    let rows = machine.ask(&["history", "runs", "--since", "2000-01-01"]);
    assert_eq!(rows["rows"][nth]["id"], known[nth].run.as_str());
    let at = rows["rows"][nth]["timestamp"].as_str().unwrap();
    let second = at.trim_end_matches('Z');
    let (same, after) = (format!("{second}.0Z"), format!("{second}.5Z"));

    for (flag, moment, expected) in [
        ("--until", at, &every[nth..]),
        ("--until", &same, &every[nth..]),
        ("--until", &after, &every[nth..]),
        ("--since", at, &every[..=nth]),
        ("--since", &same, &every[..=nth]),
        ("--since", &after, &every[..nth]),
    ] {
        // Pages smaller than the answer, so that the cursor carries the moment too.
        let asked = follow(|cursor| {
            let mut args = vec!["history", "rule", RULE_ID, flag, moment, "--limit", "30"];
            args.extend(cursor.iter().flat_map(|c| ["--cursor", *c]));
            machine.ask(&args)
        });
        check(&asked, expected);
        let bound = Some(moment.parse().unwrap());
        let filters = match flag {
            "--since" => Filters {
                since: bound,
                ..Filters::default()
            },
            _ => Filters {
                until: bound,
                ..Filters::default()
            },
        };
        let answered = follow(|cursor| {
            let query = RuleQuery {
                rule: RULE_ID.parse().unwrap(),
                filters: filters.clone(),
                sort: EvaluationSort::Newest,
                page: Page {
                    cursor: cursor.map(|c| c.to_string().try_into().unwrap()),
                    limit: Some(30.try_into().unwrap()),
                },
            };
            json!(history.rule(&query).unwrap().document)
        });
        assert_eq!(answered, asked, "{flag} {moment}");
    }

    // A prune removes what is before its moment, and what is at it stays.
    for (moment, older) in [(at, nth + 1), (&same, nth + 1), (&after, nth)] {
        let would = machine.ask(&["history", "prune", "--before", moment]);
        assert_eq!(would["runs"], every.len() - older, "{moment}");
    }

    let refused = machine.refusal(&["history", "runs", "--until", &format!("{second}.Z")]);
    assert!(refused.contains("is no date"), "{refused}");
}

/// The history one of everything is asked of: the known runs, and a real one whose
/// conversation is recorded. Returns that run's id and session.
fn asked_of(machine: &Machine) -> (String, String) {
    known(&machine.history());
    let shop = machine.repository(
        "shop",
        "https://github.com/acme/shop",
        &[
            (
                "llmlint.yml",
                &format!(
                    "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
                     - {{ name: money_is_exact, description: \"{RULE}\" }}\n"
                ),
            ),
            ("src/a.rs", "fn a() {}\n"),
        ],
    );
    shop.write("src/a.rs", "fn b() {}\n");
    let failing = json!({"money_is_exact": {"holds": false, "rationale": "It is a FLOAT."}});
    let mut lint = shop.command(&["--diff"], failing);
    lint.env("LLMLINT_MOCK_HISTORY", machine.p.path().join("sessions"));
    let run = recorded(lint);
    let document = machine.ask(&["history", "run", &run]);
    let session = document["conversations"][0]["session"].as_str().unwrap();
    (run, session.to_string())
}

fn selector(run: &str) -> RunSelector {
    run.parse().unwrap()
}

/// Both answers to one question, which must be one document its schema takes.
fn same(machine: &Machine, name: DocumentName, args: &[&str], document: &impl Serialize) -> Value {
    let printed = machine.ask(args);
    valid(name, &printed);
    assert_eq!(printed, json!(document), "{args:?}");
    printed
}

#[test]
fn every_question_and_filter_has_one_answer() {
    let machine = Machine::new();
    let (run, session) = asked_of(&machine);
    let history = sdk(&machine);
    let shop = machine.p.path().join("shop");

    // With dates given, a cursor holds nothing of when it was asked for.
    let since = || Filters {
        since: Some("2000-01-01".parse().unwrap()),
        ..Filters::default()
    };
    let dated = ["--since", "2000-01-01"];
    let label = |text: &str| llmlint::domain::labels::parse_entry(text, "--label").unwrap();
    let source = "github.com/acme/shared-rules/rules/shared.yml";
    let filters: Vec<(Vec<&str>, Filters)> = vec![
        (vec![], since()),
        (
            vec!["--repository", REPOSITORIES[1]],
            Filters {
                repositories: vec![REPOSITORIES[1].to_string().try_into().unwrap()],
                ..since()
            },
        ),
        (
            vec!["--source", source],
            Filters {
                sources: vec![source.to_string().try_into().unwrap()],
                ..since()
            },
        ),
        (
            vec!["--rule", "money_is_exact"],
            Filters {
                rules: vec!["money_is_exact".parse().unwrap()],
                ..since()
            },
        ),
        (
            vec!["--outcome", "fail", "--outcome", "errored"],
            Filters {
                outcomes: vec![Outcome::Fail, Outcome::Errored],
                ..since()
            },
        ),
        (
            vec!["--label", "nth=7"],
            Filters {
                labels: vec![label("nth=7")],
                ..since()
            },
        ),
        (
            vec!["--session", &session],
            Filters {
                session: Some(SessionId::try_from(session.clone()).unwrap()),
                ..since()
            },
        ),
        (
            vec!["--search", "MONEY_is"],
            Filters {
                search: Some("MONEY_is".into()),
                ..since()
            },
        ),
        (
            vec!["--until", "2000-01-02"],
            Filters {
                until: Some("2000-01-02".parse().unwrap()),
                ..since()
            },
        ),
    ];
    let mut totals = Vec::new();
    for (flags, filters) in &filters {
        let args = |question: &[&'static str], more: &[&'static str]| -> Vec<String> {
            let all = question.iter().chain(&dated).chain(flags).chain(more);
            all.map(|s| s.to_string()).collect()
        };
        let ask = |name, args: Vec<String>, document: &Value| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            same(&machine, name, &args, document)
        };
        let overview = json!(history.overview(filters).unwrap());
        ask(
            DocumentName::HistoryOverview,
            args(&["history", "overview"], &[]),
            &overview,
        );
        for (flag, sort) in [
            ("newest", RunSort::Newest),
            ("oldest", RunSort::Oldest),
            ("failed", RunSort::Failed),
        ] {
            let query = RunsQuery {
                filters: filters.clone(),
                sort,
                page: Page {
                    cursor: None,
                    limit: Some(5.try_into().unwrap()),
                },
            };
            let document = json!(history.runs(&query).unwrap().document);
            let args = args(&["history", "runs"], &["--sort", flag, "--limit", "5"]);
            let list = ask(DocumentName::HistoryList, args, &document);
            if sort == RunSort::Newest {
                totals.push(list["total"].as_u64().unwrap());
            }
        }
        for (flag, sort) in [
            ("newest", RuleSort::Newest),
            ("name", RuleSort::Name),
            ("failed", RuleSort::Failed),
            ("evaluated", RuleSort::Evaluated),
        ] {
            let query = RulesQuery {
                filters: filters.clone(),
                sort,
                page: Page::default(),
            };
            let document = json!(history.rules(&query).unwrap().document);
            let args = args(&["history", "rules"], &["--sort", flag]);
            ask(DocumentName::HistoryRules, args, &document);
        }
        if filters.sources.is_empty() && filters.rules.is_empty() {
            let query = RuleQuery {
                rule: "errors_say".parse().unwrap(),
                filters: filters.clone(),
                sort: EvaluationSort::Newest,
                page: Page::default(),
            };
            let document = json!(history.rule(&query).unwrap().document);
            let args = args(&["history", "rule", "errors_say"], &[]);
            ask(DocumentName::HistoryRule, args, &document);
        }
    }
    let all = u64::from(RECENT + OLD);
    // In the order above; 155 seeded runs, a sixth of them failed and a sixth
    // errored, and the one real run, which failed.
    assert_eq!(totals, [all + 1, 52, all, 1, 26 + 25 + 1, 1, 1, 1, 0]);

    let document = history.rule_set(&shop, &[]).unwrap().document;
    let mut command = machine.llmlint(&shop);
    let out = command
        .args(["rules", "--all", "--format", "json"])
        .output()
        .unwrap();
    let printed: Value = serde_json::from_slice(&out.stdout).unwrap();
    valid(DocumentName::RuleSet, &printed);
    assert_eq!(printed, json!(document));

    let whole = history.run(&selector(&run)).unwrap().document;
    same(
        &machine,
        DocumentName::HistoryRun,
        &["history", "run", &run],
        &whole,
    );
    same(
        &machine,
        DocumentName::HistoryRun,
        &["history", "run", "latest"],
        &whole,
    );
    let diff = history.diff(&selector(&run)).unwrap().document;
    same(
        &machine,
        DocumentName::HistoryDiff,
        &["history", "diff", &run],
        &diff,
    );
    let conversation = history.conversation(&selector(&run), 0).unwrap();
    let asked = ["history", "conversation", &run, "0"];
    let printed = same(
        &machine,
        DocumentName::HistoryConversation,
        &asked,
        &conversation,
    );
    assert_eq!(
        printed["records"].as_array().unwrap().len(),
        1,
        "{printed:#}"
    );
    let usage = history.usage().unwrap();
    same(
        &machine,
        DocumentName::HistoryUsage,
        &["history", "usage"],
        &usage,
    );
    let query = PruneQuery {
        runs: PruneRuns::KeepNewest(3),
        repository: None,
        mode: PruneMode::Counted,
    };
    let counted = history.prune(&query).unwrap();
    let asked = ["history", "prune", "--keep", "3"];
    let printed = same(&machine, DocumentName::HistoryPrune, &asked, &counted);
    assert_eq!(printed["runs"], RECENT + OLD + 1 - 9);

    // And a question that cannot be answered is one refusal.
    for (args, refusal) in [
        (
            vec!["history", "run", "none"],
            history.run(&selector("none")).unwrap_err(),
        ),
        (
            vec!["history", "conversation", &run, "9"],
            history.conversation(&selector(&run), 9).unwrap_err(),
        ),
    ] {
        assert!(
            machine.refusal(&args).contains(&refusal.to_string()),
            "{args:?}"
        );
    }
}

#[test]
fn the_lists_say_for_a_person_what_their_documents_hold() {
    let machine = Machine::new();
    for list in ["overview", "runs"] {
        assert_eq!(machine.text(&["history", list]), "No runs match.\n");
    }
    assert_eq!(machine.text(&["history", "rules"]), "No rules match.\n");
    let (run, _) = asked_of(&machine);
    let line = |text: &str, start: &str| {
        let found = text
            .lines()
            .find(|line| line.trim_start().starts_with(start));
        let found = found.unwrap_or_else(|| panic!("no {start:?} in:\n{text}"));
        found
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>()
    };

    // 131 runs within the 90 days: 45 of them the shop's, the real one included.
    let overview = machine.text(&["history", "overview"]);
    assert_eq!(line(&overview, REPOSITORIES[0])[1..3], ["45", "2"]);
    assert_eq!(line(&overview, "131 runs")[2..4], ["2", "rules"]);

    let runs = machine.text(&["history", "runs", "--limit", "2"]);
    let real = runs.lines().find(|line| line.contains(&run)).unwrap();
    assert!(real.contains(REPOSITORIES[0]), "{runs}");
    assert!(real.contains("..working tree  1 of 1 failed"), "{runs}");
    assert!(runs.contains("2 of 131 shown. More: --limit 131"), "{runs}");

    let rules = machine.text(&["history", "rules"]);
    let source = "github.com/acme/shared-rules/rules/shared.yml";
    assert!(
        rules.contains(&format!("{source}  version 1.2 (asked for @1)")),
        "{rules}"
    );
    let seeded = line(&rules, "errors_say");
    assert_eq!(
        seeded[1..],
        ["22", "of", "44", "failed", "130", "evaluations"]
            .into_iter()
            .chain([seeded[7].as_str(), &seeded[8], &seeded[9]])
            .collect::<Vec<_>>()
    );
    // The latest 20 outcomes, oldest first: the seeds go through all six in turn.
    assert_eq!(seeded[7], "F.!i-oF.!i-oF.!i-oF.");
    assert_eq!(
        line(&rules, "money_is_exact")[5..8],
        ["1", "evaluation", "F"]
    );
    for sort in ["newest", "name", "failed", "evaluated"] {
        let names = |rules: &Value| -> Vec<String> {
            let rows = rules["rows"].as_array().unwrap().iter();
            rows.map(|row| row["definition"]["name"].as_str().unwrap().to_string())
                .collect()
        };
        let list = ["history", "rules", "--sort", sort];
        let whole = machine.ask(&list);
        let mut page = machine.ask(&[&list[..], &["--limit", "1"]].concat());
        let mut paged = names(&page);
        while let Some(next) = page["next_cursor"].as_str().map(String::from) {
            page = machine.ask(&[&list[..], &["--limit", "1", "--cursor", &next]].concat());
            assert_eq!(page["total"], 2);
            paged.extend(names(&page));
        }
        assert_eq!(paged, names(&whole), "{sort}");
    }
    let page = machine.text(&["history", "rules", "--limit", "1"]);
    assert!(page.contains("1 of 2 shown"), "{page}");
}

#[test]
fn a_conversation_nothing_can_read_is_an_answer_that_says_so() {
    let machine = Machine::new();
    let (run, _) = asked_of(&machine);
    for (format, said) in [
        ("json", "\"unavailable\": \"unreadable\""),
        ("human", "unreadable"),
    ] {
        let mut command = machine.llmlint(machine.p.path());
        command.env("LLMLINT_ONEHARNESS_BIN", "/nonexistent/oneharness");
        command.args(["history", "conversation", &run, "0", "--format", format]);
        let out = command.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains(said),
            "{out:?}"
        );
        let warned = String::from_utf8_lossy(&out.stderr);
        assert!(
            warned.contains("could not run /nonexistent/oneharness"),
            "{warned}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_transcript_that_is_none_is_unreadable() {
    use std::os::unix::fs::PermissionsExt;
    let machine = Machine::new();
    let (run, _) = asked_of(&machine);
    let oneharness = machine.p.path().join("oneharness");
    for printed in ["[]", "no transcript", "{}", "[{}, null]", "[42]"] {
        fs::write(&oneharness, format!("#!/bin/sh\necho '{printed}'\n")).unwrap();
        fs::set_permissions(&oneharness, fs::Permissions::from_mode(0o755)).unwrap();
        for format in ["json", "human"] {
            let mut command = machine.llmlint(machine.p.path());
            command.env("LLMLINT_ONEHARNESS_BIN", &oneharness);
            command.args(["history", "conversation", &run, "0", "--format", format]);
            let out = command.output().unwrap();
            assert!(out.status.success(), "{out:?}");
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(said.contains("unreadable"), "{printed} {format}: {said}");
        }
    }
}

/// A resolver that loses an address.
struct Short;

impl LinkResolver for Short {
    fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
        Ok(vec![None; requests.len() - 1])
    }
}

#[test]
fn a_resolver_that_answers_short_leaves_the_whole_answer_without_links() {
    let machine = Machine::new();
    let (run, _) = asked_of(&machine);
    let answer = |history: History| history.run(&selector(&run)).unwrap();
    let short = answer(sdk(&machine).with_links(Short));
    let none = answer(sdk(&machine).with_links(NoLinks));
    assert_eq!(short.document, none.document);
    assert_eq!(none.links_unavailable, None);
    let why = short.links_unavailable.unwrap().to_string();
    assert!(why.contains("came back"), "{why}");
}

#[test]
fn a_search_reads_what_judges_said() {
    let machine = Machine::new();
    let (run, _) = asked_of(&machine);
    let found = |text: &str| {
        let args = ["history", "rule", "money_is_exact", "--search", text];
        machine.ask(&args)["total"].clone()
    };
    assert_eq!(found("a float"), 1);
    assert_eq!(found(&run), 1);
    assert_eq!(found("integer"), 0);
}
