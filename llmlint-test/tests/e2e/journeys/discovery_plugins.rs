//! Discovery plugins, driven as a person registers and asks them: the committed test
//! plugin (`llmlint-test/tests/discovery-plugin/`) beside this machine's suite runs.

// llmlint: ignore-file[e2e_not_mocked] the test plugin is a real program behind the real contract, as anybody's would be, and the stand-in oneharness doubles the suite's one external boundary (AGENTS.md); llmlint-test, its library, llmlint and the history are real

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use llmlint_test::documents::DiscoveredBy;
use llmlint_test::history::query::{
    CaseOfSuite, CaseQuery, CasesQuery, ConversationQuery, Dates, DiscoveredByQuery,
    EvaluationsQuery, Page, PruneQuery, PruneSuites, RunQuery, SuitesQuery,
};
use llmlint_test::history::{DiscoveryPlugin, History, Limits};
use llmlint_test::{Request, Response};
use serde_json::{json, Value};

use super::history::{ask, id, kept_in, read, refused, shop, suite, texts, two_cases};
use crate::support::*;

const PLUGIN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../discovery-plugin/plugin.mjs"
);
const DOCUMENTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../discovery-plugin/documents");

/// What the test plugin has: a suite run whose case never reached llmlint, and one of
/// the journeys' own shop with a lint run, whose judge also failed `docs_hold`, of which
/// no case expects anything.
const UNREACHED: &str = "20260602T093000Z-0a1b2c3d-00112233445566778899aabb";
const LINTED: &str = "20260605T140000Z-0b1c2d3e-ffeeddccbbaa998877665544";
const SMALL: &str = "github.com/acme/shop/llmlint.yml#small";
const DOCS_HOLD: &str = "github.com/acme/shop/rules/shared.yml#docs_hold";

/// What it writes to standard error, and beside an error's kind, when it misbehaves.
const SPILLED: &str = "spilled-credential-5d0c1a52";

/// Dates that reach its suite runs, whenever this is run.
const SINCE: &str = "2000-01-01";

const THEIRS: &str = "other-machine";

/// Every question that lists or counts, and gives a plugin's as well.
const QUESTIONS: [&[&str]; 4] = [
    &["suites", "--since", SINCE],
    &["cases"],
    &["case", "split", "--since", SINCE],
    &["evaluations", "--rule", SMALL, "--since", SINCE],
];

/// A program there is nowhere.
const NO_PROGRAM: &str = if cfg!(windows) {
    r"C:\srv\no-such-program.exe"
} else {
    "/srv/no-such-program"
};

/// The program behind the name `bun`, which a version manager's shim would look for
/// again under the home a journey gives it.
fn bun() -> &'static str {
    static BUN: OnceLock<String> = OnceLock::new();
    BUN.get_or_init(|| {
        let out = Command::new("bun")
            .args(["-e", "console.log(process.execPath)"])
            .output()
            .expect("the test plugin runs on bun, which .tool-versions pins");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    })
}

/// An entry registering the test plugin over `folder`, told `options`.
fn over(folder: &Path, name: &str, options: &[&str]) -> Value {
    let folder = folder.display().to_string();
    let command = [&[bun(), PLUGIN, &folder], options].concat();
    json!({"name": name, "command": command})
}

fn plugin(name: &str, options: &[&str]) -> Value {
    over(Path::new(DOCUMENTS), name, options)
}

fn user_level_file(s: &Sandbox) -> PathBuf {
    s.base().join("home/.llmlint-test.yaml")
}

/// Register `entries` in the user-level file.
fn register(s: &Sandbox, entries: &[Value]) {
    // JSON is YAML too.
    let settings = json!({"history": {"discovery": entries}}).to_string();
    fs::write(user_level_file(s), settings).unwrap();
}

/// The shop with one suite run of its own, and that suite run's id.
fn shop_with_a_suite_run() -> (Sandbox, String) {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let own = id(&suite(&s, &[]));
    (s, own)
}

/// What the plugin noted of each time it was started, by `--log`.
fn log(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    // A line still being written is not noted yet.
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The requests in a [`log`].
fn requests(path: &Path) -> Vec<Value> {
    let lines = log(path).into_iter();
    lines.filter_map(|l| l.get("request").cloned()).collect()
}

fn state<'a>(document: &'a Value, name: &str) -> &'a Value {
    let mut discovery = document["discovery"].as_array().unwrap().iter();
    discovery
        .find(|one| one["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in {document:#}"))
}

fn sources(document: &Value) -> Vec<String> {
    texts(document["discovery"].as_array().unwrap(), "name")
}

fn listed(document: &Value, list: &str, member: &str) -> Vec<String> {
    texts(document[list].as_array().unwrap(), member)
}

/// `document` without where the plugins stand.
fn told(mut document: Value) -> Value {
    document.as_object_mut().unwrap().remove("discovery");
    document
}

/// Each listing answer.
fn answers(s: &Sandbox, more: &[&str]) -> Vec<Value> {
    let questions = QUESTIONS.iter();
    questions.map(|q| ask(s, &[q, more].concat())).collect()
}

fn all_told(s: &Sandbox) -> Vec<Value> {
    answers(s, &[]).into_iter().map(told).collect()
}

