//! Discovery plugins, driven as a person registers and asks them: the committed
//! test plugin (`tests/discovery-plugin/`) beside this machine's own history.

// llmlint: ignore-file[e2e_not_mocked] the test plugin is a real program behind the real contract, as anybody's would be, and the stand-in oneharness doubles the suite's one external boundary (AGENTS.md); llmlint, its library and the history are real

use std::collections::BTreeSet;
use std::process::{Child, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use llmlint::discovery::{DiscoveryPlugin, Limits};
use llmlint::history::documents::{DiscoveredBy, Outcome, Url};
use llmlint::history::links::{LinkRequest, LinkResolver, LinksUnavailable, NoLinks};
use llmlint::history::query::{Filters, PruneQuery, PruneRuns, RuleQuery, RulesQuery, RunsQuery};
use llmlint::history::History;
use serde_json::json;

use super::history_support::*;
use super::*;

const PLUGIN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../discovery-plugin/plugin.mjs"
);
const DOCUMENTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../discovery-plugin/documents");

/// What the test plugin has: a run of the older form, one with a diff and a
/// conversation, one outside any repository, and a rule set nothing was judged by.
const OLDER: &str = "20260601T081500Z-1a2b3";
const JUDGED: &str = "20260603T101112Z-0a1b2c3d-00112233445566778899aabb";
const SCRATCH: &str = "20260604T070000Z-0b1c2d3e-ffeeddccbbaa998877665544";
const UNJUDGED_RULE: &str = "github.com/acme/archive/llmlint.yml#dates_carry_a_zone";
const SHARED_RULE: &str = "github.com/acme/shared-rules/rules/shared.yml#errors_say";

/// What it writes to standard error, and beside an error's kind, when it misbehaves.
const SPILLED: &str = "spilled-credential-5d0c1a52";

/// Dates that reach its runs, whenever this is run.
const SINCE: [&str; 2] = ["--since", "2000-01-01"];

/// Every question that lists or counts.
const QUESTIONS: [&[&str]; 4] = [
    &["history", "overview"],
    &["history", "runs"],
    &["history", "rules"],
    &["history", "rule", SHARED_RULE],
];

/// The program behind the name `bun`, which a version manager's shim would look for
/// again under the home a journey gives it.
fn bun() -> &'static str {
    static BUN: OnceLock<String> = OnceLock::new();
    BUN.get_or_init(|| {
        let out = std::process::Command::new("bun")
            .args(["-e", "console.log(process.execPath)"])
            .output()
            .expect("the test plugin runs on bun, which .tool-versions pins");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    })
}

/// An entry registering the test plugin over `folder`, told `options`.
fn over(folder: &Path, name: &str, options: &[&str]) -> Value {
    let mut command = vec![
        bun().to_string(),
        PLUGIN.to_string(),
        folder.display().to_string(),
    ];
    command.extend(options.iter().map(|option| option.to_string()));
    json!({"name": name, "command": command})
}

fn plugin(name: &str, options: &[&str]) -> Value {
    over(Path::new(DOCUMENTS), name, options)
}

/// Register `entries` in the user-level config.
fn register(machine: &Machine, entries: &[Value]) {
    let config = json!({"history": {"discovery": entries}});
    // JSON is YAML too.
    fs::write(machine.home().join(".llmlint.yml"), config.to_string()).unwrap();
}

/// A machine with one run of its own, judged by a rule the plugin's runs share.
fn machine_with_a_run() -> (Machine, String) {
    let machine = Machine::new();
    let run = Seed {
        age: DAY,
        repository: "github.com/acme/shop",
        wording: RULE,
        outcome: Outcome::Pass,
        labels: &[],
    };
    let id = seed(&machine.history(), &run);
    (machine, id)
}

fn dated<'a>(question: &[&'a str]) -> Vec<&'a str> {
    [question, &SINCE].concat()
}

/// Each listing answer, whole.
fn answers(machine: &Machine) -> Vec<Value> {
    QUESTIONS
        .iter()
        .map(|question| machine.ask(&dated(question)))
        .collect()
}

/// The same, without where the plugins stand.
fn told(machine: &Machine) -> Vec<Value> {
    let mut answers = answers(machine);
    for answer in &mut answers {
        answer.as_object_mut().unwrap().remove("discovery");
    }
    answers
}

fn state<'a>(document: &'a Value, name: &str) -> &'a Value {
    let discovery = document["discovery"].as_array().unwrap();
    discovery
        .iter()
        .find(|one| one["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in {document:#}"))
}

fn names(document: &Value) -> Vec<&str> {
    let discovery = document["discovery"].as_array().unwrap();
    let names = discovery.iter().map(|one| one["name"].as_str().unwrap());
    names.collect()
}

fn listed(rules: &Value) -> Vec<&str> {
    let rows = rules["rows"].as_array().unwrap();
    let ids = rows.iter().map(|row| row["definition"]["id"].as_str());
    ids.map(Option::unwrap).collect()
}