fn document(file: &str) -> Value {
    let path = Path::new(DOCUMENTS).join(file);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn only(name: Option<&str>) -> DiscoveredByQuery {
    DiscoveredByQuery {
        discovered_by: name.map(|name| DiscoveredBy::try_from(name.to_string()).unwrap()),
    }
}

/// What the library answers each of [`QUESTIONS`].
fn library_answers(history: &History, name: Option<&str>) -> Vec<Value> {
    let dates = Dates {
        since: Some(SINCE.parse().unwrap()),
        until: None,
    };
    let suites = SuitesQuery {
        only: only(name),
        dates: dates.clone(),
        ..SuitesQuery::default()
    };
    let cases = CasesQuery {
        only: only(name),
        ..CasesQuery::default()
    };
    let case = CaseQuery {
        name: "split".to_string().try_into().unwrap(),
        repository: None,
        ended: Default::default(),
        only: only(name),
        dates: dates.clone(),
        sort: Default::default(),
        page: Page::default(),
    };
    let evaluations = EvaluationsQuery {
        rule: SMALL.parse().unwrap(),
        repositories: Default::default(),
        ended: Default::default(),
        search: None,
        only: only(name),
        dates,
        sort: Default::default(),
        page: Page::default(),
    };
    vec![
        json!(history.suites(&suites).unwrap()),
        json!(history.cases(&cases).unwrap()),
        json!(history.case(&case).unwrap()),
        json!(history.evaluations(&evaluations).unwrap()),
    ]
}

fn typed(entries: &[Value]) -> Vec<DiscoveryPlugin> {
    let entries = entries.iter().cloned();
    entries
        .map(|e| serde_json::from_value(e).unwrap())
        .collect()
}

/// The three questions a plugin's program answers.
const PARTS: [(&str, &[&str]); 3] = [
    ("run", &["run", LINTED, "split"]),
    ("diff", &["diff", LINTED, "split"]),
    ("conversation", &["conversation", LINTED, "split", "0"]),
];

fn given(part: &str) -> Value {
    let index = if part == "conversation" { ".0" } else { "" };
    document(&format!("lint/{LINTED}.split.{part}{index}.json"))
}

/// Which source each suite run came through.
fn through(suites: &Value) -> BTreeMap<String, String> {
    let ids = listed(suites, "rows", "id");
    ids.into_iter()
        .zip(listed(suites, "rows", "discovered_by"))
        .collect()
}

#[test]
fn what_a_plugin_gives_is_in_every_list_and_names_its_source() {
    let (s, own) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);

    // Before it is asked, an answer is this machine's, and says so.
    let before = ask(&s, QUESTIONS[0]);
    assert_eq!(listed(&before, "rows", "id"), [own.as_str()]);
    assert_eq!(state(&before, THEIRS)["reason"], "not-yet-reached");
    let text = read(&s, &["suites"]);
    assert!(
        text.contains("not asked yet") && text.contains("--refresh"),
        "{text}"
    );

    let refresh = ask(&s, &["refresh"]);
    assert_eq!(sources(&refresh), ["local", THEIRS]);
    let other = state(&refresh, THEIRS);
    assert_eq!(
        (&other["state"], &other["more"]),
        (&json!("ok"), &json!(false))
    );
    assert!(other["last_reached"].is_string());

    let all = answers(&s, &[]);
    let [suites, cases, case, evaluations] = &all[..] else {
        panic!()
    };
    for answer in &all {
        assert_eq!(state(answer, THEIRS), other, "{answer:#}");
    }
    let through = through(suites);
    assert_eq!(listed(suites, "rows", "id"), [&own, LINTED, UNREACHED]);
    assert_eq!(
        listed(suites, "rows", "discovered_by"),
        ["local", THEIRS, THEIRS]
    );
    assert_eq!(suites["total"], 3);
    let mut names = listed(cases, "rows", "name");
    names.sort();
    assert_eq!(names, ["dead link", "lenient", "split"]);

    // One rule and one case both sides tested have one history, each run and each
    // evaluation leading to its source by its suite run.
    assert_eq!(listed(case, "runs", "suite"), [&own, LINTED]);
    assert_eq!(listed(case, "recent", "suite"), [LINTED, &own]);
    assert_eq!(evaluations["rule"]["id"], SMALL);
    assert_eq!(
        listed(evaluations, "evaluations", "suite"),
        [&own, &own, LINTED]
    );
    assert_eq!(evaluations["counts"]["fail"], 3);
    assert_eq!(through[LINTED], THEIRS);
    let by_rule = ask(&s, &["cases", "--rule", SMALL]);
    let mut names = listed(&by_rule, "rows", "name");
    names.sort();
    assert_eq!(names, ["lenient", "split"]);
    assert!(by_rule["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| { row["rules"][0]["id"] == SMALL }));

    // A rule no case expects anything of, whose wording only the plugin has.
    let docs = ask(
        &s,
        &["evaluations", "--rule", "docs_hold", "--since", SINCE],
    );
    assert_eq!(docs["rule"]["id"], DOCS_HOLD);
    assert_eq!(listed(&docs, "evaluations", "suite"), [LINTED]);
    assert_eq!(docs["versions"][0]["description"], "Docs hold.");
    let judged = document(&format!("judged/{LINTED}.json"));
    let rationale = &judged["evaluations"][1]["rationale"];
    assert_eq!(docs["evaluations"][0]["rationale"], *rationale);

    // Every file of its machine is under its name.
    let dead = ask(&s, &["case", "dead link", "--since", SINCE]);
    let links = "other-machine:/srv/example/notes/llmlint.yml#links_resolve";
    assert_eq!(dead["rules"][0]["id"], links);
    assert_eq!(dead["runs"][0]["expectations"][0]["rule"]["id"], links);
    let notes = ask(&s, &["cases", "--rule", links]);
    assert_eq!(listed(&notes, "rows", "name"), ["dead link"]);

    // Narrowed to one source, each list and count is that source's.
    let theirs = answers(&s, &["--discovered-by", THEIRS]);
    let ours = answers(&s, &["--discovered-by", "local"]);
    let totals = |answers: &[Value]| -> Vec<u64> {
        let totals = answers.iter().map(|answer| answer["total"].as_u64());
        totals.map(Option::unwrap).collect()
    };
    assert_eq!(totals(&all), [3, 3, 2, 3]);
    assert_eq!(totals(&theirs), [2, 2, 1, 1]);
    assert_eq!(totals(&ours), [1, 2, 1, 2]);
    assert_eq!(theirs[3]["counts"]["fail"], 1);
    assert_eq!(listed(&theirs[2], "runs", "suite"), [LINTED]);
    let unknown = refused(&s, &["suites", "--discovered-by", "elsewhere"]);
    assert!(unknown.contains("local, other-machine"), "{unknown}");
    let unknown = refused(&s, &["refresh", "--discovered-by", "elsewhere"]);
    assert!(unknown.contains("local, other-machine"), "{unknown}");
    let ours_alone = ask(&s, &["refresh", "--discovered-by", "local"]);
    assert_eq!(sources(&ours_alone), ["local"]);

    // A suite run reads back as given, but for whom it came through.
    let mut kept = document(&format!("suites/{LINTED}.json"));
    kept["discovered_by"] = json!(THEIRS);
    assert_eq!(ask(&s, &["suite", LINTED]), kept);
    let text = read(&s, &["suite", LINTED]);
    assert!(text.contains("discovered by: other-machine"), "{text}");
    for (part, question) in PARTS {
        assert_eq!(ask(&s, question), given(part), "{part}");
    }
    let text = read(&s, PARTS[2].1);
    assert!(
        text.contains("Judge the change against each rule."),
        "{text}"
    );
    assert!(text.contains(r#"-> {"small": {"holds": false}"#), "{text}");
    assert!(read(&s, PARTS[1].1).contains("+fn add_b() {}"));
    assert!(read(&s, PARTS[0].1).contains(DOCS_HOLD));
    let none = ask(&s, &["run", UNREACHED, "dead link"]);
    assert_eq!(none["unavailable"], "no-lint-run");
    let beyond = refused(&s, &["conversation", LINTED, "split", "4"]);
    assert!(beyond.contains("numbered from 0 to 0"), "{beyond}");

    // From Rust, the same.
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        assert_eq!(library_answers(&history, None), all);
        assert_eq!(library_answers(&history, Some(THEIRS)), theirs);
        assert_eq!(library_answers(&history, Some("local")), ours);
        assert_eq!(json!(history.discovery().unwrap()), refresh["discovery"]);
        assert_eq!(
            json!(history
                .suite(&LINTED.to_string().try_into().unwrap())
                .unwrap()),
            kept
        );
        let of = CaseOfSuite {
            suite: LINTED.to_string().try_into().unwrap(),
            case: "split".to_string().try_into().unwrap(),
        };
        let run = history.run(&RunQuery::Case(of.clone())).unwrap();
        assert_eq!(json!(run), given("run"));
        assert_eq!(json!(history.diff(&of).unwrap()), given("diff"));
        let query = ConversationQuery { of, index: 0 };
        let conversation = history.conversation(&query).unwrap();
        assert_eq!(json!(conversation), given("conversation"));
        let said = history.conversation_text(&query).unwrap().unwrap();
        assert!(text.contains(said.trim()), "{said}");
    });
}

/// The document a question's request gives, as the SDK's caller would write it.
fn by_request(s: &Sandbox, request: Value) -> Value {
    let request: Request = serde_json::from_value(request).unwrap();
    s.with_wired_env(&[], || match request.execute().unwrap() {
        Response::History(answer) => json!(answer),
        other => panic!("{other:?}"),
    })
}

/// Take every plugin out of the user-level file, and with them what they gave.
fn take_out_all(s: &Sandbox) {
    register(s, &[]);
    assert_eq!(ask(s, QUESTIONS[0])["total"], 1);
}

#[test]
fn a_refresh_asked_for_with_a_question_comes_before_its_answer() {
    let (s, _) = shop_with_a_suite_run();
    for question in QUESTIONS {
        register(&s, &[plugin(THEIRS, &[]), plugin("third", &[])]);
        let asked = [question, &["--refresh", "--discovered-by", THEIRS]].concat();
        let answer = ask(&s, &asked);
        assert_eq!(state(&answer, THEIRS)["state"], "ok");
        // One narrowed to a source asks that one alone.
        assert_eq!(state(&answer, "third")["reason"], "not-yet-reached");
        let narrowed = [question, &["--discovered-by", THEIRS]].concat();
        assert_eq!(told(ask(&s, &narrowed)), told(answer));
        take_out_all(&s);
    }

    register(&s, &[plugin(THEIRS, &[])]);
    let suites = by_request(
        &s,
        json!({"command": "history", "question": "suites", "refresh": true, "since": SINCE}),
    );
    assert_eq!(suites["total"], 3);
    take_out_all(&s);
    register(&s, &[plugin(THEIRS, &[])]);
    let refresh = by_request(
        &s,
        json!({"command": "history", "question": "refresh", "refresh": true}),
    );
    assert_eq!(state(&refresh, THEIRS)["state"], "ok");
    take_out_all(&s);
    register(&s, &[plugin(THEIRS, &[])]);
    let from_rust = s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        library_answers(history.refreshed(&only(None)).unwrap(), None)
    });
    assert_eq!(from_rust[0]["total"], 3);
    let from_rust: Vec<Value> = from_rust.into_iter().map(told).collect();
    assert_eq!(from_rust, all_told(&s));
}

#[test]
fn with_nothing_registered_nobody_sees_a_sign_of_plugins() {
    let (s, own) = shop_with_a_suite_run();
    let behind = [
        &["suite", &own][..],
        &["run", &own, "split"],
        &["diff", &own, "split"],
        &["usage"],
        &["prune", "--keep", "9"],
    ];
    let signs = ["discover", "plugin", "--refresh"];
    for question in QUESTIONS.into_iter().chain(behind) {
        let document = ask(&s, question);
        if document.get("discovery").is_some() {
            assert_eq!(sources(&document), ["local"], "{question:?}");
        }
        let text = read(&s, question);
        for sign in signs {
            assert!(!text.to_lowercase().contains(sign), "{question:?}: {text}");
        }
        let refreshed = [question, &["--refresh"]].concat();
        assert_eq!(ask(&s, &refreshed), document, "{question:?}");
        assert_eq!(read(&s, &refreshed), text, "{question:?}");
    }
    assert_eq!(ask(&s, &["usage"])["discovered"], json!([]));
    assert_eq!(sources(&ask(&s, &["refresh"])), ["local"]);
    let text = read(&s, &["refresh"]);
    assert!(!signs.iter().any(|sign| text.contains(sign)), "{text}");
    assert!(!kept_in(&s).join("discovery").exists());

    // Nor is one started, or seen, where it is registered and a call leaves it out.
    let started = s.base().join("started");
    register(&s, &[plugin(THEIRS, &["--log", started.to_str().unwrap()])]);
    let alone = ["--refresh", "--set", "history.discovery=[]"];
    for question in QUESTIONS {
        let text = read(&s, &[question, &alone].concat());
        assert!(!text.contains(THEIRS), "{text}");
    }
    assert!(!started.exists());

    // Registered, only a refresh and what lies behind a case start it.
    ask(&s, &["refresh"]);
    assert_eq!(requests(&started).len(), 1);
    answers(&s, &[]);
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        library_answers(&history, None);
        history.usage().unwrap();
    });
    for question in [
        &["suite", LINTED][..],
        &["run", UNREACHED, "dead link"],
        &["run", &own, "split"],
        &["usage"],
        &["prune", "--keep", "9"],
    ] {
        ask(&s, question);
        read(&s, question);
    }
    assert_eq!(requests(&started).len(), 1);
    ask(&s, PARTS[0].1);
    assert_eq!(requests(&started).len(), 2);
    // Its text is of the answer at hand.
    read(&s, PARTS[2].1);
    assert_eq!(requests(&started).len(), 3);
}

/// Every byte kept under `directory`.
fn kept(directory: &Path) -> String {
    let files = tree_state(directory);
    let texts = files.values().filter_map(|entry| match entry {
        Entry::File(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn a_plugin_that_fails_hides_nothing_and_is_named_with_the_kind_of_failure() {
    let (s, own) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let before = all_told(&s);
    let reached = state(&ask(&s, &["suites"]), THEIRS)["last_reached"].clone();
    assert!(reached.is_string());

    let gone = json!({"name": THEIRS, "command": [NO_PROGRAM]});
    let failing = |mode: &str| plugin(THEIRS, &["--as", mode]);
    let spoke = "it speaks schema_version 7 and llmlint-test reads 1";
    for (entry, reason, said) in [
        (gone, "not-started", "could not be started"),
        (failing("crash"), "crashed", "ended without answering"),
        (failing("invalid"), "invalid-answer", "not the document"),
        (failing("cut-short"), "invalid-answer", "not the document"),
        (failing("unknown-version"), "unsupported-version", spoke),
        (failing("unreachable"), "unavailable", "what it reads from"),
        (failing("config"), "config", "configuration is wrong"),
        (failing("auth"), "auth", "refused access"),
        (failing("rate-limited"), "rate-limited", "after 120 seconds"),
        (failing("unavailable"), "unavailable", "what it reads from"),
    ] {
        register(&s, &[entry]);
        let refresh = ask(&s, &["refresh"]);
        let other = state(&refresh, THEIRS);
        assert_eq!(other["state"], "unavailable", "{reason}");
        assert_eq!(other["reason"], reason);
        assert_eq!(other["last_reached"], reached, "{reason}");
        let waits = other["retry_after_seconds"].as_u64();
        assert_eq!(waits, (reason == "rate-limited").then_some(120));

        // Every question still gives this machine's and what the plugin gave before.
        for (answer, before) in answers(&s, &[]).into_iter().zip(&before) {
            assert_eq!(state(&answer, THEIRS), other, "{reason}");
            assert_eq!(told(answer), *before, "{reason}");
        }
        let text = read(&s, QUESTIONS[0]);
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("unavailable")).collect();
        assert_eq!(lines.len(), 1, "{text}");
        assert!(
            lines[0].contains(said) && lines[0].contains("last reached"),
            "{text}"
        );
        assert!(text.contains(LINTED) && text.contains(&own), "{text}");

        let answered = s.with_wired_env(&[], || {
            let history = History::open(&[]).unwrap();
            let name = THEIRS.to_string().try_into().unwrap();
            history.answered_version(&name).unwrap()
        });
        assert_eq!(answered, (reason == "unsupported-version").then_some(7));

        // What it alone has says that it is not to be had.
        let mut all = vec![text, refresh.to_string()];
        for (part, question) in PARTS {
            // `invalid` spoils what it discovers, and not a lint run it can still give.
            if other["reason"] == "invalid-answer" {
                continue;
            }
            let lint = ask(&s, question);
            assert_eq!(lint["unavailable"], "unreachable", "{reason}: {part}");
            assert_eq!(lint[part], Value::Null, "{reason}: {part}");
            let text = read(&s, question);
            assert!(text.contains("did not answer"), "{text}");
            all.extend([lint.to_string(), text]);
        }
        for said in all {
            assert!(!said.contains(SPILLED), "{reason}: {said}");
        }
        assert!(!kept(&kept_in(&s).join("discovery")).contains(SPILLED));
    }
    // Nor is the lint run of another case taken for this one's.
    register(&s, &[failing("of-another")]);
    for (part, question) in PARTS {
        assert_eq!(ask(&s, question)["unavailable"], "unreachable", "{part}");
    }

    // One that never answers is waited for no longer than the limit, given from Rust
    // so that no journey waits the real one out.
    let limits = Limits {
        request: Duration::from_secs(2),
        refresh: Duration::from_secs(4),
    };
    register(&s, &[failing("hang")]);
    let (refresh, answers_then) = s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap().with_discovery_limits(limits);
        let refresh = json!(history.refresh(&only(None)).unwrap());
        (refresh, library_answers(&history, None))
    });
    assert_eq!(state(&refresh, THEIRS)["reason"], "timed-out");
    assert_eq!(state(&refresh, THEIRS)["last_reached"], reached);
    let answers_then: Vec<Value> = answers_then.into_iter().map(told).collect();
    assert_eq!(answers_then, before);
    let text = read(&s, QUESTIONS[0]);
    assert!(text.contains("it did not answer in time"), "{text}");

    // Once it answers again, it is well again.
    register(&s, &[plugin(THEIRS, &[])]);
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, THEIRS)["state"], "ok");
}