fn document(folder: &str, file: &str) -> Value {
    let path = Path::new(DOCUMENTS).join(folder).join(file);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn typed(entries: &[Value]) -> Vec<DiscoveryPlugin> {
    entries
        .iter()
        .map(|entry| serde_json::from_value(entry.clone()).unwrap())
        .collect()
}

/// This machine's history from Rust, over `entries`.
fn library(machine: &Machine, entries: &[Value]) -> History {
    History::open(machine.history())
        .unwrap()
        .with_links(NoLinks)
        .with_discovery(typed(entries))
}

fn since(discovered_by: Option<&str>) -> Filters {
    Filters {
        since: Some(SINCE[1].parse().unwrap()),
        discovered_by: discovered_by.map(|name| name.to_string().try_into().unwrap()),
        ..Filters::default()
    }
}

/// What the library answers each of [`QUESTIONS`].
fn library_answers(history: &History, discovered_by: Option<&str>) -> Vec<Value> {
    let filters = since(discovered_by);
    let runs = RunsQuery {
        filters: filters.clone(),
        ..RunsQuery::default()
    };
    let rules = RulesQuery {
        filters: filters.clone(),
        ..RulesQuery::default()
    };
    let rule = RuleQuery {
        rule: SHARED_RULE.parse().unwrap(),
        filters: filters.clone(),
        sort: Default::default(),
        page: Default::default(),
    };
    vec![
        json!(history.overview(&filters).unwrap()),
        json!(history.runs(&runs).unwrap().document),
        json!(history.rules(&rules).unwrap().document),
        json!(history.rule(&rule).unwrap().document),
    ]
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
    log(path)
        .into_iter()
        .filter_map(|line| line.get("request").cloned())
        .collect()
}

/// Every byte kept under `directory`, unpacked where it was packed.
fn kept(directory: &Path) -> String {
    let mut all = String::new();
    for (path, _) in tree(directory) {
        let bytes = fs::read(&path).unwrap();
        let mut plain = Vec::new();
        let opened = flate2::read::GzDecoder::new(bytes.as_slice()).read_to_end(&mut plain);
        let held = if opened.is_ok() { plain } else { bytes };
        all.push_str(&String::from_utf8_lossy(&held));
    }
    all
}

fn index_of(machine: &Machine, name: &str) -> PathBuf {
    machine
        .history()
        .join("discovery")
        .join(format!("from-{name}"))
}

#[test]
fn what_a_plugin_gives_is_in_every_answer_and_names_it() {
    let (machine, own) = machine_with_a_run();
    let entries = [plugin("other-machine", &[])];
    register(&machine, &entries);

    // Before it is asked, an answer is this machine's, and says so.
    assert_eq!(machine.runs(&SINCE), [own.as_str()]);
    let before = machine.ask(&["history", "overview"]);
    assert_eq!(state(&before, "other-machine")["reason"], "not-yet-reached");
    let text = machine.text(&["history", "runs"]);
    assert!(text.contains("not asked yet"), "{text}");
    assert!(text.contains("--refresh"), "{text}");

    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(names(&refresh), ["local", "other-machine"]);
    let other = state(&refresh, "other-machine");
    assert_eq!(other["state"], "ok");
    assert_eq!(other["more"], false);
    assert!(other["last_reached"].is_string());

    let of_older = format!("other-machine:{OLDER}");
    let all = answers(&machine);
    let [overview, runs, rules, rule] = &all[..] else {
        panic!()
    };
    for answer in &all {
        assert_eq!(state(answer, "other-machine"), other, "{answer:#}");
    }
    assert_eq!(ids(&runs["rows"]), [&own, SCRATCH, JUDGED, &of_older]);
    let through: Vec<&Value> = runs["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["discovered_by"])
        .collect();
    let other_machine = "other-machine";
    assert_eq!(
        through,
        ["local", other_machine, other_machine, other_machine]
    );
    assert_eq!(overview["totals"]["runs"], 4);
    let repositories = overview["repositories"].as_array().unwrap();
    let archive = repositories.last().unwrap();
    assert_eq!(archive["repository"], "github.com/acme/archive");
    assert_eq!(
        (&archive["runs"], &archive["last_run"]),
        (&json!(0), &Value::Null)
    );

    // The rule no run has judged is there with its text and nothing counted.
    let machine_rule = "other-machine:/srv/example/notes/llmlint.yml#links_resolve";
    assert_eq!(listed(rules), [SHARED_RULE, machine_rule, UNJUDGED_RULE]);
    assert_eq!(rules["rows"][2]["last_evaluated"], Value::Null);
    let unjudged = machine.ask(&["history", "rule", "dates_carry_a_zone"]);
    assert_eq!(
        unjudged["definition"]["description"],
        "Every date written to the archive names its time zone."
    );
    assert_eq!(unjudged["total"], 0);
    let archived = machine.ask(&[
        "history",
        "rules",
        "--repository",
        "github.com/acme/archive",
    ]);
    assert_eq!(listed(&archived), [UNJUDGED_RULE]);

    // One rule both sides judged has one history.
    let evaluated: Vec<&Value> = rule["evaluations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|evaluation| &evaluation["run"])
        .collect();
    assert_eq!(evaluated, [&own, JUDGED, &of_older]);
    assert_eq!(rule["counts"]["pass"], 2);
    assert_eq!(rule["counts"]["fail"], 1);
    assert_eq!(rule["versions"].as_array().unwrap().len(), 2);

    // Narrowed to one source, each list and count is that source's.
    let narrowed = |name: &str| -> Vec<Value> {
        let questions = QUESTIONS.iter();
        questions
            .map(|q| machine.ask(&[&dated(q)[..], &["--discovered-by", name]].concat()))
            .collect()
    };
    let theirs = narrowed("other-machine");
    assert_eq!(theirs[0]["totals"]["runs"], 3);
    assert_eq!(theirs[1]["total"], 3);
    assert_eq!(
        listed(&theirs[2]),
        [machine_rule, SHARED_RULE, UNJUDGED_RULE]
    );
    assert_eq!(theirs[3]["total"], 2);
    assert_eq!(theirs[3]["versions"].as_array().unwrap().len(), 1);
    let ours = narrowed("local");
    assert_eq!(ours[0]["totals"]["runs"], 1);
    assert_eq!(ids(&ours[1]["rows"]), [own.as_str()]);
    assert_eq!(listed(&ours[2]), [SHARED_RULE]);
    assert_eq!(ours[3]["total"], 1);
    let refused = machine.refusal(&["history", "runs", "--discovered-by", "elsewhere"]);
    assert!(refused.contains("local, other-machine"), "{refused}");

    // From Rust, the same.
    let history = library(&machine, &entries);
    assert_eq!(library_answers(&history, None), all);
    assert_eq!(library_answers(&history, Some("other-machine")), theirs);
    assert_eq!(library_answers(&history, Some("local")), ours);
    assert_eq!(json!(history.discovery().unwrap()), refresh["discovery"]);

    // The text behind a run is what the plugin has for it.
    let given = document("diffs", &format!("{JUDGED}.json"));
    assert_eq!(machine.ask(&["history", "diff", JUDGED]), given);
    let selected = JUDGED.parse().unwrap();
    assert_eq!(json!(history.diff(&selected).unwrap().document), given);
    let given = document("conversations", &format!("{JUDGED}.0.json"));
    assert_eq!(
        machine.ask(&["history", "conversation", JUDGED, "0"]),
        given
    );
    assert_eq!(json!(history.conversation(&selected, 0).unwrap()), given);
    let text = machine.text(&["history", "conversation", JUDGED, "0"]);
    assert!(
        text.contains("Judge the change against each rule."),
        "{text}"
    );
    assert!(
        text.contains(r#"{"errors_say": {"holds": false}}"#),
        "{text}"
    );
    // A run whose id is another here is asked for by its own.
    let older = machine.ask(&["history", "diff", &of_older]);
    assert_eq!(older["run"], of_older.as_str());
    assert_eq!(older["unavailable"], "not-recorded");
    let whole_files = machine.ask(&["history", "diff", SCRATCH]);
    assert_eq!(
        (&whole_files["diff"], &whole_files["unavailable"]),
        (&Value::Null, &Value::Null)
    );
    let none = machine.ask(&["history", "conversation", &of_older, "0"]);
    assert_eq!(none["unavailable"], "not-recorded");
    let refused = machine.refusal(&["history", "conversation", JUDGED, "4"]);
    assert!(refused.contains("numbered 0 to 0"), "{refused}");

    let run = machine.text(&["history", "run", JUDGED]);
    assert!(run.contains("discovered by: other-machine"), "{run}");

    // Every file of its machine is under its name, one that only overrides a rule too.
    let scratch = machine.ask(&["history", "run", SCRATCH]);
    let strict = "other-machine:/srv/example/notes/strict/llmlint.yml";
    let set = &scratch["rule_set"];
    assert_eq!(set["sources"][1]["id"], strict);
    assert_eq!(set["rules"][0]["overrides"][0]["source"]["id"], strict);

    // A repository known by its rules alone has had no run.
    let text = machine.text(&dated(QUESTIONS[0]));
    let archive = text.lines().find(|line| line.contains("acme/archive"));
    assert!(
        archive.is_some_and(|line| line.ends_with("never")),
        "{text}"
    );
}

#[test]
fn a_refresh_asked_for_with_a_question_comes_before_its_answer() {
    for (at, question) in QUESTIONS.iter().enumerate() {
        let (machine, _) = machine_with_a_run();
        let entries = [plugin("other-machine", &[]), plugin("third", &[])];
        register(&machine, &entries);
        let asked = [
            &dated(question)[..],
            &["--refresh", "--discovered-by", "other-machine"],
        ];
        let answer = machine.ask(&asked.concat());
        assert_eq!(state(&answer, "other-machine")["state"], "ok");
        // One narrowed to a source asks that one alone.
        assert_eq!(state(&answer, "third")["reason"], "not-yet-reached");

        let (machine, _) = machine_with_a_run();
        let entries = [plugin("other-machine", &[])];
        let history = library(&machine, &entries);
        let refreshed = history.refreshed(None).unwrap();
        let by_library = &library_answers(refreshed, Some("other-machine"))[at];
        let without = |answer: &Value| {
            let mut answer = answer.clone();
            answer.as_object_mut().unwrap().remove("discovery");
            answer
        };
        assert_eq!(without(by_library), without(&answer));
    }
}

#[test]
fn with_nothing_registered_nobody_sees_a_sign_of_plugins() {
    let (machine, run) = machine_with_a_run();
    let questions = [
        dated(QUESTIONS[0]),
        dated(QUESTIONS[1]),
        dated(QUESTIONS[2]),
        dated(QUESTIONS[3]),
        vec!["history", "run", &run],
        vec!["history", "diff", &run],
        vec!["history", "usage"],
    ];
    for question in &questions {
        let document = machine.ask(question);
        if document.get("discovery").is_some() {
            assert_eq!(names(&document), ["local"], "{question:?}");
        }
        let text = machine.text(question);
        assert!(!text.to_lowercase().contains("discover"), "{text}");
        assert!(!text.contains("--refresh"), "{text}");
        let refreshed = [&question[..], &["--refresh"]].concat();
        assert_eq!(machine.ask(&refreshed), document, "{question:?}");
        assert_eq!(machine.text(&refreshed), text, "{question:?}");
    }
    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(names(&refresh), ["local"]);
    assert_eq!(machine.text(&["history", "refresh"]), "");
    assert!(!machine.history().join("discovery").exists());

    // Nor is one started, or seen, where it is registered and a call leaves it out.
    let started = machine.p.path().join("started");
    let entry = plugin("other-machine", &["--log", started.to_str().unwrap()]);
    register(&machine, &[entry]);
    let alone = machine.text(&["history", "runs", "--no-discovery", "--refresh"]);
    assert!(!alone.contains("other-machine"), "{alone}");
    assert!(!started.exists());
}

/// Every way a plugin can fail but not ending, which is a journey of its own.
#[test]
fn a_plugin_that_fails_hides_nothing_and_is_named_with_the_kind_of_failure() {
    let (machine, _) = machine_with_a_run();
    register(&machine, &[plugin("other-machine", &[])]);
    machine.ask(&["history", "refresh"]);
    let before = told(&machine);
    let reached = machine.ask(&["history", "overview"])["discovery"][1]["last_reached"].clone();
    assert!(reached.is_string());

    let gone = json!({"name": "other-machine", "command": [NO_PROGRAM]});
    let failing = |mode: &str| plugin("other-machine", &["--as", mode]);
    let spoke = "it speaks schema_version 7 and llmlint reads 1";
    for (entry, reason, said) in [
        (gone, "not-started", "could not be started"),
        (failing("crash"), "crashed", "ended without answering"),
        // It ends well and says nothing.
        (
            plugin("other-machine", &["--answer", ""]),
            "crashed",
            "ended without answering",
        ),
        (failing("fail-after-answering"), "crashed", "ended without"),
        (failing("invalid"), "invalid-answer", "not the document"),
        (failing("cut-short"), "invalid-answer", "not the document"),
        (failing("endless"), "invalid-answer", "not the document"),
        (failing("unknown-version"), "unsupported-version", spoke),
        (failing("unreachable"), "unavailable", "what it reads from"),
        (failing("config"), "config", "configuration is wrong"),
        (failing("auth"), "auth", "refused access"),
        (failing("rate-limited"), "rate-limited", "after 120 seconds"),
        (failing("unavailable"), "unavailable", "what it reads from"),
    ] {
        register(&machine, &[entry]);
        let refresh = machine.ask(&["history", "refresh"]);
        let other = state(&refresh, "other-machine");
        assert_eq!(other["state"], "unavailable", "{reason}");
        assert_eq!(other["reason"], reason);
        assert_eq!(other["last_reached"], reached, "{reason}");
        let waits = other["retry_after_seconds"].as_u64();
        assert_eq!(waits, (reason == "rate-limited").then_some(120));

        // Every question still gives this machine's and what the plugin gave before.
        assert_eq!(told(&machine), before, "{reason}");
        let runs = machine.ask(&["history", "runs", "--refresh"]);
        assert_eq!(state(&runs, "other-machine"), other, "{reason}");
        let text = machine.text(&dated(QUESTIONS[1]));
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("unavailable")).collect();
        assert_eq!(lines.len(), 1, "{text}");
        assert!(
            lines[0].contains(said) && lines[0].contains("last reached"),
            "{text}"
        );
        assert!(text.contains(JUDGED), "{text}");

        // The text it alone has says that it is not to be had.
        let diff = machine.ask(&["history", "diff", JUDGED]);
        let conversation = machine.ask(&["history", "conversation", JUDGED, "0"]);
        let unreadable = ["invalid-answer", "unsupported-version"].contains(&reason);
        // A run it cannot give is no fault of what it says of another.
        if other["reason"] != "invalid-answer" {
            let expected = if unreadable {
                "unreadable"
            } else {
                "unreachable"
            };
            assert_eq!(diff["unavailable"], expected, "{reason}");
            assert_eq!(conversation["unavailable"], expected, "{reason}");
        }
        assert_eq!(diff["diff"]["files"][0]["path"], "src/import.py");
        for said in [
            text,
            refresh.to_string(),
            diff.to_string(),
            conversation.to_string(),
            machine.text(&["history", "conversation", JUDGED, "0"]),
        ] {
            assert!(!said.contains(SPILLED), "{reason}: {said}");
        }
        assert!(!kept(&machine.history()).contains(SPILLED), "{reason}");
    }

    // Once it answers again, it is well again.
    register(&machine, &[plugin("other-machine", &[])]);
    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(state(&refresh, "other-machine")["state"], "ok");
}

/// Whether process `pid` still runs. One that ended and nobody has taken note of
/// does not.
pub(super) fn runs(pid: u64) -> bool {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("tasklist");
        command.args(["/NH", "/FI", &format!("PID eq {pid}")]);
        command
    } else {
        let mut command = std::process::Command::new("ps");
        command.args(["-o", "stat=", "-p", &pid.to_string()]);
        command
    };
    let said = String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned();
    match cfg!(windows) {
        true => said.contains(&pid.to_string()),
        false => !said.trim().is_empty() && !said.trim().starts_with('Z'),
    }
}

/// Wait for `happened`, which something running now brings about.
pub(super) fn wait_until(what: &str, mut happened: impl FnMut() -> bool) {
    let waiting = Instant::now();
    while !happened() {
        assert!(waiting.elapsed() < Duration::from_secs(60), "never: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The processes the plugins logging to `path` said they hang in.
fn hanging(path: &Path) -> Vec<u64> {
    let lines = log(path);
    let pids = lines.iter().filter_map(|line| line["hanging"].as_array());
    pids.flatten().map(|pid| pid.as_u64().unwrap()).collect()
}

/// `llmlint <args>`, to be left running.
pub(super) fn leaving(machine: &Machine, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(cargo_bin("llmlint"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLMLINT_") {
            command.env_remove(name);
        }
    }
    command
        .args(args)
        .current_dir(machine.p.path())
        .env("LLMLINT_HISTORY_DIR", machine.history())
        .env("HOME", machine.home())
        .env("USERPROFILE", machine.home())
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    command
}

/// Start `llmlint <args>` and leave it running.
fn start(machine: &Machine, args: &[&str]) -> Child {
    leaving(machine, args).spawn().unwrap()
}

/// The one journey that waits out a request's real 30 seconds, once: by command and
/// by flag at the same time, each over two plugins that never answer.
#[test]
fn a_hanging_plugin_holds_up_no_question_and_is_ended_with_all_it_started() {
    thread::scope(|scope| {
        for asked in [
            vec!["history", "refresh", "--format", "json"],
            vec!["history", "overview", "--refresh", "--format", "json"],
        ] {
            scope.spawn(move || {
                let (machine, _) = machine_with_a_run();
                let started = machine.p.path().join("started");
                let logging = ["--log", started.to_str().unwrap()];
                let two = |options: &[&str]| {
                    let options = [&logging, options].concat();
                    [plugin("one", &options), plugin("two", &options)]
                };
                register(&machine, &two(&[]));
                machine.ask(&["history", "refresh"]);
                assert_eq!(requests(&started).len(), 2);
                let before = answers(&machine);

                register(&machine, &two(&["--as", "hang"]));
                let refresh = start(&machine, &asked);
                // Both hang at once, so the two cost the time of one.
                wait_until("both plugins hang", || hanging(&started).len() == 4);
                assert_eq!(answers(&machine), before);
                machine.text(&["history", "usage"]);
                machine.ask(&["history", "run", JUDGED]);
                machine.ask(&["history", "prune", "--keep", "1"]);
                // Those started nothing: two the first time and two now.
                assert_eq!(requests(&started).len(), 4);
                let pids = hanging(&started);
                assert!(pids.iter().all(|pid| runs(*pid)));

                let out = refresh.wait_with_output().unwrap();
                assert!(out.status.success(), "{out:?}");
                let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
                for name in ["one", "two"] {
                    assert_eq!(state(&answer, name)["reason"], "timed-out");
                    let reached = &state(&before[0], name)["last_reached"];
                    assert_eq!(&state(&answer, name)["last_reached"], reached);
                }
                wait_until("what hung is ended", || !pids.iter().any(|pid| runs(*pid)));
                // The two asked for one more time each, and no more.
                assert_eq!(requests(&started).len(), 4);
                let text = machine.text(&dated(QUESTIONS[1]));
                assert!(text.contains("it did not answer in time"), "{text}");
                assert!(text.contains(JUDGED), "{text}");
            });
        }
    });
}

/// A program that answers and ends well leaves nothing it started behind, not even
/// what still holds its output open.
#[test]
fn an_answer_stands_and_what_its_program_left_running_is_ended() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let options = ["--as", "leave-behind", "--log", started.to_str().unwrap()];
    register(&machine, &[plugin("other-machine", &options)]);
    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(state(&refresh, "other-machine")["state"], "ok");
    assert!(machine.runs(&SINCE).contains(&JUDGED.to_string()));
    let pids = hanging(&started);
    assert_eq!(pids.len(), 2);
    wait_until("what it left is ended", || {
        !pids.iter().any(|pid| runs(*pid))
    });
}

/// One that leaves its group on purpose is beyond ending, and a refresh does not wait
/// for it: an answer whose end never comes is none. On Windows it stays in its job.
#[cfg(unix)]
#[test]
fn a_process_that_escapes_holding_the_answer_open_is_not_waited_for() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    register(&machine, &[plugin("other-machine", &[])]);
    machine.ask(&["history", "refresh"]);
    let before = told(&machine);

    let options = ["--as", "escape", "--log", started.to_str().unwrap()];
    register(&machine, &[plugin("other-machine", &options)]);
    let refresh = machine.ask(&["history", "refresh"]);
    let escaped = log(&started)
        .iter()
        .find_map(|line| line["escaped"].as_u64())
        .unwrap();
    assert!(runs(escaped), "the refresh waited for it to end");
    let ended = std::process::Command::new("kill")
        .arg(escaped.to_string())
        .status();
    assert!(ended.unwrap().success());
    assert_eq!(state(&refresh, "other-machine")["reason"], "timed-out");
    assert_eq!(told(&machine), before);
}

/// End llmlint, running as `child`, in each way a person or a system does here.
#[cfg(unix)]
const ENDINGS: &[fn(&mut Child)] = &[
    |child| signal(child, "-INT"),
    |child| signal(child, "-TERM"),
    // Its terminal is closed.
    |child| signal(child, "-HUP"),
];
#[cfg(windows)]
const ENDINGS: &[fn(&mut Child)] = &[|child| child.kill().unwrap()];

#[cfg(unix)]
pub(super) fn signal(child: &Child, signal: &str) {
    let sent = std::process::Command::new("kill")
        .args([signal, &child.id().to_string()])
        .status();
    assert!(sent.unwrap().success());
}

/// A person who stops waiting leaves nothing running either.
#[test]
fn an_interrupted_refresh_ends_what_it_started() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let options = ["--as", "hang", "--log", started.to_str().unwrap()];
    register(&machine, &[plugin("other-machine", &options)]);
    for end in ENDINGS {
        fs::write(&started, "").unwrap();
        let mut refresh = start(&machine, &["history", "refresh"]);
        wait_until("the plugin hangs", || hanging(&started).len() == 2);
        let pids = hanging(&started);
        assert!(pids.iter().all(|pid| runs(*pid)));
        end(&mut refresh);
        let ended = refresh.wait().unwrap();
        assert!(!ended.success(), "{ended:?}");
        // On Unix a signal ends it as ever.
        assert!(cfg!(windows) || ended.code().is_none(), "{ended:?}");
        wait_until("what it asked is ended", || {
            !pids.iter().any(|pid| runs(*pid))
        });
    }
}

#[test]
fn a_path_a_plugin_names_is_never_opened_and_a_session_never_read() {
    let (machine, _) = machine_with_a_run();
    // A session oneharness really recorded here.
    let notes = machine.p.path().join("notes");
    machine.p.write(
        "notes/llmlint.yml",
        &format!("version: 1\nrules:\n  - {{ name: r, description: \"{RULE}\" }}\n"),
    );
    machine.p.write("notes/a.md", "a\n");
    let sessions = machine.p.path().join("sessions");
    let mut lint = machine.llmlint(&notes);
    lint.arg("a.md").env("LLMLINT_MOCK_HISTORY", &sessions);
    let own = machine.ask(&["history", "run", &recorded(lint)]);
    let session = own["conversations"][0]["session"].as_str().unwrap();

    // A pipe nobody writes to: whoever opened it to read would wait for ever.
    let path = sessions.join("secret");
    if cfg!(unix) {
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
    } else {
        fs::write(&path, "a local secret").unwrap();
    }
    let path = path.to_str().unwrap();
    register(
        &machine,
        &[plugin(
            "other-machine",
            &["--path", path, "--session", session],
        )],
    );

    let spawned = machine.p.path().join("spawned");
    let ask = |args: &[&str]| -> String {
        let mut command = machine.llmlint(machine.p.path());
        command.env("LLMLINT_MOCK_SPAWNLOG", &spawned);
        let out = command
            .args(args)
            .timeout(Duration::from_secs(60))
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let through = ["--discovered-by", "other-machine"];
    let mut all = vec![ask(&["history", "refresh"])];
    for format in ["json", "human"] {
        let format = ["--format", format];
        for question in QUESTIONS {
            all.push(ask(&[&dated(question)[..], &through, &format].concat()));
        }
        for question in [
            &["history", "run", JUDGED][..],
            &["history", "diff", JUDGED],
            &["history", "conversation", JUDGED, "0"],
            &["history", "usage"],
            &["history", "prune", "--keep", "9"],
        ] {
            all.push(ask(&[question, &format].concat()));
        }
    }
    assert_eq!(harness_spawns(&spawned), 0, "oneharness was started");
    let run: Value = serde_json::from_str(&all[5]).unwrap();
    assert_eq!(run["directory"], path);
    assert_eq!(run["conversations"][0]["session"], session);
    let conversation: Value = serde_json::from_str(&all[7]).unwrap();
    let given = document("conversations", &format!("{JUDGED}.0.json"));
    assert_eq!(conversation["records"], given["records"]);
    for answer in &all {
        assert!(!answer.contains("javascript:"), "{answer}");
        assert!(!answer.contains("file://"), "{answer}");
        assert!(!answer.contains("a local secret"), "{answer}");
    }
    // The session itself still reads, as this machine's own.
    let own = machine.ask(&["history", "conversation", own["id"].as_str().unwrap(), "0"]);
    assert!(own["records"].is_array(), "{own:#}");
}

/// A folder the test plugin can give, holding `runs`.
fn folder(machine: &Machine, name: &str, runs: &[Value]) -> PathBuf {
    let folder = machine.p.path().join(name);
    for kind in ["runs", "rule-sets", "diffs", "conversations"] {
        fs::create_dir_all(folder.join(kind)).unwrap();
    }
    for run in runs {
        let file = format!("runs/{}.json", run["id"].as_str().unwrap());
        fs::write(folder.join(file), run.to_string()).unwrap();
    }
    folder
}

/// A run its own machine kept no more than the outcomes of.
#[test]
fn a_run_of_outcomes_alone_is_in_every_answer_and_says_what_was_not_recorded() {
    let machine = Machine::new();
    let mut run = document("runs", &format!("{JUDGED}.json"));
    run["recorded"] = json!("outcomes-only");
    run["rule_set"] = Value::Null;
    run["diff"] = Value::Null;
    // What it adds up to is counted here, whatever it says.
    run["counts"]["pass"] = json!(99);
    run["conversations"] = json!([]);
    for outcome in run["outcomes"].as_array_mut().unwrap() {
        outcome["conversations"] = json!([]);
    }
    let folder = folder(&machine, "documents", &[run.clone()]);
    let started = machine.p.path().join("started");
    let logging = ["--log", started.to_str().unwrap()];
    register(&machine, &[over(&folder, "other-machine", &logging)]);
    machine.ask(&["history", "refresh"]);

    assert_eq!(machine.runs(&SINCE), [JUDGED]);
    let whole = machine.ask(&["history", "run", JUDGED]);
    assert_eq!(whole["recorded"], "outcomes-only");
    assert_eq!(whole["rule_set"], Value::Null);
    assert_eq!(whole["outcomes"], run["outcomes"]);
    let counts = (&whole["counts"]["pass"], &whole["counts"]["fail"]);
    assert_eq!(counts, (&json!(0), &json!(1)));
    let of_rule = dated(&["history", "runs", "--rule", SHARED_RULE]);
    assert_eq!(machine.ask(&of_rule)["rows"][0]["id"], JUDGED);
    // Its outcomes name the rule, and nothing says what the rule was.
    let refused = machine.refusal(&dated(&["history", "rule", SHARED_RULE]));
    assert!(refused.contains("not its definition"), "{refused}");

    // There is nothing to ask the plugin for.
    let diff = machine.ask(&["history", "diff", JUDGED]);
    assert_eq!(diff["unavailable"], "not-recorded");
    assert_eq!(diff["diff"], Value::Null);
    assert_eq!(diff["patch"], Value::Null);
    let refused = machine.refusal(&["history", "conversation", JUDGED, "0"]);
    assert!(refused.contains("has no conversations"), "{refused}");
    assert_eq!(requests(&started).len(), 1);
}

#[test]
fn one_run_reached_several_ways_is_counted_once_and_two_machines_files_stay_two() {
    let machine = Machine::new();
    // Outside any repository, so its rule is this machine's own file.
    machine.p.write(
        "notes/llmlint.yml",
        &format!("version: 1\nrules:\n  - {{ name: links_resolve, description: \"{RULE}\" }}\n"),
    );
    machine.p.write("notes/a.md", "a\n");
    let mut lint = machine.llmlint(&machine.p.path().join("notes"));
    lint.arg("a.md");
    let id = recorded(lint);
    let run = machine.ask(&["history", "run", &id]);
    let source = run["rule_set"]["sources"][0]["id"].as_str().unwrap();
    assert!(source.starts_with("local:"), "{source}");

    // The same run by two other machines, and another of theirs at the same path.
    let mut another = run.clone();
    another["id"] = json!("20260101T000000Z-00000001-00112233445566778899aabb");
    another["timestamp"] = json!("2026-01-01T00:00:00Z");
    let folder = folder(&machine, "shared", &[run.clone(), another]);
    // An id of the older form, given here by an older llmlint and there by the plugin.
    let older = json!({
        "id": OLDER, "timestamp": "2026-06-01T08:15:00Z", "command": "lint", "cwd": "/srv/a",
        "exit_code": 0, "rules": [{"name": "errors_say", "outcome": "pass"}],
    });
    let file = machine.history().join(format!("{OLDER}.json"));
    fs::write(file, older.to_string()).unwrap();
    register(
        &machine,
        &[
            over(&folder, "one", &[]),
            over(&folder, "two", &[]),
            plugin("archive", &[]),
        ],
    );
    machine.ask(&["history", "refresh"]);

    let runs = machine.ask(&dated(QUESTIONS[1]));
    let listed_runs: Vec<(&str, &str)> = runs["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let text = |key: &str| row[key].as_str().unwrap();
            (text("id"), text("discovered_by"))
        })
        .collect();
    let of_archive = format!("archive:{OLDER}");
    assert_eq!(
        listed_runs,
        [
            (id.as_str(), "local"),
            (SCRATCH, "archive"),
            (JUDGED, "archive"),
            (of_archive.as_str(), "archive"),
            (OLDER, "local"),
            // The plugin registered first has it.
            ("20260101T000000Z-00000001-00112233445566778899aabb", "one"),
        ]
    );
    assert_eq!(runs["total"], 6);
    let overview = machine.ask(&dated(QUESTIONS[0]));
    assert_eq!(overview["totals"]["runs"], 6);
    let directory = &run["directory"];
    let there = overview["repositories"].as_array().unwrap().iter();
    let there = there.filter(|row| row["directory"] == *directory).count();
    assert_eq!(there, 2, "{overview:#}");

    let path = source.strip_prefix("local:").unwrap();
    let rules = machine.ask(&dated(QUESTIONS[2]));
    let mut own = listed(&rules);
    own.retain(|id| id.ends_with(&format!("{path}#links_resolve")));
    own.sort_unstable();
    assert_eq!(
        own,
        [
            format!("local:{path}#links_resolve"),
            format!("one:{path}#links_resolve")
        ]
    );
    let theirs = machine.ask(&["history", "rule", own[1], SINCE[0], SINCE[1]]);
    assert_eq!(theirs["total"], 1);
    // Everywhere the run names that rule, by the same id.
    let run = theirs["evaluations"][0]["run"].as_str().unwrap();
    let run = machine.ask(&["history", "run", run]);
    assert_eq!(run["outcomes"][0]["rule_id"], own[1]);
    assert_eq!(run["rule_set"]["rules"][0]["id"], own[1]);
    assert_eq!(run["conversations"][0]["rules"], json!([own[1]]));
}

#[test]
fn a_plugins_runs_are_nobodys_to_remove_and_its_index_goes_with_its_registration() {
    let (machine, own) = machine_with_a_run();
    let alone = machine.ask(&["history", "usage"]);
    let entries = [plugin("other-machine", &[])];
    register(&machine, &entries);
    machine.ask(&["history", "refresh"]);

    let index = index_of(&machine, "other-machine");
    let size: u64 = tree(&index).iter().map(|(_, size)| size).sum();
    let mut usage = machine.ask(&["history", "usage"]);
    assert_eq!(
        usage["discovered"],
        json!([{"name": "other-machine", "bytes": size}])
    );
    usage["discovered"] = json!([]);
    assert_eq!(usage, alone);
    let text = machine.text(&["history", "usage"]);
    assert!(text.contains("other-machine"), "{text}");

    let would = machine.ask(&["history", "prune", "--before", "2100-01-01"]);
    assert_eq!(would["runs"], 1);
    let of_older = format!("other-machine:{OLDER}");
    for named in [JUDGED, &of_older, "other-machine:never-seen"] {
        let refused = machine.refusal(&["history", "prune", "--run", &own, named, "--yes"]);
        assert!(refused.contains("other-machine"), "{refused}");
        assert!(refused.contains("only reads"), "{refused}");
    }
    let query = PruneQuery {
        runs: PruneRuns::Named(vec![JUDGED.to_string().try_into().unwrap()]),
        repository: None,
        mode: true.into(),
    };
    assert!(library(&machine, &entries).prune(&query).is_err());
    assert_eq!(machine.runs(&SINCE).len(), 4);

    // One call that leaves it out answers without it, and keeps what it gave.
    let left_out = |args: &[&str], variable: Option<&str>| {
        let mut command = machine.llmlint(machine.p.path());
        if let Some(list) = variable {
            command.env("LLMLINT_HISTORY_DISCOVERY", list);
        }
        let command = command.args(["history", "runs"]).args(SINCE).args(args);
        let out = command.args(["--format", "json"]).output().unwrap();
        let runs: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(names(&runs), ["local"], "{args:?} {variable:?}");
        assert_eq!(ids(&runs["rows"]), [own.as_str()]);
        assert!(index.exists(), "{args:?} {variable:?}");
    };
    left_out(&["--no-discovery"], None);
    left_out(&[], Some("[]"));
    let by_library = library(&machine, &[]);
    let answers = library_answers(&by_library, None);
    assert_eq!(answers[1]["total"], 1);
    assert_eq!(machine.runs(&SINCE).len(), 4);

    // Out of the config, it is out of the next answer and off the disk.
    register(&machine, &[plugin("another", &[])]);
    assert_eq!(machine.runs(&SINCE), [own.as_str()]);
    let rules = machine.ask(QUESTIONS[2]);
    assert_eq!(listed(&rules), [SHARED_RULE]);
    assert!(!index.exists());
    machine.ask(&["history", "refresh"]);
    assert!(index_of(&machine, "another").exists());
    fs::remove_file(machine.home().join(".llmlint.yml")).unwrap();
    assert_eq!(machine.runs(&SINCE), [own.as_str()]);
    assert!(!machine.history().join("discovery").exists());

    // One given for a call alone is nothing the config could take out.
    let given = plugin("for-a-call", &[]).to_string();
    machine.ask(&["history", "refresh", "--discovery", &given]);
    machine.ask(&["history", "runs"]);
    assert_eq!(
        machine
            .runs(&["--discovery", &given, SINCE[0], SINCE[1]])
            .len(),
        4
    );
}

#[test]
fn a_refresh_takes_up_where_the_last_one_stopped() {
    let machine = Machine::new();
    let run = |file: &str| document("runs", &format!("{file}.json"));
    let folder = folder(&machine, "documents", &[run(OLDER), run(JUDGED)]);
    let started = machine.p.path().join("started");
    let entry = |options: &[&str]| {
        let paged = ["--at-once", "1", "--log", started.to_str().unwrap()];
        over(&folder, "other-machine", &[&paged, options].concat())
    };
    let cursors = || -> Vec<Value> {
        let asked = requests(&started);
        asked.iter().map(|asked| asked["cursor"].clone()).collect()
    };
    let (first, second) = (format!("{OLDER}.json"), format!("{JUDGED}.json"));

    // More than one answer holds is asked for at once, each from the last one's cursor.
    register(&machine, &[entry(&[])]);
    machine.ask(&["history", "refresh"]);
    assert_eq!(cursors(), [Value::Null, json!(first)]);
    assert_eq!(machine.runs(&SINCE).len(), 2);

    // An answer cut short is not taken, nor the cursor moved.
    fs::write(
        folder.join(format!("runs/{SCRATCH}.json")),
        run(SCRATCH).to_string(),
    )
    .unwrap();
    register(&machine, &[entry(&["--as", "cut-short"])]);
    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(state(&refresh, "other-machine")["reason"], "invalid-answer");
    assert_eq!(machine.runs(&SINCE).len(), 2);

    // Only what is new comes, from the cursor last given.
    register(&machine, &[entry(&[])]);
    machine.ask(&["history", "refresh"]);
    assert_eq!(cursors()[2..], [json!(second), json!(second)]);
    let of_older = format!("other-machine:{OLDER}");
    assert_eq!(machine.runs(&SINCE), [SCRATCH, JUDGED, &of_older]);

    // An index that lost an answer keeps the rest, and is made whole again.
    let answers = index_of(&machine, "other-machine").join("answers");
    let (damaged, _) = tree(&answers).remove(0);
    fs::write(damaged, "no longer an answer").unwrap();
    assert_eq!(machine.runs(&SINCE).len(), 2);
    machine.ask(&["history", "refresh"]);
    assert_eq!(cursors()[4], Value::Null);
    assert_eq!(machine.runs(&SINCE).len(), 3);
}

/// The limit of a whole refresh, given from Rust so that no journey waits two
/// minutes for it.
#[test]
fn a_refresh_that_runs_out_of_time_keeps_the_whole_answers_before_it() {
    let machine = Machine::new();
    let entry = |options: &[&str]| {
        [plugin(
            "other-machine",
            &[&["--at-once", "1"], options].concat(),
        )]
    };
    let limits = Limits {
        request: Duration::from_secs(30),
        refresh: Duration::from_secs(5),
    };
    let stopped = library(&machine, &entry(&["--as", "hang-after-first"]))
        .with_discovery_limits(limits)
        .refresh(None)
        .unwrap();
    let stopped = json!(stopped);
    let other = state(&stopped, "other-machine");
    assert_eq!(
        (&other["state"], &other["more"]),
        (&json!("ok"), &json!(true))
    );

    register(&machine, &entry(&[]));
    let of_older = format!("other-machine:{OLDER}");
    assert_eq!(machine.runs(&SINCE), [of_older.as_str()]);
    let text = machine.text(&["history", "runs"]);
    assert!(text.contains("there is more to fetch"), "{text}");

    let refresh = machine.ask(&["history", "refresh"]);
    assert_eq!(state(&refresh, "other-machine")["more"], false);
    assert_eq!(machine.runs(&SINCE).len(), 3);
}

#[test]
fn each_layer_registers_the_same_way_and_replaces_the_one_below() {
    let (machine, _) = machine_with_a_run();
    let shop = machine.repository(
        "shop",
        "https://github.com/acme/shop",
        &[(
            "llmlint.yml",
            &format!("version: 1\nrules:\n  - {{ name: r, description: \"{RULE}\" }}\n"),
        )],
    );
    let outside = TempDir::new().unwrap();
    let entry = |name: &str| plugin(name, &[]);
    let config = machine.home().join(".llmlint.yml");
    let run = |directory: &Path, variable: Option<&Value>, args: &[&str]| {
        let mut command = machine.llmlint(directory);
        if let Some(list) = variable {
            command.env("LLMLINT_HISTORY_DISCOVERY", list.to_string());
        }
        let out = command.args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let ask = |directory: &Path, variable: Option<&Value>, args: &[&str]| -> Value {
        let args = [args, &["--format", "json"]].concat();
        serde_json::from_str(&run(directory, variable, &args)).unwrap()
    };

    let name = "other-machine";
    let flag = entry(name).to_string();
    let list = json!([entry(name)]);
    ask(
        outside.path(),
        None,
        &["history", "refresh", "--discovery", &flag],
    );
    let mut by_layer = Vec::new();
    for directory in [&shop.path, outside.path()] {
        for question in QUESTIONS {
            let question = dated(question);
            let by_flag = [&question[..], &["--discovery", &flag]].concat();
            let by_flag = ask(directory, None, &by_flag);
            assert_eq!(names(&by_flag), ["local", name]);
            assert_eq!(ask(directory, Some(&list), &question), by_flag);
            register(&machine, &[entry(name)]);
            assert_eq!(ask(directory, None, &question), by_flag);
            fs::remove_file(&config).unwrap();
            // Taking it out of the config also took what it gave.
            assert_eq!(names(&ask(directory, None, &question)), ["local"]);
            ask(directory, Some(&list), &["history", "refresh"]);
            by_layer.push(by_flag);
        }
    }
    let without = |answers: &[Value]| -> Vec<Value> {
        let mut answers = answers.to_vec();
        for answer in &mut answers {
            answer.as_object_mut().unwrap().remove("discovery");
        }
        answers
    };
    let by_library = library_answers(&library(&machine, &[entry(name)]), None);
    assert_eq!(without(&by_library), without(&by_layer[..4]));
    assert_eq!(without(&by_library), without(&by_layer[4..]));

    // Each layer replaces the whole list below it, or says `local` alone.
    register(&machine, &[entry("by-config"), entry("also")]);
    let by_variable = json!([entry("by-variable")]);
    let none = json!([]);
    let question = ["history", "runs"];
    let discovered = |variable: Option<&Value>, more: &[&str]| -> Vec<String> {
        let answer = ask(outside.path(), variable, &[&question, more].concat());
        names(&answer).into_iter().map(String::from).collect()
    };
    assert_eq!(discovered(None, &[]), ["local", "by-config", "also"]);
    assert_eq!(
        discovered(Some(&by_variable), &[]),
        ["local", "by-variable"]
    );
    assert_eq!(discovered(Some(&none), &[]), ["local"]);
    let (one, two) = (entry("one").to_string(), entry("two").to_string());
    let flags = ["--discovery", &one, "--discovery", &two];
    assert_eq!(
        discovered(Some(&by_variable), &flags),
        ["local", "one", "two"]
    );
    assert_eq!(
        discovered(Some(&by_variable), &["--no-discovery"]),
        ["local"]
    );
    let both = ["history", "runs", "--no-discovery", "--discovery", &one];
    let refused = machine.refusal(&both);
    assert!(refused.contains("cannot be used with"), "{refused}");
    // A variable that is set to nothing says nothing.
    let mut empty = machine.llmlint(outside.path());
    empty.env("LLMLINT_HISTORY_DISCOVERY", "").args(question);
    let empty = empty.args(["--format", "json"]).output().unwrap();
    let empty: Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(names(&empty), ["local", "by-config", "also"]);
    register(&machine, &[]);
    assert_eq!(discovered(None, &[]), ["local"]);

    // And a person can ask which one said so, wherever they stand.
    register(&machine, &[entry("by-config")]);
    let of = ["where", "history.discovery"];
    for directory in [&shop.path, outside.path()] {
        let said = run(directory, None, &of);
        assert_eq!(said.trim(), config.display().to_string());
        let said = run(directory, Some(&none), &of);
        assert_eq!(said.trim(), "env:LLMLINT_HISTORY_DISCOVERY");
        let sources: Value =
            serde_json::from_str(&run(directory, None, &["config", "--sources"])).unwrap();
        assert_eq!(
            sources["sources"]["settings"]["history.discovery"],
            config.display().to_string()
        );
        let set = &sources["config"]["history"]["discovery"];
        assert_eq!(set[0]["name"], "by-config");
    }
    fs::remove_file(&config).unwrap();
    let mut unset = machine.llmlint(&shop.path);
    let unset = unset.args(of).output().unwrap();
    let said = String::from_utf8_lossy(&unset.stderr);
    assert!(said.contains("default applies"), "{said}");
}

/// `llmlint history` with no question lists the records of this machine's own runs.
#[test]
fn the_listing_of_own_records_takes_the_flags_and_asks_no_plugin() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let entry = plugin("other-machine", &["--log", started.to_str().unwrap()]);
    let entry = entry.to_string();
    let own = machine.text(&["history"]);
    assert!(!own.is_empty());
    assert_eq!(machine.text(&["history", "--discovery", &entry]), own);
    assert_eq!(machine.text(&["history", "--no-discovery"]), own);
    assert!(!started.exists());
    let refused = machine.refusal(&["history", "--discovery", "{nope"]);
    assert!(refused.contains("from --discovery"), "{refused}");

    // A refresh that is also told to refresh first asks once.
    let twice = ["history", "refresh", "--refresh", "--discovery", &entry];
    machine.ask(&twice);
    assert_eq!(requests(&started).len(), 1);
}

#[test]
fn a_repository_or_a_shared_rule_set_registers_nothing() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let entry = plugin("planted", &["--log", started.to_str().unwrap()]);
    let planted = format!("history:\n  discovery:\n    - {entry}\n");
    let rules = format!("rules:\n  - {{ name: r, description: \"{RULE}\" }}\n");
    machine
        .p
        .write("own/llmlint.yml", &format!("{rules}{planted}"));
    machine.p.write("own/a.md", "a\n");
    machine
        .p
        .write("shared/rules.yml", &format!("version: 1\n{rules}{planted}"));
    machine
        .p
        .write("user/llmlint.yml", "plugins: [\"../shared/rules.yml\"]\n");
    machine.p.write("user/a.md", "a\n");
    for (directory, file, line) in [
        ("own", "own/llmlint.yml", 5),
        ("user", "shared/rules.yml", 6),
    ] {
        for args in [
            &["history", "runs", "--refresh"][..],
            &["history", "refresh"],
            &["history"],
            &["a.md"],
            &["config"],
            &["where", "history.discovery"],
            &["validate"],
        ] {
            let mut command = machine.llmlint(&machine.p.path().join(directory));
            let out = command.args(args).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
            let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
            assert!(
                said.contains(&format!("{file}, line {line}")),
                "{args:?}: {said}"
            );
            assert!(said.contains("user-level config"), "{args:?}: {said}");
            assert!(said.contains("home directory"), "{args:?}: {said}");
        }
    }
    assert!(!started.exists(), "a planted program was started");

    // The user's own is no repository's, also where the command is run in it.
    let config = format!("{rules}{planted}");
    fs::write(machine.home().join(".llmlint.yml"), config).unwrap();
    let mut command = machine.llmlint(&machine.home());
    let out = command.args(["history", "refresh"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(requests(&started).len(), 1);
}

#[test]
fn a_program_gets_its_arguments_as_written_and_only_the_variables_it_names() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let written = "$(touch planted); `id` | cat > \"planted\" & * ~ $HOME";
    let mut entry = plugin(
        "other-machine",
        &["--log", started.to_str().unwrap(), "--echo", written],
    );
    entry["env"] = json!(["ARCHIVE_TOKEN"]);
    register(&machine, &[entry]);
    let secret = "a-value-nobody-may-see";
    let ask = |token: Option<&str>, args: &[&str]| -> String {
        let mut command = machine.llmlint(machine.p.path());
        command
            .env("SOMEBODY_ELSES_TOKEN", "not-for-it")
            // No part of a locale, however it is named.
            .env("LC_OWN", "not-for-it")
            .env("LC_ALL", "C");
        if let Some(token) = token {
            command.env("ARCHIVE_TOKEN", token);
        }
        let out = command.args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap()
    };

    // Named and not set, it is told so by name, and the program is not started.
    let refresh: Value =
        serde_json::from_str(&ask(None, &["history", "refresh", "--format", "json"])).unwrap();
    let other = state(&refresh, "other-machine");
    assert_eq!(other["reason"], "config");
    assert_eq!(other["missing_env"], json!(["ARCHIVE_TOKEN"]));
    assert!(!started.exists());
    let text = ask(None, &["history", "runs"]);
    assert!(text.contains("not set: ARCHIVE_TOKEN"), "{text}");

    let mut said = ask(Some(secret), &["history", "refresh"]);
    for args in [
        &["history", "runs", "--format", "json"][..],
        &["history", "diff", JUDGED],
        &["config", "--sources"],
    ] {
        said.push_str(&ask(Some(secret), args));
    }
    assert!(!said.contains(secret), "{said}");
    assert!(!kept(&machine.history()).contains(secret));

    let first = &log(&started)[0];
    let arguments = first["arguments"].as_array().unwrap();
    assert_eq!(arguments.last().unwrap(), written);
    let environment = first["environment"].as_object().unwrap();
    assert_eq!(environment["ARCHIVE_TOKEN"], secret);
    assert_eq!(environment["LC_ALL"], "C");
    assert_eq!(environment["HOME"], machine.home().display().to_string());
    // It stands in the user's home, not in the repository the question was asked from.
    let stands = first["directory"].as_str().unwrap();
    assert_eq!(
        fs::canonicalize(stands).unwrap(),
        fs::canonicalize(machine.home()).unwrap()
    );
    let seen: BTreeSet<&str> = environment.keys().map(String::as_str).collect();
    let known = [
        "ARCHIVE_TOKEN",
        "PATH",
        "HOME",
        "LANG",
        "LANGUAGE",
        "LC_ALL",
    ];
    for name in seen {
        let system = cfg!(windows) || (cfg!(target_os = "macos") && name.starts_with("__CF_"));
        assert!(
            known.contains(&name) || (name.starts_with("LC_") && name != "LC_OWN") || system,
            "it sees {name}"
        );
        assert_ne!(name, "SOMEBODY_ELSES_TOKEN");
        assert!(!name.starts_with("LLMLINT_"), "it sees {name}");
    }
    assert!(!machine.home().join("planted").exists());
    assert!(!machine.p.path().join("planted").exists());
}

#[test]
fn a_malformed_entry_is_refused_by_the_layer_it_is_in_and_repeats_no_value() {
    let machine = Machine::new();
    let secret = "s3cret-value";
    let good = json!({"name": "good", "command": [NO_PROGRAM]});
    let entry = |members: Value| {
        let mut entry = good.clone();
        for (name, member) in members.as_object().unwrap() {
            entry[name] = member.clone();
        }
        entry
    };
    let mut unnamed = good.clone();
    unnamed.as_object_mut().unwrap().remove("name");
    for (bad, said) in [
        (unnamed, "needs a `name`"),
        (entry(json!({"name": 5})), "`name` must be text"),
        (entry(json!({"name": "Not_One"})), "lower-case letters"),
        (entry(json!({"name": ""})), "lower-case letters"),
        (entry(json!({"name": "local"})), "this machine's own"),
        (entry(json!({"name": "https"})), "read as addresses"),
        (entry(json!({"name": "http"})), "read as addresses"),
        (entry(json!({"name": "file"})), "read as addresses"),
        (entry(json!({"name": "c"})), "Windows drive"),
        (entry(json!({"command": []})), "names no program"),
        (entry(json!({"command": secret})), "a list of texts"),
        (
            entry(json!({"command": ["./program", secret]})),
            "absolute path",
        ),
        (entry(json!({"command": ["~/program"]})), "absolute path"),
        (
            entry(json!({"command": [NO_PROGRAM, "b\u{0}c"]})),
            "NUL character",
        ),
        (
            entry(json!({"env": [format!("A_TOKEN={secret}")]})),
            "never a value",
        ),
        (
            entry(json!({"env": format!("A_TOKEN={secret}")})),
            "variables' names",
        ),
        (
            entry(json!({"env": {"A_TOKEN": secret}})),
            "variables' names",
        ),
        (entry(json!({"token": secret})), "\"token\""),
        (json!(secret), "an entry holds"),
        (good.clone(), "two plugins are named good"),
    ] {
        let in_config = [good.clone(), bad.clone()]
            .map(|e| format!("    - {e}\n"))
            .concat();
        let config = format!("history:\n  discovery:\n{in_config}");
        fs::write(machine.home().join(".llmlint.yml"), config).unwrap();
        let by_config = machine.refusal(&["history", "runs"]);
        assert!(by_config.contains(".llmlint.yml, line 4"), "{by_config}");
        fs::remove_file(machine.home().join(".llmlint.yml")).unwrap();

        let mut command = machine.llmlint(machine.p.path());
        let list = json!([good, bad]).to_string();
        command.env("LLMLINT_HISTORY_DISCOVERY", list);
        let out = command.args(["history", "runs"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        let by_variable = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(
            by_variable.contains("LLMLINT_HISTORY_DISCOVERY"),
            "{by_variable}"
        );

        let flags = [good.to_string(), bad.to_string()];
        let [first, second] = &flags;
        let args = [
            "history",
            "runs",
            "--discovery",
            first,
            "--discovery",
            second,
        ];
        let by_flag = machine.refusal(&args);
        assert!(by_flag.contains("from --discovery"), "{by_flag}");
        for refusal in [by_config, by_variable, by_flag] {
            assert!(refusal.contains(said), "{bad}: {refusal}");
            assert!(!refusal.contains(secret), "{refusal}");
        }
    }
    let refused = machine.refusal(&["history", "runs", "--discovery", "{nope"]);
    assert!(
        refused.contains("no JSON") && refused.contains("--discovery"),
        "{refused}"
    );
    let mut lists: Vec<std::ffi::OsString> = vec!["{}".into(), "nope".into()];
    // Only Unix lets a variable hold what is no text.
    if cfg!(unix) {
        lists.push(no_text());
    }
    for list in lists {
        let mut command = machine.llmlint(machine.p.path());
        command.env("LLMLINT_HISTORY_DISCOVERY", &list);
        let out = command.args(["history", "runs"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{list:?}: {out:?}");
    }

    // A config that is no YAML, or wrong beside its entries, repeats none of them.
    let env = format!("env: [\"A_TOKEN={secret}\"]");
    for config in [
        format!("history:\n  discovery:\n    - {{name: a-b, {env}\n  nope: ["),
        format!("rationales: [1]\nhistory:\n  discovery: [] # {env}\n"),
    ] {
        fs::write(machine.home().join(".llmlint.yml"), &config).unwrap();
        let mut command = machine.llmlint(&machine.home());
        let out = command.arg("config").output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(
            said.contains(".llmlint.yml") && !said.contains(secret),
            "{said}"
        );
    }
    // Nor does a question take one for naming no plugin, however the key is spelled.
    for key in ["discovery", r#""disco\u0076ery""#] {
        let config = format!("history:\n  {key}:\n    - {{name: a-b, {env}\n  nope: [");
        fs::write(machine.home().join(".llmlint.yml"), config).unwrap();
        let refused = machine.refusal(&["history", "runs"]);
        assert!(
            refused.contains(".llmlint.yml") && !refused.contains(secret),
            "{key}: {refused}"
        );
    }
    // One broken elsewhere, naming no plugin, leaves past runs readable as ever.
    fs::write(machine.home().join(".llmlint.yml"), "rules: {{{\n").unwrap();
    assert_eq!(names(&machine.ask(&["history", "runs"])), ["local"]);
}

/// An environment variable's value that is no UTF-8 text, on Unix.
fn no_text() -> std::ffi::OsString {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStringExt::from_vec(b"[]\xff".to_vec());
    #[cfg(not(unix))]
    unreachable!("asked for on Unix alone")
}

/// The document `llmlint schema <name>` prints takes, asked of the binary.
fn schema(machine: &Machine, name: &str) -> jsonschema::Validator {
    let schema: Value = serde_json::from_str(&machine.text(&["schema", name])).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

/// What the test plugin itself writes when given `request`.
fn answer_to(request: &Value, options: &[&str]) -> Value {
    let entry = plugin("other-machine", options);
    let command = entry["command"].as_array().unwrap();
    let mut command = command.iter().map(|part| part.as_str().unwrap());
    let mut child = std::process::Command::new(command.next().unwrap())
        .args(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), "{request}").unwrap();
    serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn both_sides_keep_to_the_printed_schemas_and_ignore_what_they_do_not_know() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let logging = ["--log", started.to_str().unwrap()];
    register(&machine, &[plugin("other-machine", &logging)]);
    machine.ask(&["history", "refresh"]);
    let read = |machine: &Machine| {
        let mut all = told(machine);
        all.push(machine.ask(&["history", "run", JUDGED]));
        all.push(machine.ask(&["history", "diff", JUDGED]));
        all.push(machine.ask(&["history", "conversation", JUDGED, "0"]));
        all
    };
    let plain = read(&machine);

    let (request, answer) = (
        schema(&machine, "discovery-request"),
        schema(&machine, "discovery-answer"),
    );
    let asked = requests(&started);
    assert_eq!(asked.len(), 3, "a refresh, a diff and a conversation");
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
    for no_request in [
        Value::Null,
        json!({"schema_version": 2, "request": "discover", "cursor": null}),
        json!({"schema_version": 1, "request": "discover", "cursor": ""}),
        json!({"schema_version": 1, "request": "write", "cursor": null}),
        json!({"schema_version": 1, "request": "read", "run": "", "what": "diff", "index": null}),
        json!({"schema_version": 1, "request": "read", "run": JUDGED, "what": "conversation", "index": -1}),
    ] {
        assert!(!request.is_valid(&no_request), "{no_request}");
        let given = answer_to(&no_request, &[]);
        assert_eq!(given["error"]["kind"], "config", "{no_request}");
    }

    // The same with members nobody declared, everywhere: read as it is without them.
    let (machine, _) = machine_with_a_run();
    register(&machine, &[plugin("other-machine", &["--grown"])]);
    machine.ask(&["history", "refresh"]);
    let grown = read(&machine);
    // The two machines' own runs differ in their ids alone.
    let own = |answers: &[Value]| answers[1]["rows"][0]["id"].as_str().unwrap().to_string();
    let (theirs, ours) = (own(&grown), own(&plain));
    for (grown, plain) in grown.iter().zip(&plain) {
        let text = grown.to_string().replace(&theirs, &ours);
        let grown: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(times_aside(&grown), times_aside(plain));
    }
}

/// `document` without when this machine's own run was, which no two seeds share.
fn times_aside(document: &Value) -> Value {
    let mut document = document.clone();
    fn clear(value: &mut Value) {
        match value {
            Value::Object(members) => {
                for (name, member) in members {
                    let when = [
                        "timestamp",
                        "last_run",
                        "last_evaluated",
                        "last_seen",
                        "first_seen",
                    ];
                    match when.contains(&name.as_str()) {
                        true => *member = Value::Null,
                        false => clear(member),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(clear),
            _ => {}
        }
    }
    clear(&mut document);
    document
}

/// What `llmlint history <args> --format json` prints, and what it says beside that.
#[cfg(unix)]
fn ask_aloud(machine: &Machine, args: &[&str]) -> (Value, String) {
    let mut command = machine.llmlint(machine.p.path());
    let out = command.arg("history").args(args).args(["--format", "json"]);
    let out = out.output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    (
        serde_json::from_slice(&out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn a_plugins_later_word_on_a_run_or_a_repositorys_rules_replaces_its_earlier() {
    let machine = Machine::new();
    let mut run = document("runs", &format!("{JUDGED}.json"));
    let folder = folder(&machine, "documents", &[run.clone()]);
    let rules = |file: &str| {
        let set = document("rule-sets", "archive.json");
        let set = set.to_string().replace("dates_carry_a_zone", file);
        fs::write(folder.join("rule-sets/archive.json"), set).unwrap();
    };
    rules("first_rule");
    register(&machine, &[over(&folder, "other-machine", &[])]);
    machine.ask(&["history", "refresh"]);
    let archived = |machine: &Machine| -> Vec<String> {
        let rules = machine.ask(&[
            "history",
            "rules",
            "--repository",
            "github.com/acme/archive",
        ]);
        listed(&rules).into_iter().map(String::from).collect()
    };
    assert_eq!(
        archived(&machine),
        ["github.com/acme/archive/llmlint.yml#first_rule"]
    );

    rules("second_rule");
    run["labels"] = json!({"branch": "corrected"});
    // Its file sorts after the cursor, which is how this plugin finds what is new.
    fs::write(folder.join("runs/corrected.json"), run.to_string()).unwrap();
    machine.ask(&["history", "refresh"]);
    assert_eq!(
        archived(&machine),
        ["github.com/acme/archive/llmlint.yml#second_rule"]
    );
    let runs = machine.ask(&dated(QUESTIONS[1]));
    assert_eq!(runs["total"], 1);
    assert_eq!(runs["rows"][0]["labels"]["branch"], "corrected");

    // Rules of no repository are told apart by the file that declares them.
    let own = |file: &str, rule: &str| {
        let mut set = document("rule-sets", "archive.json");
        set["repository"] = Value::Null;
        let set = set.to_string();
        let set = set.replace(
            "github.com/acme/archive/llmlint.yml",
            &format!("local:/srv/{file}"),
        );
        let set = set.replace("dates_carry_a_zone", rule);
        fs::write(folder.join("rule-sets").join(file), set).unwrap();
    };
    own("one.json", "before");
    own("two.json", "beside");
    machine.ask(&["history", "refresh"]);
    own("one.json", "after");
    machine.ask(&["history", "refresh"]);
    let rules = machine.ask(&dated(QUESTIONS[2]));
    let mut own: Vec<&str> = listed(&rules);
    own.retain(|id| id.starts_with("other-machine:"));
    own.sort_unstable();
    assert_eq!(
        own,
        [
            "other-machine:/srv/one.json#after",
            "other-machine:/srv/two.json#beside"
        ]
    );
}

#[test]
fn an_answer_that_contradicts_itself_is_refused_whole() {
    let conversation = format!("{JUDGED}.0.json");
    for alter in [
        |run: &mut Value| run["outcomes"][0]["conversations"] = json!([4]),
        // Another of its rules was judged in the second conversation.
        |run: &mut Value| {
            let mut rule = run["rule_set"]["rules"][0].clone();
            let id = SHARED_RULE.replace("errors_say", "another");
            (rule["id"], rule["name"]) = (json!(id), json!("another"));
            run["rule_set"]["rules"].as_array_mut().unwrap().push(rule);
            let mut conversation = run["conversations"][0].clone();
            conversation["rules"] = json!([id]);
            let conversations = run["conversations"].as_array_mut().unwrap();
            conversations.push(conversation);
            run["outcomes"][0]["conversations"] = json!([0, 1]);
        },
        |run: &mut Value| run["outcomes"][0]["rule_id"] = json!(UNJUDGED_RULE),
        |run: &mut Value| {
            let again = run["outcomes"][0].clone();
            run["outcomes"].as_array_mut().unwrap().push(again);
        },
        |run: &mut Value| run["conversations"][0]["rules"] = json!([UNJUDGED_RULE]),
        |run: &mut Value| {
            let again = run["rule_set"]["rules"][0].clone();
            let rules = run["rule_set"]["rules"].as_array_mut().unwrap();
            rules.push(again);
        },
        // A rule's id is its source's and its name.
        |run: &mut Value| run["rule_set"]["rules"][0]["name"] = json!("another"),
        |run: &mut Value| {
            run["rule_set"]["rules"][0]["source"]["id"] = json!("local:/srv/a.yml");
        },
        // One file of its machine, written two ways, holds one rule of a name.
        |run: &mut Value| {
            let rules = run["rule_set"]["rules"].as_array_mut().unwrap();
            for source in ["local:/srv/a.yml", "file:///srv/a.yml"] {
                let mut rule = rules[0].clone();
                rule["id"] = json!(format!("{source}#errors_say"));
                rule["source"]["id"] = json!(source);
                rules.push(rule);
            }
        },
    ] {
        let machine = Machine::new();
        let mut run = document("runs", &format!("{JUDGED}.json"));
        alter(&mut run);
        let folder = folder(&machine, "documents", &[run]);
        register(&machine, &[over(&folder, "other-machine", &[])]);
        let refresh = machine.ask(&["history", "refresh"]);
        let other = state(&refresh, "other-machine");
        assert_eq!(other["reason"], "invalid-answer");
        assert_eq!(other["last_reached"], Value::Null);
        assert_eq!(machine.runs(&SINCE), Vec::<String>::new());
    }

    // As is one whose envelope is not what it must be.
    let machine = Machine::new();
    for answer in [
        json!({"runs": [], "rule_sets": [], "cursor": null, "more": false}),
        json!({"schema_version": "1", "runs": [], "rule_sets": [], "cursor": null, "more": false}),
        json!({"schema_version": 1, "runs": [], "rule_sets": [], "more": false}),
        json!({"schema_version": 1, "runs": [], "rule_sets": [], "cursor": 4, "more": false}),
        json!({"schema_version": 1, "runs": [], "rule_sets": [], "cursor": null}),
        json!({"schema_version": 1, "runs": [], "rule_sets": [], "cursor": null, "more": "no"}),
        json!({"schema_version": 1, "runs": [], "cursor": null, "more": false}),
        json!({"schema_version": 1, "error": {"kind": "tired", "retry_after_seconds": null}}),
        json!({"schema_version": 1, "error": null}),
        json!([]),
    ] {
        let exactly = ["--answer", &answer.to_string()];
        register(&machine, &[plugin("other-machine", &exactly)]);
        let refresh = machine.ask(&["history", "refresh"]);
        let other = state(&refresh, "other-machine");
        assert_eq!(other["reason"], "invalid-answer", "{answer}");
    }

    // The text behind a run is held to the run asked about, and to its own form.
    let machine = Machine::new();
    let run = document("runs", &format!("{JUDGED}.json"));
    let folder = folder(&machine, "documents", &[run]);
    register(&machine, &[over(&folder, "other-machine", &[])]);
    machine.ask(&["history", "refresh"]);
    let answers = |options: &[&str]| -> Value {
        register(&machine, &[over(&folder, "other-machine", options)]);
        let answer = machine.ask(&["history", "conversation", JUDGED, "0"]);
        assert_eq!(answer["records"], Value::Null);
        answer["unavailable"].clone()
    };
    let mut given = document("conversations", &conversation);
    let whole = given["records"].clone();
    for (records, unavailable, expected) in [
        (Value::Null, json!("missing"), "missing"),
        (json!([]), Value::Null, "unreadable"),
        (json!(["no record"]), Value::Null, "unreadable"),
        (whole.clone(), json!("missing"), "unreadable"),
        (Value::Null, Value::Null, "unreadable"),
    ] {
        given["records"] = records;
        given["unavailable"] = unavailable;
        let file = folder.join("conversations").join(&conversation);
        fs::write(file, given.to_string()).unwrap();
        assert_eq!(answers(&[]), expected, "{given}");
    }
    given["records"] = whole;
    given["unavailable"] = Value::Null;
    let file = folder.join("conversations").join(&conversation);
    fs::write(file, given.to_string()).unwrap();
    let mut diff = document("diffs", &format!("{JUDGED}.json"));
    let file = folder.join(format!("diffs/{JUDGED}.json"));
    let refused = || {
        let diff = machine.ask(&["history", "diff", JUDGED]);
        assert_eq!(diff["unavailable"], "unreadable");
        assert_eq!(diff["patch"], Value::Null);
    };
    fs::write(&file, diff.to_string()).unwrap();
    assert_eq!(answers(&["--as", "of-another"]), "unreadable");
    refused();
    register(&machine, &[over(&folder, "other-machine", &[])]);
    diff["unavailable"] = json!("missing");
    fs::write(&file, diff.to_string()).unwrap();
    refused();
    // The run judged a change, so an answer that knows of none is not about it.
    (diff["unavailable"], diff["diff"]) = (Value::Null, Value::Null);
    fs::write(&file, diff.to_string()).unwrap();
    refused();

    // A record in a form unknown here, and one with events, are both shown to a person.
    let shown = |record: Value| -> String {
        let mut given = given.clone();
        given["records"] = json!([record]);
        let file = folder.join("conversations").join(&conversation);
        fs::write(file, given.to_string()).unwrap();
        machine.text(&["history", "conversation", JUDGED, "0"])
    };
    let unknown = shown(json!({"harness": "claude-code", "said": "in a later form"}));
    assert!(unknown.contains("in a later form"), "{unknown}");
    let events = json!([{"tool": "Read", "input": "src/import.py"}]);
    let read = shown(json!({"prompt": "Judge.", "events": events, "text": "It fails."}));
    let at = |text: &str| {
        let found = read.find(text);
        found.unwrap_or_else(|| panic!("no {text}: {read}"))
    };
    assert!(at("Judge.") < at("src/import.py") && at("src/import.py") < at("It fails."));
}

/// Set every address in `value`, or read what they are.
fn addresses(value: &mut Value, each: &mut impl FnMut(&mut Value)) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                match name == "url" || name.ends_with("_url") {
                    true => each(member),
                    false => addresses(member, each),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| addresses(item, each)),
        _ => {}
    }
}

/// Addresses are built from facts; only where none can be does a plugin's own stay.
#[test]
fn an_address_a_plugin_gives_stands_only_where_none_can_be_built() {
    const BUILT: &str = "https://built.example.com/page";
    /// Knows the page of each request that is `known`.
    struct Pages {
        known: fn(&LinkRequest) -> bool,
    }
    impl LinkResolver for Pages {
        fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
            let page = || Url::try_from(BUILT.to_string()).unwrap();
            let pages = requests.iter().map(|r| (self.known)(r).then(page));
            Ok(pages.collect())
        }
    }
    let machine = Machine::new();
    let mut run = document("runs", &format!("{JUDGED}.json"));
    let folder = folder(&machine, "documents", &[run.clone()]);
    let entries = [over(&folder, "other-machine", &[])];
    let ask = |known: fn(&LinkRequest) -> bool| {
        let history = library(&machine, &entries).with_links(Pages { known });
        history.refresh(None).unwrap();
        let run = history.run(&JUDGED.parse().unwrap()).unwrap();
        let mut answers = library_answers(&history, None);
        answers.push(json!(run.document));
        answers
    };

    // As the plugin has it: an address for the place that overrides the rule alone.
    let its_own = run["rule_set"]["rules"][0]["overrides"][0].clone();
    assert!(its_own["url"].is_string() && its_own["source"]["url"].is_string());
    let overridden = |answers: &[Value]| {
        let run = answers.last().unwrap();
        run["rule_set"]["rules"][0]["overrides"][0].clone()
    };
    let commits = ask(|request| matches!(request, LinkRequest::Commit { .. }));
    assert_eq!(overridden(&commits), its_own);
    let run_of_commits = commits.last().unwrap();
    assert_eq!(run_of_commits["diff"]["head_url"], BUILT);
    assert_eq!(run_of_commits["diff"]["compare_url"], Value::Null);
    assert_eq!(run_of_commits["rule_set"]["rules"][0]["url"], Value::Null);
    let files = ask(|request| matches!(request, LinkRequest::File { .. }));
    assert_eq!(overridden(&files)["url"], BUILT);
    assert_eq!(overridden(&files)["source"]["url"], BUILT);

    // With one everywhere, each stands or falls by whether its own can be built.
    let given = "http://given.example.com/page";
    addresses(&mut run, &mut |address| *address = json!(given));
    // Its file sorts after the cursor, which is how this plugin finds what is new.
    fs::write(folder.join("runs/addressed.json"), run.to_string()).unwrap();
    for (known, expected) in [
        ((|_| false) as fn(&LinkRequest) -> bool, given),
        (|_| true, BUILT),
    ] {
        for (at, mut answer) in ask(known).into_iter().enumerate() {
            let mut found = 0;
            addresses(&mut answer, &mut |address| {
                assert_eq!(*address, expected, "answer {at}");
                found += 1;
            });
            // An overview names repositories, which have no address.
            assert_eq!(found > 0, at > 0, "answer {at}");
        }
    }
}

#[test]
fn an_index_is_whole_whatever_happens_to_it() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let paged = ["--at-once", "1", "--log", started.to_str().unwrap()];
    register(&machine, &[plugin("other-machine", &paged)]);

    // Refreshes that race for it take each answer once between them.
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| machine.ask(&["history", "refresh"]));
        }
    });
    assert_eq!(machine.runs(&SINCE).len(), 4);
    machine.ask(&["history", "refresh"]);
    let last = requests(&started).pop().unwrap();
    assert_eq!(last["cursor"], format!("{SCRATCH}.json"));
    assert_eq!(machine.runs(&SINCE).len(), 4);

    // One whose standing is lost reads as never asked, and the next refresh mends it.
    let index = index_of(&machine, "other-machine");
    fs::write(index.join("standing.json"), "{torn").unwrap();
    let runs = machine.ask(&dated(QUESTIONS[1]));
    assert_eq!(state(&runs, "other-machine")["reason"], "not-yet-reached");
    assert_eq!(runs["total"], 1);
    machine.ask(&["history", "refresh"]);
    assert_eq!(machine.runs(&SINCE).len(), 4);

    // More, and no cursor to get it by, is asked for once and said.
    fs::write(&started, "").unwrap();
    let stuck = ["--as", "stuck", "--log", started.to_str().unwrap()];
    register(&machine, &[plugin("stuck", &stuck)]);
    for refreshes in 1..=2 {
        let refresh = machine.ask(&["history", "refresh"]);
        let stuck = state(&refresh, "stuck");
        assert_eq!(
            (&stuck["state"], &stuck["more"]),
            (&json!("ok"), &json!(true))
        );
        let asked = requests(&started);
        assert_eq!(asked.len(), refreshes);
        assert_eq!(asked[refreshes - 1]["cursor"], Value::Null);
        assert_eq!(machine.runs(&SINCE).len(), 4);
        // The same answer again takes no more room.
        assert_eq!(tree(&index_of(&machine, "stuck").join("answers")).len(), 1);
    }
}

/// What this account may not write, it still answers from. Unix's alone, whose modes
/// say who may write a directory.
#[cfg(unix)]
#[test]
fn an_index_nobody_may_write_still_answers_and_says_what_was_not_kept() {
    use std::os::unix::fs::PermissionsExt;
    let (machine, _) = machine_with_a_run();
    register(
        &machine,
        &[plugin(
            "other-machine",
            &["--at-once", "1", "--as", "stuck"],
        )],
    );
    machine.ask(&["history", "refresh"]);
    let before = answers(&machine);
    let index = index_of(&machine, "other-machine");
    let allow = |mode: u32| {
        fs::set_permissions(&index, fs::Permissions::from_mode(mode)).unwrap();
        fs::set_permissions(index.join("answers"), fs::Permissions::from_mode(mode)).unwrap();
    };

    allow(0o500);
    register(&machine, &[plugin("other-machine", &["--as", "auth"])]);
    // A writer opens the lock first, which is there already.
    let lock = index.join("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o400)).unwrap();
    let (refresh, said) = ask_aloud(&machine, &["refresh"]);
    assert!(
        said.contains("other-machine") && said.contains("could not be kept"),
        "{said}"
    );
    assert_eq!(refresh["discovery"], before[0]["discovery"]);
    assert_eq!(answers(&machine), before);

    // One that cannot be removed is out of the answers, and tried again.
    fs::remove_file(machine.home().join(".llmlint.yml")).unwrap();
    let (runs, said) = ask_aloud(&machine, &["runs"]);
    assert_eq!(names(&runs), ["local"]);
    assert!(said.contains("still kept"), "{said}");
    assert!(index.exists());
    allow(0o700);
    let (_, said) = ask_aloud(&machine, &["runs"]);
    assert_eq!(said, "");
    assert!(!index.exists());
}

/// With no home there is no directory of the user's to start a program in, and the
/// caller's own may be anybody's.
#[test]
fn without_a_home_no_program_is_started() {
    let (machine, _) = machine_with_a_run();
    let started = machine.p.path().join("started");
    let entry = plugin("other-machine", &["--log", started.to_str().unwrap()]);
    let nowhere = machine.p.path().join("nowhere");
    let mut command = machine.llmlint(machine.p.path());
    command.env("HOME", &nowhere).env("USERPROFILE", &nowhere);
    let entry = entry.to_string();
    let args = [
        "history",
        "refresh",
        "--format",
        "json",
        "--discovery",
        &entry,
    ];
    let out = command.args(args).output().unwrap();
    let refresh: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(state(&refresh, "other-machine")["reason"], "not-started");
    assert!(!started.exists());
}

/// The README's worked example, done as it says.
#[test]
fn the_readmes_example_is_the_committed_plugin_and_works_as_written() {
    let readme = include_str!("../../README.md");
    let (_, section) = readme
        .split_once("#### History from somewhere else")
        .unwrap();
    let block = |language: &str| {
        let (_, from) = section.split_once(&format!("```{language}\n")).unwrap();
        from.split_once("```").unwrap().0.to_string()
    };
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let checkout = checkout.canonicalize().unwrap().display().to_string();
    // Windows spells a resolved path with a prefix bun does not read.
    let checkout = checkout.trim_start_matches(r"\\?\").replace('\\', "/");
    let (config, commands) = (block("yaml"), block("console"));
    assert!(config.contains("/path/to/llmlint/tests/discovery-plugin/plugin.mjs"));

    let machine = Machine::new();
    let config = config.replace("/path/to/llmlint", &checkout);
    fs::write(machine.home().join(".llmlint.yml"), config).unwrap();
    let here = Path::new(bun()).parent().unwrap().to_path_buf();
    let path = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(std::iter::once(here).chain(std::env::split_paths(&path)));
    let path = path.unwrap();
    let said: Vec<String> = commands
        .lines()
        .map(|line| {
            let args = line.strip_prefix("llmlint ").unwrap();
            let mut command = machine.llmlint(machine.p.path());
            command.env("PATH", &path).args(args.split(' '));
            let out = command.output().unwrap();
            assert!(out.status.success(), "{line}: {out:?}");
            String::from_utf8(out.stdout).unwrap()
        })
        .collect();
    let [refresh, runs, rules, conversation] = &said[..] else {
        panic!("{commands}")
    };
    assert!(
        refresh.contains("other-machine") && refresh.contains("last reached"),
        "{refresh}"
    );
    assert!(runs.contains(JUDGED) && runs.contains(SCRATCH), "{runs}");
    assert!(rules.contains("dates_carry_a_zone"), "{rules}");
    assert!(conversation.contains("Judge the change"), "{conversation}");
}

/// What a plugin writes, or its entry holds, cannot steer the terminal it is shown on.
#[test]
fn text_for_a_person_carries_no_control_character_of_a_plugins() {
    let machine = Machine::new();
    let mut run = document("runs", &format!("{JUDGED}.json"));
    run["outcomes"][0]["rationale"] = json!("It\u{1b}[2Jfails.");
    let folder = folder(&machine, "documents", &[run]);
    register(&machine, &[over(&folder, "other-machine", &[])]);
    let text = machine.text(&["history", "run", JUDGED, "--refresh"]);
    assert!(text.contains("It[2Jfails."), "{text:?}");

    // Nor the name of a variable its entry asks for, which is said when it is not set.
    let mut entry = over(&folder, "other-machine", &[]);
    entry["env"] = json!(["A_\u{1b}[2JTOKEN"]);
    register(&machine, &[entry]);
    for question in [
        &["history", "refresh"][..],
        &["history", "runs", "--refresh"],
        &["history", "runs"],
    ] {
        let text = machine.text(question);
        assert!(
            text.contains("not set: A_[2JTOKEN"),
            "{question:?}: {text:?}"
        );
    }
}

#[test]
fn the_latest_run_and_a_search_reach_what_only_a_plugin_has() {
    let machine = Machine::new();
    register(&machine, &[plugin("other-machine", &[])]);
    machine.ask(&["history", "refresh"]);
    assert_eq!(machine.ask(&["history", "run", "latest"])["id"], SCRATCH);
    let history = library(&machine, &[plugin("other-machine", &[])]);
    let local = DiscoveredBy::Local;
    let refresh = json!(history.refresh(Some(&local)).unwrap());
    assert_eq!(names(&refresh), ["local"]);
    let asked = ["history", "refresh", "--discovered-by", "local"];
    assert_eq!(machine.ask(&asked), refresh);
    let refused = machine.refusal(&["history", "refresh", "--discovered-by", "elsewhere"]);
    assert!(refused.contains("elsewhere"), "{refused}");
    // A list a question can narrow by text finds a rule nobody judged too.
    let found = machine.ask(&["history", "rules", "--search", "TIME ZONE"]);
    assert_eq!(listed(&found), [UNJUDGED_RULE]);
    let none = machine.ask(&["history", "rules", "--search", "zone", "--outcome", "fail"]);
    assert_eq!(listed(&none), Vec::<&str>::new());
    // Nor has it a label or a session, which only runs have.
    for (flag, value) in [
        ("--label", "branch=faster-import"),
        ("--session", "judge-the-change-2"),
    ] {
        let rules = machine.ask(&["history", "rules", flag, value]);
        assert_eq!(listed(&rules), [SHARED_RULE], "{flag}");
        let overview = machine.ask(&["history", "overview", flag, value]);
        let repositories = overview["repositories"].as_array().unwrap();
        assert_eq!(repositories.len(), 1, "{flag}: {overview:#}");
        assert_eq!(repositories[0]["repository"], "github.com/acme/ledger");
    }
    let overview = machine.ask(&["history", "overview", "--search", "archive"]);
    assert_eq!(
        overview["repositories"][0]["repository"],
        "github.com/acme/archive"
    );
}