/// Wait for `happened`, which something running now brings about.
fn wait_until(what: &str, mut happened: impl FnMut() -> bool) {
    let waiting = Instant::now();
    while !happened() {
        assert!(waiting.elapsed() < Duration::from_secs(60), "never: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The processes the plugin logging to `path` said it hangs in, itself first.
fn hanging(path: &Path) -> Vec<u64> {
    let lines = log(path);
    let pids = lines.iter().filter_map(|line| line["hanging"].as_array());
    pids.flatten().map(|pid| pid.as_u64().unwrap()).collect()
}

/// End process `pid`, which this journey had started.
fn end(pid: u64) {
    let pid = pid.to_string();
    let ended = match cfg!(windows) {
        true => Command::new("taskkill").args(["/F", "/PID", &pid]).output(),
        false => Command::new("kill").args(["-KILL", &pid]).output(),
    };
    assert!(ended.unwrap().status.success(), "ending {pid}");
}

#[test]
fn a_question_is_answered_while_a_refresh_waits_on_a_plugin_that_hangs() {
    let (s, own) = shop_with_a_suite_run();
    let started = s.base().join("started");
    let logging = ["--log", started.to_str().unwrap()];
    register(&s, &[plugin(THEIRS, &logging)]);
    ask(&s, &["refresh"]);
    let before = answers(&s, &[]);

    let options = [&logging[..], &["--as", "hang"]].concat();
    register(&s, &[plugin(THEIRS, &options)]);
    // It would wait for the real 30 seconds, long after what is asked meanwhile.
    let refresh = s.cmd(&["history", "refresh", "--format", "json"]);
    let mut refresh = { refresh }
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_until("the plugin hangs", || hanging(&started).len() == 2);

    assert_eq!(answers(&s, &[]), before);
    ask(&s, &["suite", LINTED]);
    ask(&s, &["usage"]);
    ask(&s, &["prune", "--keep", "9"]);
    let run = ask(&s, &["run", &own, "split"]);
    assert!(run["run"].is_object(), "{run:#}");
    let another = id(&suite(&s, &[]));
    let suites = ask(&s, QUESTIONS[0]);
    assert_eq!(
        listed(&suites, "rows", "id"),
        [&another, &own, LINTED, UNREACHED]
    );
    let by_command = answers(&s, &[]);
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        assert_eq!(library_answers(&history, None), by_command);
        history.usage().unwrap();
    });
    // The refresh and the one before it, and nothing for any question.
    assert_eq!(requests(&started).len(), 2);
    let ended = refresh.try_wait().unwrap();
    assert!(ended.is_none(), "the refresh ended first: {ended:?}");

    // Itself last: once it is gone, the refresh ends whatever it had started.
    hanging(&started).into_iter().rev().for_each(end);
    let out = refresh.wait_with_output().unwrap();
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(state(&parse(&out), THEIRS)["reason"], "crashed");
    assert_eq!(
        all_told(&s),
        by_command.into_iter().map(told).collect::<Vec<_>>()
    );
}

#[test]
fn a_path_a_plugin_names_is_never_opened_and_its_sessions_start_no_program() {
    let (s, own) = shop_with_a_suite_run();
    let sessions = s.base().join("sessions");
    let mut run = s.cmd(&["run", "split", "--format", "json"]);
    let out = run.env("LLMLINT_MOCK_HISTORY", &sessions).output().unwrap();
    let recorded = ask(&s, &["run", &id(&parse(&out)), "split"]);
    let session = recorded["run"]["conversations"][0]["session"].as_str();
    let session = session.unwrap_or_else(|| panic!("a real session: {recorded:#}"));
    // A pipe nobody writes to: whoever opened it to read would wait for ever.
    let path = sessions.join("secret");
    if cfg!(unix) {
        let made = Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
    } else {
        fs::write(&path, "a local secret").unwrap();
    }
    let path = path.to_str().unwrap();
    register(
        &s,
        &[plugin(THEIRS, &["--path", path, "--session", session])],
    );

    let ask_with_nothing_to_start = |args: &[&str]| -> String {
        let mut command = s.cmd(&["history"]);
        // A question that needed either would fail, naming it.
        for program in ["LLMLINT_TEST_LLMLINT__BIN", "LLMLINT_ONEHARNESS_BIN"] {
            command.env(program, NO_PROGRAM);
        }
        command.env("LLMLINT_TEST_JUDGE__ONEHARNESS_BIN", NO_PROGRAM);
        let mut child = command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let waiting = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if waiting.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                panic!("{args:?} waits on the pipe");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let out = child.wait_with_output().unwrap();
        assert_eq!(code(&out), 0, "{args:?}: {}", stderr(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    let refresh = ask_with_nothing_to_start(&["refresh", "--format", "json"]);
    let refresh: Value = serde_json::from_str(&refresh).unwrap();
    assert_eq!(state(&refresh, THEIRS)["state"], "ok", "{refresh:#}");
    let mut questions = vec![
        &["suites", "--since", SINCE][..],
        &["cases"],
        &["case", "split", "--since", SINCE],
        &["case", "dead link", "--since", SINCE],
        &["evaluations", "--rule", "docs_hold", "--since", SINCE],
        &["suite", LINTED],
        &["suite", UNREACHED],
        &["usage"],
        &["prune", "--keep", "9"],
    ];
    questions.extend(PARTS.map(|(_, question)| question));
    for question in questions {
        for format in ["json", "human"] {
            let answer = ask_with_nothing_to_start(&[question, &["--format", format]].concat());
            for never in ["javascript:", "file://", "a local secret"] {
                assert!(!answer.contains(never), "{question:?}: {answer}");
            }
        }
    }
    let suite = ask(&s, &["suite", LINTED]);
    assert_eq!(suite["directory"], path);
    assert_eq!(suite["cases"][0]["url"], Value::Null);
    let run = &ask(&s, PARTS[0].1)["run"];
    assert_eq!(run["conversations"][0]["session"], session);
    assert_eq!(run["diff"]["base_url"], Value::Null);
    let small = format!("{THEIRS}:{path}#small");
    assert_eq!(run["outcomes"][0]["rule_id"], small);
    assert_eq!(run["rule_set"]["rules"][0]["id"], small);
    assert_eq!(run["conversations"][0]["rules"][0], small);
    assert_eq!(suite["cases"][0]["expectations"][0]["rule"]["id"], small);
    // The session itself is still this machine's own.
    let by_session = ask(&s, &["run", "--session", session]);
    assert_ne!(by_session["suite"], LINTED);
    assert_eq!(ask(&s, &["run", &own, "split"])["suite"], own.as_str());
}

#[test]
fn each_layer_registers_the_same_way_and_replaces_the_one_below() {
    let (s, _) = shop_with_a_suite_run();
    let entries = [plugin(THEIRS, &[])];
    let list = json!(entries).to_string();
    let set = format!("history.discovery={list}");
    let variable = "LLMLINT_TEST_HISTORY__DISCOVERY";
    let by_variable = |list: &str, args: &[&str]| -> Value {
        let mut command = s.cmd(&["history"]);
        let command = command.args(args).args(["--format", "json"]);
        let out = command.env(variable, list).output().unwrap();
        assert_eq!(code(&out), 0, "{args:?}: {}", stderr(&out));
        parse(&out)
    };

    ask(&s, &["refresh", "--set", &set]);
    let by_set = answers(&s, &["--set", &set]);
    assert_eq!(by_set[0]["total"], 3);
    assert_eq!(sources(&by_set[0]), ["local", THEIRS]);
    let through_variable: Vec<Value> = QUESTIONS.iter().map(|q| by_variable(&list, q)).collect();
    assert_eq!(through_variable, by_set);
    register(&s, &entries);
    assert_eq!(answers(&s, &[]), by_set);
    let (by_sdk_set, by_sdk_list) = s.with_wired_env(&[], || {
        let by_set = History::open(std::slice::from_ref(&set)).unwrap();
        let by_list = History::open(&[]).unwrap().with_discovery(typed(&entries));
        (
            library_answers(&by_set, None),
            library_answers(&by_list, None),
        )
    });
    assert_eq!(by_sdk_set, by_set);
    assert_eq!(by_sdk_list, by_set);

    // Each layer replaces the whole list below it, or says `local` alone.
    register(&s, &[plugin("by-file", &[]), plugin("also", &[])]);
    let one = |name: &str| json!([plugin(name, &[])]).to_string();
    let set = |name: &str| format!("history.discovery={}", one(name));
    assert_eq!(sources(&ask(&s, &["suites"])), ["local", "by-file", "also"]);
    let there = by_variable(&one("by-variable"), &["suites"]);
    assert_eq!(sources(&there), ["local", "by-variable"]);
    let above = by_variable(&one("by-variable"), &["suites", "--set", &set("by-set")]);
    assert_eq!(sources(&above), ["local", "by-set"]);
    assert_eq!(sources(&by_variable("[]", &["suites"])), ["local"]);
    let none = by_variable(&one("a-b"), &["suites", "--set", "history.discovery=[]"]);
    assert_eq!(sources(&none), ["local"]);
    let above = s.with_wired_env(&[(variable, &one("by-variable"))], || {
        let names =
            |history: &History| sources(&json!({"discovery": history.discovery().unwrap()}));
        let below = History::open(&[]).unwrap();
        let by_set = History::open(&[set("by-set")]).unwrap();
        let given = names(&below);
        let alone = names(&below.with_discovery(Vec::new()));
        let by_list = by_set.with_discovery(typed(&[plugin("by-list", &[])]));
        [given, alone, names(&by_list)]
    });
    assert_eq!(above[0], ["local", "by-variable"]);
    assert_eq!(above[1], ["local"]);
    assert_eq!(above[2], ["local", "by-list"]);
    register(&s, &[]);
    assert_eq!(sources(&ask(&s, &["suites"])), ["local"]);
}

#[test]
fn a_projects_file_registers_nothing_and_each_tool_reads_its_own_registrations() {
    let (s, own) = shop_with_a_suite_run();
    let started = s.base().join("started");
    let entry = plugin("planted", &["--log", started.to_str().unwrap()]);
    let planted = json!({"history": {"discovery": [entry]}}).to_string();
    s.write("llmlint-test.yaml", &planted);
    for args in [
        &["check"][..],
        &["run"],
        &["examples"],
        &["register", "HEAD"],
    ] {
        let out = s.cmd(args).output().unwrap();
        assert_eq!(code(&out), 2, "{args:?}: {out:?}");
        let error = stderr(&out);
        for said in [
            "llmlint-test.yaml",
            "`~",
            ".llmlint-test.yaml",
            "home directory",
        ] {
            assert!(error.contains(said.trim_start_matches("`~")), "{error}");
        }
        assert!(error.contains("`history.discovery`"), "{error}");
    }
    // A question reads no project's file, so there is nothing to refuse and nobody else.
    let suites = ask(&s, &["suites", "--refresh", "--since", SINCE]);
    assert_eq!(sources(&suites), ["local"]);
    s.remove("llmlint-test.yaml");
    assert!(!started.exists(), "a planted program was started");

    // llmlint's registrations are its own, in its user-level config and its variable.
    let llmlint = |args: &[&str], list: Option<&str>| -> Value {
        let mut command = Command::new(built("llmlint"));
        s.wire(&mut command);
        if let Some(list) = list {
            command.env("LLMLINT_HISTORY_DISCOVERY", list);
        }
        let out = command.args(args).args(["--format", "json"]).output();
        parse(&out.unwrap())
    };
    let config = s.base().join("home/.llmlint.yml");
    fs::write(&config, &planted).unwrap();
    let theirs = llmlint(&["history", "runs"], None);
    assert_eq!(sources(&theirs), ["local", "planted"]);
    let list = json!([entry]).to_string();
    let mut command = s.cmd(&["history", "suites", "--refresh", "--format", "json"]);
    let out = command.env("LLMLINT_HISTORY_DISCOVERY", &list).output();
    let ours = parse(&out.unwrap());
    assert_eq!(sources(&ours), ["local"]);
    // Nor does it reach the llmlint asked for a lint run.
    ask(&s, &["run", &own, "split"]);
    fs::remove_file(&config).unwrap();

    register(&s, &[entry]);
    assert_eq!(sources(&ask(&s, &["suites"])), ["local", "planted"]);
    let theirs = llmlint(&["history", "runs", "--refresh"], None);
    assert_eq!(sources(&theirs), ["local"]);
    assert!(!started.exists());
}

#[test]
fn a_plugins_suite_runs_are_nobodys_to_remove_and_its_index_goes_with_its_registration() {
    let (s, own) = shop_with_a_suite_run();
    let alone = ask(&s, &["usage"]);
    register(&s, &[plugin(THEIRS, &[])]);
    ask(&s, &["refresh"]);

    let index = kept_in(&s).join("discovery");
    let of = |name: &str| index.join(format!("from-{name}"));
    let files = tree_state(&of(THEIRS));
    let size: usize = files
        .values()
        .map(|entry| match entry {
            Entry::File(bytes) => bytes.len(),
            _ => 0,
        })
        .sum();
    let mut usage = ask(&s, &["usage"]);
    let discovered = json!([{"name": THEIRS, "bytes": size}]);
    assert_eq!(usage["discovered"], discovered);
    usage["discovered"] = json!([]);
    assert_eq!(usage, alone);
    let text = read(&s, &["usage"]);
    assert!(text.contains("what discovery plugins gave"), "{text}");

    let would = ask(&s, &["prune", "--before", "2100-01-01"]);
    assert_eq!(would["suites"], 1);
    let refusal = refused(&s, &["prune", "--suite", &own, LINTED, "--yes"]);
    assert!(
        refusal.contains(THEIRS) && refusal.contains("read-only"),
        "{refusal}"
    );
    let query = PruneQuery {
        suites: PruneSuites::Suite(vec![LINTED.to_string().try_into().unwrap()]),
        repository: None,
        yes: true.into(),
    };
    s.with_wired_env(&[], || {
        assert!(History::open(&[]).unwrap().prune(&query).is_err());
    });
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 3);

    // One call that leaves it out answers without it, and keeps what it gave.
    let left_out = [QUESTIONS[0], &["--set", "history.discovery=[]"]].concat();
    assert_eq!(ask(&s, &left_out)["total"], 1);
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 3);

    // Out of the file, it is out of the next answer and off the disk: here of a history
    // that was open all along, too.
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        assert_eq!(library_answers(&history, None)[0]["total"], 3);
        register(&s, &[plugin("another", &[])]);
        assert_eq!(library_answers(&history, None)[0]["total"], 1);
    });
    assert!(!of(THEIRS).exists());
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, "another")["state"], "ok");
    assert!(of("another").exists());
    fs::remove_file(user_level_file(&s)).unwrap();
    let suites = ask(&s, QUESTIONS[0]);
    assert_eq!(listed(&suites, "rows", "id"), [own.as_str()]);
    assert!(!index.exists());

    // One given for a call alone is nothing the file could take out.
    let set = format!("history.discovery={}", json!([plugin("for-a-call", &[])]));
    ask(&s, &["refresh", "--set", &set]);
    ask(&s, &["suites"]);
    let given = [QUESTIONS[0], &["--set", &set]].concat();
    assert_eq!(ask(&s, &given)["total"], 3);

    // With every suite run of its own removed, a history is as it was before.
    ask(&s, &["prune", "--suite", &own, "--yes"]);
    assert_eq!(ask(&s, &["usage"])["suites"], 0);
}

/// A folder the test plugin can give, holding `suites`, each with what was judged in it.
fn folder(s: &Sandbox, name: &str, suites: &[(Value, Value)]) -> PathBuf {
    let folder = s.base().join(name);
    for kind in ["suites", "judged", "lint"] {
        fs::create_dir_all(folder.join(kind)).unwrap();
    }
    for (at, (suite, judged)) in suites.iter().enumerate() {
        for (kind, document) in [("suites", suite), ("judged", judged)] {
            let file = folder.join(kind).join(format!("{at}.json"));
            fs::write(file, document.to_string()).unwrap();
        }
    }
    folder
}

fn linted() -> (Value, Value) {
    let name = format!("{LINTED}.json");
    (
        document(&format!("suites/{name}")),
        document(&format!("judged/{name}")),
    )
}

#[test]
fn a_suite_run_given_several_ways_is_one_and_an_answer_at_odds_with_itself_is_none() {
    let (s, own) = shop_with_a_suite_run();
    let nothing = json!({"evaluations": [], "wordings": []});
    let (mut shared, judged) = linted();
    shared["directory"] = json!("/srv/example/second");
    let mut earlier = shared.clone();
    earlier["harness_labels"] = json!({"said": "earlier"});
    let first = folder(&s, "first", &[(ask(&s, &["suite", &own]), nothing.clone())]);
    let second = folder(&s, "second", &[(earlier, judged.clone()), (shared, judged)]);
    register(
        &s,
        &[
            over(&first, "first", &[]),
            // One at a time, so that its second word on a suite run comes after its first.
            over(&second, "second", &["--at-once", "1"]),
            plugin("third", &[]),
        ],
    );
    let refresh = ask(&s, &["refresh"]);
    for name in ["first", "second", "third"] {
        assert_eq!(state(&refresh, name)["state"], "ok", "{refresh:#}");
    }
    let suites = ask(&s, QUESTIONS[0]);
    let expected = [
        (own.as_str(), "local"),
        (LINTED, "second"),
        (UNREACHED, "third"),
    ];
    let expected = expected.map(|(id, by)| (id.to_string(), by.to_string()));
    assert_eq!(through(&suites), BTreeMap::from(expected));
    assert_eq!(suites["total"], 3);
    let kept = ask(&s, &["suite", LINTED]);
    assert_eq!(kept["directory"], "/srv/example/second");
    assert_eq!(kept["harness_labels"], json!({"team": "checkout"}));
    // One of them is this machine's to remove, whoever else has it.
    assert_eq!(ask(&s, &["prune", "--suite", &own])["suites"], 1);

    type Spoil = fn(&mut Value, &mut Value);
    let spoiled: [(&str, Spoil); 7] = [
        ("a count that is not its cases'", |suite, _| {
            suite["passed_count"] = json!(0)
        }),
        ("a wording it does not carry", |_, judged| {
            judged["wordings"] = json!([])
        }),
        ("an evaluation of no suite run it gives", |_, judged| {
            judged["evaluations"][0]["suite"] = json!("another")
        }),
        ("an evaluation of no case it ran", |_, judged| {
            judged["evaluations"][0]["case"] = json!("another")
        }),
        ("a rule judged twice", |_, judged| {
            judged["evaluations"][1] = judged["evaluations"][0].clone()
        }),
        ("a rule whose id is of another name", |suite, _| {
            suite["cases"][0]["expectations"][0]["rule"]["id"] = json!(DOCS_HOLD)
        }),
        ("a rule whose id is of another file", |suite, _| {
            suite["cases"][0]["expectations"][0]["rule"]["id"] = json!("local:/srv/a.yml#small")
        }),
    ];
    for (at, (what, spoil)) in spoiled.into_iter().enumerate() {
        let (mut suite, mut judged) = linted();
        spoil(&mut suite, &mut judged);
        let folder = folder(&s, &format!("spoiled-{at}"), &[(suite, judged)]);
        register(&s, &[over(&folder, "spoiled", &[])]);
        let refresh = ask(&s, &["refresh"]);
        assert_eq!(
            state(&refresh, "spoiled")["reason"],
            "invalid-answer",
            "{what}"
        );
        assert_eq!(ask(&s, QUESTIONS[0])["total"], 1, "{what}");
    }
    let (whole, judged) = linted();
    let twice = [(whole.clone(), judged.clone()), (whole, nothing)];
    register(&s, &[over(&folder(&s, "twice", &twice), "twice", &[])]);
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, "twice")["reason"], "invalid-answer");
}

/// Two machines' directories of one path stay two, and are told apart by source.
#[test]
fn a_case_in_one_directory_of_two_machines_is_asked_for_by_its_source() {
    let (s, _) = shop_with_a_suite_run();
    register(&s, &[plugin("one", &[])]);
    let name = format!("{UNREACHED}.json");
    let mut suite = document(&format!("suites/{name}"));
    suite["id"] = json!("20260603T000000Z-another");
    let judged = document(&format!("judged/{name}"));
    let another = folder(&s, "another", &[(suite, judged)]);
    register(&s, &[plugin("one", &[]), over(&another, "two", &[])]);
    ask(&s, &["refresh"]);
    let which = refused(&s, &["case", "dead link"]);
    assert!(which.contains("--discovered-by one"), "{which}");
    let of = [
        "case",
        "dead link",
        "--since",
        SINCE,
        "--discovered-by",
        "two",
    ];
    assert_eq!(ask(&s, &of)["runs"][0]["suite"], "20260603T000000Z-another");
}

#[test]
fn a_malformed_entry_is_refused_by_the_layer_it_is_in_and_repeats_no_value() {
    let s = Sandbox::new();
    let secret = "s3cret-value";
    let good = json!({"name": "good", "command": [NO_PROGRAM]});
    let with_env = json!({"name": "a-b", "command": [NO_PROGRAM], "env": [format!("T={secret}")]});
    for (list, said) in [
        (json!([good, with_env]), "never a value"),
        (json!([good, good]), "two plugins are named good"),
        (
            json!([{"name": "local", "command": [NO_PROGRAM]}]),
            "this machine's own",
        ),
        (
            json!([{"name": "a-b", "command": ["./x", secret]}]),
            "absolute path",
        ),
        (json!([secret]), "an entry holds"),
        (json!(secret), "list of entries"),
    ] {
        let settings = json!({"history": {"discovery": list}}).to_string();
        fs::write(user_level_file(&s), settings).unwrap();
        let by_file = refused(&s, &["suites"]);
        assert!(by_file.contains(".llmlint-test.yaml"), "{by_file}");
        fs::remove_file(user_level_file(&s)).unwrap();
        let by_set = refused(
            &s,
            &["suites", "--set", &format!("history.discovery={list}")],
        );
        assert!(by_set.contains("history.discovery"), "{by_set}");
        let mut command = s.cmd(&["history", "suites"]);
        let variable = "LLMLINT_TEST_HISTORY__DISCOVERY";
        let out = command.env(variable, list.to_string()).output().unwrap();
        assert_eq!(code(&out), 2, "{out:?}");
        let by_variable = stderr(&out);
        assert!(by_variable.contains(variable), "{by_variable}");
        for error in [by_file, by_set, by_variable] {
            assert!(error.contains(said), "{list}: {error}");
            assert!(!error.contains(secret), "{error}");
        }
    }
    // Nor does one that is no JSON or no YAML, or whose setting is not given its value.
    for assignment in [
        format!("history.discovery=[{secret}"),
        format!("history={{\"discovery\": [{secret}"),
        format!("history.discovery:[{secret}]"),
    ] {
        let error = refused(&s, &["suites", "--set", &assignment]);
        assert!(!error.contains(secret), "{error}");
    }
    for key in ["discovery", r#""disco\u0076ery""#] {
        let yaml = format!("history:\n  {key}:\n    - {{name: a-b, env: [{secret}]\n  nope: [");
        fs::write(user_level_file(&s), yaml).unwrap();
        let error = refused(&s, &["suites"]);
        assert!(
            error.contains(".llmlint-test.yaml") && !error.contains(secret),
            "{error}"
        );
    }
}

/// The document `llmlint-test schema <name>` prints takes, asked of the binary.
fn schema(s: &Sandbox, name: &str) -> jsonschema::Validator {
    let out = s.cmd(&["schema", name]).output().unwrap();
    jsonschema::validator_for(&parse(&out)).unwrap()
}

/// What the test plugin itself writes when given `request`.
fn answer_to(request: &Value, options: &[&str]) -> Value {
    let entry = plugin(THEIRS, options);
    let command = entry["command"].as_array().unwrap();
    let mut command = command.iter().map(|part| part.as_str().unwrap());
    let mut child = Command::new(command.next().unwrap())
        .args(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), "{request}").unwrap();
    parse(&child.wait_with_output().unwrap())
}

#[test]
fn both_sides_keep_to_the_printed_schemas_and_ignore_what_they_do_not_know() {
    let (s, _) = shop_with_a_suite_run();
    let started = s.base().join("started");
    let logging = ["--log", started.to_str().unwrap()];
    register(&s, &[plugin(THEIRS, &logging)]);
    let read_all = || {
        ask(&s, &["refresh"]);
        let mut all = all_told(&s);
        all.extend(PARTS.map(|(_, question)| ask(&s, question)));
        all
    };
    let plain = read_all();

    let request = schema(&s, "test-discovery-request");
    let answer = schema(&s, "test-discovery-answer");
    let asked = requests(&started);
    assert_eq!(
        asked.len(),
        4,
        "a refresh and the three parts of a lint run"
    );
    for asked in &asked {
        if let Err(e) = request.validate(asked) {
            panic!("{asked}: {e}");
        }
        for options in [&[][..], &["--grown"], &["--as", "auth"]] {
            let given = answer_to(asked, options);
            if let Err(e) = answer.validate(&given) {
                panic!("{asked} {options:?}: {e} at {}", e.instance_path());
            }
        }
    }
    // What is no request is answered in the same form.
    let part = |case: &str, what: &str, index: Value| {
        json!({"schema_version": 1, "request": "read", "suite": LINTED, "case": case,
               "what": what, "index": index})
    };
    for no_request in [
        Value::Null,
        json!({"schema_version": 2, "request": "discover", "cursor": null}),
        json!({"schema_version": 1, "request": "discover", "cursor": ""}),
        json!({"schema_version": 1, "request": "write", "cursor": null}),
        part("", "run", Value::Null),
        part("split", "rules", Value::Null),
        part("split", "conversation", json!(-1)),
    ] {
        assert!(!request.is_valid(&no_request), "{no_request}");
        let given = answer_to(&no_request, &[]);
        assert_eq!(given["error"]["kind"], "config", "{no_request}");
        assert!(answer.is_valid(&given), "{given}");
    }

    // With members nobody declared, everywhere, a suite run is read as it is without
    // them, and a document of llmlint's is carried with them.
    take_out_all(&s);
    register(&s, &[plugin(THEIRS, &["--grown"])]);
    let grown = read_all();
    assert_eq!(grown[..4], plain[..4]);
    for (grown, plain) in grown[4..].iter().zip(&plain[4..]) {
        assert_eq!(without_later_members(grown), *plain);
    }
}

fn without_later_members(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let known = members.iter().filter(|(name, _)| *name != "a_later_member");
            let known = known.map(|(name, member)| (name.clone(), without_later_members(member)));
            Value::Object(known.collect())
        }
        Value::Array(items) => items.iter().map(without_later_members).collect(),
        _ => value.clone(),
    }
}

/// The README's worked example, done as it says.
#[test]
fn the_readmes_example_is_the_committed_plugin_and_works_as_written() {
    let readme = include_str!("../../../README.md");
    let (_, section) = readme
        .split_once("### Suite runs from somewhere else")
        .unwrap();
    let block = |language: &str| {
        let (_, from) = section.split_once(&format!("```{language}\n")).unwrap();
        from.split_once("```").unwrap().0.to_string()
    };
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let checkout = dunce::canonicalize(checkout).unwrap();
    let checkout = checkout.display().to_string().replace('\\', "/");
    let (settings, commands) = (block("yaml"), block("console"));
    let committed = "/path/to/llmlint/llmlint-test/tests/discovery-plugin/plugin.mjs";
    assert!(settings.contains(committed), "{settings}");

    let s = Sandbox::new();
    let settings = settings.replace("/path/to/llmlint", &checkout);
    fs::write(user_level_file(&s), settings).unwrap();
    let here = Path::new(bun()).parent().unwrap().to_path_buf();
    let path = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(std::iter::once(here).chain(std::env::split_paths(&path)));
    let path = path.unwrap();
    let said: Vec<String> = commands
        .lines()
        .map(|line| {
            let args: Vec<&str> = line.split_whitespace().skip(1).collect();
            let out = s.cmd(&args).env("PATH", &path).output().unwrap();
            assert_eq!(code(&out), 0, "{line}: {}", stderr(&out));
            String::from_utf8(out.stdout).unwrap()
        })
        .collect();
    let [refresh, suites, evaluations, conversation] = &said[..] else {
        panic!("{commands}")
    };
    assert!(refresh.contains("last reached"), "{refresh}");
    assert!(suites.contains(LINTED), "{suites}");
    assert!(evaluations.contains("Docs hold."), "{evaluations}");
    assert!(conversation.contains("Judge the change"), "{conversation}");
}

/// A file of the plugin's own machine can be written in several ways, and is one.
#[test]
fn a_file_of_a_plugins_machine_is_one_however_it_is_written() {
    let (s, _) = shop_with_a_suite_run();
    let name = format!("{UNREACHED}.json");
    let mut suite = document(&format!("suites/{name}"));
    let rule = &mut suite["cases"][0]["expectations"][0]["rule"];
    rule["id"] = json!("file:///srv/example/notes/llmlint.yml#links_resolve");
    let judged = document(&format!("judged/{name}"));
    register(
        &s,
        &[over(
            &folder(&s, "spelled", &[(suite, judged)]),
            THEIRS,
            &[],
        )],
    );
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, THEIRS)["state"], "ok", "{refresh:#}");
    let rule = &ask(&s, &["suite", UNREACHED])["cases"][0]["expectations"][0]["rule"];
    let source = "other-machine:/srv/example/notes/llmlint.yml";
    assert_eq!(rule["source"]["id"], source);
    assert_eq!(rule["id"], format!("{source}#links_resolve"));
}

/// The lint runs a plugin answers with are held to what was asked, each spoiled one
/// being none, and a reason it gives for having none is given on.
#[test]
fn a_lint_run_at_odds_with_what_was_asked_is_none_and_a_plugins_reason_is_given_on() {
    let (s, _) = shop_with_a_suite_run();
    let folder = folder(&s, "lints", &[linted()]);
    register(&s, &[over(&folder, THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let give = |part: &str, lint: &Value| {
        let file = folder.join("lint").join(format!("{part}.json"));
        fs::write(file, lint.to_string()).unwrap();
    };
    for (part, question) in PARTS {
        give(part, &given(part));
        assert_eq!(ask(&s, question), given(part), "{part}");

        let mut another = given(part);
        let id = if part == "run" { "id" } else { "run" };
        another[part][id] = json!("another");
        let mut malformed = given(part);
        malformed[part] = json!({"schema_version": 1});
        let mut two = given(part);
        let beside = if part == "run" { "diff" } else { "run" };
        two[beside] = given(beside)[beside].clone();
        let mut neither = given(part);
        neither[part] = Value::Null;
        let mut both = given(part);
        both["unavailable"] = json!("missing");
        for spoiled in [another, malformed, two, neither, both] {
            give(part, &spoiled);
            let answer = ask(&s, question);
            assert_eq!(answer["unavailable"], "unreachable", "{spoiled:#}");
            assert_eq!(answer[part], Value::Null, "{spoiled:#}");
        }

        let mut older = given(part);
        older[part] = Value::Null;
        older["unavailable"] = json!("older-llmlint");
        older["needs"] = json!("0.9.1");
        give(part, &older);
        assert_eq!(ask(&s, question), older);
        assert!(read(&s, question).contains("0.9.1"));
    }
}

#[test]
fn a_transcript_shows_every_record_whatever_it_holds() {
    let (s, _) = shop_with_a_suite_run();
    let folder = folder(&s, "transcripts", &[linted()]);
    let mut lint = given("conversation");
    lint["conversation"]["records"] = json!([
        {"prompt": "Only asked."},
        {"text": "Only answered.", "events": [{"tool": "Read", "path": "src/a.rs"}]},
        {"note": "neither \u{1b}[2Jof them"},
    ]);
    fs::write(folder.join("lint/0.json"), lint.to_string()).unwrap();
    register(&s, &[over(&folder, THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let text = read(&s, PARTS[2].1);
    let places: Vec<Option<usize>> = [
        "Only asked.",
        r#"{"tool":"Read","path":"src/a.rs"}"#,
        "-> Only answered.",
        r#""note": "neither"#,
    ]
    .map(|said| text.find(said))
    .to_vec();
    assert!(places.iter().all(Option::is_some), "{places:?}: {text}");
    assert!(places.is_sorted(), "{text}");
    assert!(!text.contains('\u{1b}'), "{text:?}");
}

/// Equal moments are equal however many zeros they are written with, so that a page
/// neither repeats nor skips a suite run.
#[test]
fn moments_written_with_and_without_a_fraction_are_in_one_order_over_every_page() {
    let (s, _) = shop_with_a_suite_run();
    let (suite, _) = linted();
    let started = ["00Z", "00.0Z", "00.00Z", "00.5Z", "00.50Z"];
    let suites: Vec<(Value, Value)> = started
        .iter()
        .zip(["b", "d", "a", "c", "e"])
        .map(|(second, id)| {
            let mut suite = suite.clone();
            suite["id"] = json!(id);
            suite["started"] = json!(format!("2026-06-05T14:00:{second}"));
            (suite, json!({"evaluations": [], "wordings": []}))
        })
        .collect();
    register(&s, &[over(&folder(&s, "moments", &suites), THEIRS, &[])]);
    ask(&s, &["refresh"]);
    for (sort, expected) in [
        ("newest", ["e", "c", "d", "b", "a"]),
        ("oldest", ["a", "b", "d", "c", "e"]),
    ] {
        let asked = [QUESTIONS[0], &["--discovered-by", THEIRS, "--sort", sort]].concat();
        assert_eq!(listed(&ask(&s, &asked), "rows", "id"), expected, "{sort}");
        let mut paged = Vec::new();
        let mut cursor: Option<String> = None;
        while paged.len() < 9 {
            let mut page = [&asked[..], &["--limit", "1"]].concat();
            if let Some(cursor) = &cursor {
                page.extend(["--cursor", cursor]);
            }
            let page = ask(&s, &page);
            paged.extend(listed(&page, "rows", "id"));
            match page["next_cursor"].as_str() {
                Some(next) => cursor = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(paged, expected, "{sort}");
    }
}

#[test]
fn a_person_is_told_of_a_variable_that_is_not_set_and_of_more_to_fetch() {
    let (s, _) = shop_with_a_suite_run();
    let started = s.base().join("started");
    let mut entry = plugin(THEIRS, &["--log", started.to_str().unwrap()]);
    entry["env"] = json!(["ARCHIVE_TOKEN"]);
    register(&s, &[entry]);
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, THEIRS)["reason"], "config");
    let missing = &state(&refresh, THEIRS)["missing_env"];
    assert_eq!(*missing, json!(["ARCHIVE_TOKEN"]));
    assert!(!started.exists());
    for question in [&["suites"][..], &["refresh"]] {
        let text = read(&s, question);
        assert!(text.contains("not set: ARCHIVE_TOKEN"), "{text}");
    }
    let mut refresh = s.cmd(&["history", "refresh"]);
    let out = refresh
        .env("ARCHIVE_TOKEN", "a-value-nobody-may-see")
        .output();
    let out = out.unwrap();
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let given = &log(&started)[0]["environment"];
    assert_eq!(given["ARCHIVE_TOKEN"], "a-value-nobody-may-see");
    let index = kept(&kept_in(&s).join("discovery"));
    assert!(!index.contains("nobody-may-see") && !format!("{out:?}").contains("nobody-may-see"));

    // It says there is more, and gives no cursor to get it by.
    register(&s, &[plugin(THEIRS, &["--as", "stuck", "--at-once", "1"])]);
    let text = read(&s, &["refresh"]);
    assert!(text.contains("there is more to fetch"), "{text}");
}

/// A local record that is damaged is in no list, so the plugin that has the suite run
/// too gives it, and the damaged one can still be removed.
#[test]
fn a_plugin_stands_in_for_a_damaged_record_which_is_still_ones_own_to_remove() {
    let (s, own) = shop_with_a_suite_run();
    let nothing = json!({"evaluations": [], "wordings": []});
    let shared = folder(&s, "shared", &[(ask(&s, &["suite", &own]), nothing)]);
    register(&s, &[over(&shared, THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let record = kept_in(&s).join(format!("suites/records/{own}.json.gz"));
    let bytes = fs::read(&record).unwrap();
    fs::write(&record, &bytes[..bytes.len() / 2]).unwrap();

    let suites = ask(&s, QUESTIONS[0]);
    assert_eq!(listed(&suites, "rows", "discovered_by"), [THEIRS]);
    assert_eq!(ask(&s, &["cases"])["total"], 2);
    assert_eq!(ask(&s, &["suite", &own])["discovered_by"], THEIRS);
    let diff = ["diff", &own, "split"];
    assert_eq!(ask(&s, &diff)["unavailable"], "unreachable");
    read(&s, &["conversation", &own, "split", "0"]);

    let removed = ask(&s, &["prune", "--suite", &own, "--yes"]);
    assert_eq!(removed["suites"], 1);
    assert!(!record.exists());
    let refusal = refused(&s, &["prune", "--suite", &own, "--yes"]);
    assert!(refusal.contains("read-only"), "{refusal}");
}

#[test]
fn a_damaged_note_of_what_was_registered_is_written_anew() {
    let (s, _) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let index = kept_in(&s).join("discovery");
    fs::write(index.join("registered.json"), "[\"other-").unwrap();
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 3);
    register(&s, &[]);
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 1);
    assert!(!index.exists());
}

/// Unix's alone, whose modes say who may write a directory.
#[cfg(unix)]
#[test]
fn what_could_not_be_deleted_is_said_and_tried_again_by_the_next_question() {
    use std::os::unix::fs::PermissionsExt;

    let (s, _) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);
    ask(&s, &["refresh"]);
    let index = kept_in(&s).join("discovery");
    let answers_of = index.join(format!("from-{THEIRS}/answers"));
    let allow = |mode| fs::set_permissions(&answers_of, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    register(&s, &[]);
    let out = s.cmd(&["history", "suites"]).output().unwrap();
    allow(0o700);
    assert_eq!(code(&out), 0, "{out:?}");
    let said = stderr(&out);
    assert!(
        said.contains("warning:") && said.contains("other-machine gave is still kept"),
        "{said}"
    );
    assert!(!String::from_utf8_lossy(&out.stdout).contains(THEIRS));
    assert!(answers_of.exists());
    ask(&s, &["suites"]);
    assert!(!index.exists());
}

/// The user-level file is one file by whatever path a command comes to it.
#[cfg(unix)]
#[test]
fn the_user_level_file_may_be_reached_through_a_link() {
    let (s, _) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);
    let own = user_level_file(&s);
    s.symlink("llmlint-test.yaml", own.to_str().unwrap());
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 0, "{}", stderr(&out));

    // And kept elsewhere, linked to from the home directory.
    s.remove("llmlint-test.yaml");
    let elsewhere = s.base().join("settings.yaml");
    fs::rename(&own, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &own).unwrap();
    assert_eq!(sources(&ask(&s, &["suites"])), ["local", THEIRS]);
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 0, "{}", stderr(&out));
}

/// An answer about anything but what was asked is no answer to it, whichever part says
/// so.
#[test]
fn an_answer_about_another_lint_run_is_none() {
    let (s, _) = shop_with_a_suite_run();
    register(&s, &[plugin(THEIRS, &[])]);
    ask(&s, &["refresh"]);
    for (part, question) in PARTS {
        let whole = given(part);
        let mut suite = whole.clone();
        suite["suite"] = json!(UNREACHED);
        let mut case = whole.clone();
        case["case"] = json!("another");
        let mut index = whole.clone();
        index[part]["index"] = json!(1);
        let what = given(if part == "run" { "diff" } else { "run" });
        let mut others = vec![suite, case, what];
        // The other two have none.
        others.extend((part == "conversation").then_some(index));
        let answered = |lint: &Value| {
            let answer = json!({"schema_version": 1, "lint": lint}).to_string();
            register(&s, &[plugin(THEIRS, &["--answer", &answer])]);
            ask(&s, question)
        };
        assert_eq!(answered(&whole), whole, "{part}");
        for other in others {
            let answer = answered(&other);
            assert_eq!(answer["unavailable"], "unreachable", "{part}: {other:#}");
            assert_eq!(answer[part], Value::Null, "{part}: {other:#}");
        }
    }
}

/// What this account may not write, it still answers from, and what it could not note
/// it notes once it may. Unix's alone, whose modes say who may write a directory.
#[cfg(unix)]
#[test]
fn a_history_nobody_may_write_still_answers_and_what_is_registered_is_noted_later() {
    use std::os::unix::fs::PermissionsExt;

    let (s, own) = shop_with_a_suite_run();
    let history = kept_in(&s);
    let allow = |mode| fs::set_permissions(&history, fs::Permissions::from_mode(mode)).unwrap();
    register(&s, &[plugin(THEIRS, &[])]);
    allow(0o500);
    let suites = ask(&s, QUESTIONS[0]);
    let text = read(&s, QUESTIONS[0]);
    allow(0o700);
    assert_eq!(listed(&suites, "rows", "id"), [own.as_str()]);
    assert_eq!(state(&suites, THEIRS)["reason"], "not-yet-reached");
    assert!(text.contains("not asked yet"), "{text}");
    assert!(!history.join("discovery").exists());

    ask(&s, &["refresh"]);
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 3);
    register(&s, &[]);
    assert_eq!(ask(&s, QUESTIONS[0])["total"], 1);
    assert!(!history.join("discovery").exists());
}

/// A wording is sent once for a rule, and the suite runs judged by it can have read the
/// rule's file at other revisions than the wording names.
#[test]
fn suite_runs_at_two_revisions_of_a_rule_share_the_wording_given_once() {
    let (s, _) = shop_with_a_suite_run();
    let (suite, judged) = linted();
    let revisions = [("one", "v1", "2026-06-05"), ("two", "v2", "2026-06-06")];
    let suites: Vec<(Value, Value)> = revisions
        .iter()
        .map(|(id, revision, day)| {
            let (mut suite, mut judged) = (suite.clone(), judged.clone());
            suite["id"] = json!(id);
            suite["started"] = json!(format!("{day}T14:00:00Z"));
            for evaluation in judged["evaluations"].as_array_mut().unwrap() {
                evaluation["suite"] = json!(id);
                evaluation["timestamp"] = suite["started"].clone();
                evaluation["rule"]["source"]["ref"] = json!(revision);
            }
            if *id == "two" {
                judged["wordings"] = json!([]);
            }
            (suite, judged)
        })
        .collect();
    register(&s, &[over(&folder(&s, "revisions", &suites), THEIRS, &[])]);
    let refresh = ask(&s, &["refresh"]);
    assert_eq!(state(&refresh, THEIRS)["state"], "ok", "{refresh:#}");
    let asked = ["evaluations", "--rule", "docs_hold", "--since", SINCE];
    let docs = ask(&s, &asked);
    assert_eq!(listed(&docs, "evaluations", "suite"), ["two", "one"]);
    assert_eq!(listed(&docs, "versions", "description"), ["Docs hold."]);
    let version = &docs["versions"][0];
    assert_eq!(version["first_seen"], "2026-06-05T14:00:00Z");
    assert_eq!(version["last_seen"], "2026-06-06T14:00:00Z");
    // The rule as last judged.
    assert_eq!(docs["rule"]["source"]["ref"], "v2");
}
