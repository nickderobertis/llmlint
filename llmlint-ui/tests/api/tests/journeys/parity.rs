//! Each route, the router mounted elsewhere, the library and the command line give one
//! document for one question.

use serde_json::{json, Value};

use crate::support::*;
use llmlint_ui::{LlmlintApi, TestProgram, TestQuery, TestRunRef};

const ERRORS_SAY: &str = "github.com/acme/shared-rules/rules/shared.yml#errors_say";
const SHOP: &str = "github.com/acme/shop";
/// Before anything was recorded.
const LONG_AGO: &str = "2020-01-01";

fn mounted(machine: &Machine) -> Mounted {
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(Vec::new())
        .onevcs(onevcs())
        .tests(TestProgram::At {
            program: built("llmlint-test"),
            set: machine.test_settings().to_vec(),
        });
    Mounted::new(api.build().unwrap())
}

/// The route's parameters for a command's flags, positions named by `named`.
fn parameters<'a>(args: &[&'a str], named: &[&'a str]) -> Vec<(String, &'a str)> {
    let mut named = named.iter();
    let mut args = args.iter();
    let mut parameters = Vec::new();
    while let Some(arg) = args.next() {
        match arg.strip_prefix("--") {
            Some(flag) => parameters.push((flag.replace('-', "_"), *args.next().unwrap())),
            None => parameters.push((named.next().unwrap().to_string(), *arg)),
        }
    }
    parameters
}

/// The route's answer once its links are there.
fn settled(client: &Client, route: &str, args: &[&str], named: &[&str]) -> Answer {
    let parameters = parameters(args, named);
    let parameters: Vec<(&str, &str)> = parameters.iter().map(|(n, v)| (n.as_str(), *v)).collect();
    until("a whole answer", || {
        let answer = client.ask(route, &parameters);
        (answer.links() != "pending").then_some(answer)
    })
}

#[test]
fn every_question_of_llmlints_has_one_answer_with_every_filter_its_command_takes() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let mounted = mounted(&machine);
    let failing = machine.run_id("failing");
    let session = machine.llmlint(&["run", failing])["conversations"][0]["session"].clone();
    let session = session.as_str().unwrap();
    let shared = "github.com/acme/shared-rules/rules/shared.yml";
    let first = machine.llmlint(&["runs", "--limit", "1"]);
    let next = first["next_cursor"].as_str().unwrap();
    // What each route calls the command's positions, then the command. One whose answer has
    // a `next_cursor` says from when: a cursor holds that moment, which is otherwise 90 days
    // before the second each program was asked in.
    let questions: Vec<(&[&str], Vec<&str>)> = vec![
        (&[], vec!["overview"]),
        (
            &[],
            vec!["overview", "--repository", SHOP, "--outcome", "fail"],
        ),
        (&[], vec!["runs"]),
        (&[], vec!["runs", "--limit", "1", "--since", LONG_AGO]),
        (&[], vec!["runs", "--cursor", next]),
        (&[], vec!["runs", "--label", "turn=2", "--sort", "oldest"]),
        (&[], vec!["runs", "--session", session]),
        (
            &[],
            vec!["runs", "--search", "BILLING", "--since", LONG_AGO],
        ),
        (&[], vec!["runs", "--until", LONG_AGO]),
        (
            &[],
            vec!["runs", "--discovered-by", "local", "--rule", ERRORS_SAY],
        ),
        (&["id"], vec!["run", failing]),
        (&["id"], vec!["run", "latest"]),
        (&["run"], vec!["diff", failing]),
        (&["run"], vec!["diff", machine.run_id("unkept")]),
        (&[], vec!["rules"]),
        (&[], vec!["rules", "--source", shared, "--sort", "name"]),
        (&[], vec!["rules", "--search", "cent", "--repository", SHOP]),
        (
            &[],
            vec![
                "rules",
                "--outcome",
                "fail",
                "--sort",
                "failed",
                "--limit",
                "1",
                "--since",
                LONG_AGO,
            ],
        ),
        (&["id"], vec!["rule", ERRORS_SAY]),
        (&["id"], vec!["rule", "errors_say", "--outcome", "fail"]),
        (
            &["id"],
            vec![
                "rule",
                ERRORS_SAY,
                "--repository",
                SHOP,
                "--sort",
                "oldest",
                "--limit",
                "1",
                "--since",
                LONG_AGO,
            ],
        ),
        (&[], vec!["usage"]),
    ];
    for (named, command) in questions {
        let printed = machine.llmlint(&command);
        let route = format!("/{}", command[0]);
        for client in [&served.api(), &mounted.client] {
            let answer = settled(client, &route, &command[1..], named);
            assert_eq!(answer.document(), printed, "{command:?} at {}", client.path);
            assert_eq!(answer.links(), "ready", "{command:?}");
        }
    }
    // Several of one filter are any of them, as the command's repeated flag is.
    let both = ["runs", "--outcome", "fail", "--outcome", "not_relevant"];
    let asked = settled(&served.api(), "/runs", &both[1..], &[]);
    assert_eq!(asked.document(), machine.llmlint(&both));

    // The library's own methods, one for each route.
    let api = &mounted.api;
    let run = || failing.parse().unwrap();
    let same = |document: Value, command: &[&str]| {
        assert_eq!(document, machine.llmlint(command), "{command:?}");
    };
    same(
        json!(mounted.wait(api.overview(Default::default())).unwrap()),
        &["overview"],
    );
    same(
        json!(mounted.wait(api.runs(Default::default())).unwrap()),
        &["runs"],
    );
    same(
        json!(mounted.wait(api.run(run())).unwrap()),
        &["run", failing],
    );
    same(
        json!(mounted.wait(api.diff(run())).unwrap()),
        &["diff", failing],
    );
    same(
        json!(mounted.wait(api.rules(Default::default())).unwrap()),
        &["rules"],
    );
    same(json!(mounted.wait(api.usage()).unwrap()), &["usage"]);
    let rule = llmlint::history::query::RuleQuery {
        rule: ERRORS_SAY.parse().unwrap(),
        filters: Default::default(),
        sort: Default::default(),
        page: Default::default(),
    };
    same(
        json!(mounted.wait(api.rule(rule)).unwrap()),
        &["rule", ERRORS_SAY],
    );
}

#[test]
fn a_conversation_has_the_records_oneharness_shows_on_both_tools_routes() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let mounted = mounted(&machine);
    let run = machine.run_id("failing");
    let printed = machine.llmlint(&["conversation", run, "0"]);
    assert_eq!(
        printed["records"][0]["events"][0]["name"], "Read",
        "{printed:#}"
    );
    for client in [&served.api(), &mounted.client] {
        let answer = client.ask("/conversation", &[("run", run), ("index", "0")]);
        assert_eq!(answer.document(), printed);
    }
    let own = mounted.api.conversation(run.parse().unwrap(), 0);
    assert_eq!(json!(mounted.wait(own).unwrap()), printed);

    let suite = machine.suite_id("second");
    let printed = machine.llmlint_test(&["conversation", suite, "bare_word", "0"]);
    let document: Value = serde_json::from_str(&printed).unwrap();
    assert!(
        !document["conversation"]["records"][0]["prompt"].is_null(),
        "{document:#}"
    );
    let asked = [("suite", suite), ("case", "bare_word"), ("index", "0")];
    for client in [&served.api(), &mounted.client] {
        let answer = client.ask("/tests/conversation", &asked);
        assert_eq!(answer.document(), document);
    }

    // Damaged, gone or never kept: each is an answer that says which.
    let conversation = &machine.llmlint(&["run", run])["conversations"][0];
    let project = conversation["project"].as_str().unwrap();
    let slug = oneharness_folder(project);
    let session = conversation["session"].as_str().unwrap();
    let file = machine
        .at("sessions")
        .join(slug)
        .join(format!("{session}.jsonl"));
    let unavailable = |why: &str| {
        let answer = served
            .api()
            .ask("/conversation", &[("run", run), ("index", "0")]);
        let document = answer.document();
        assert_eq!(document["unavailable"], why);
        assert_eq!(document["records"], Value::Null);
        assert_eq!(document, machine.llmlint(&["conversation", run, "0"]));
    };
    std::fs::write(&file, "{ torn").unwrap();
    unavailable("unreadable");
    std::fs::remove_file(&file).unwrap();
    unavailable("missing");
    let unkept = machine.run_id("unkept");
    let answer = served
        .api()
        .ask("/conversation", &[("run", unkept), ("index", "0")]);
    assert_eq!(answer.document()["unavailable"], "not-recorded");
}

/// The folder oneharness keeps a project's sessions in.
fn oneharness_folder(project: &str) -> String {
    let kept = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
    let words = project.split(|c| !kept(c)).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join("-")
}

#[test]
fn every_question_of_llmlint_tests_is_passed_on_as_it_answered() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let mounted = mounted(&machine);
    let second = machine.suite_id("second");
    let first: Value =
        serde_json::from_str(&machine.llmlint_test(&["cases", "--limit", "1"])).unwrap();
    let next = first["next_cursor"].as_str().unwrap();
    let questions: Vec<(&[&str], Vec<&str>)> = vec![
        (&[], vec!["suites"]),
        (
            &[],
            vec!["suites", "--status", "refused", "--sort", "oldest"],
        ),
        (&["id"], vec!["suite", second]),
        (&[], vec!["cases"]),
        (&[], vec!["cases", "--limit", "1", "--since", LONG_AGO]),
        (&[], vec!["cases", "--cursor", next]),
        (
            &[],
            vec!["cases", "--as-expected", "no", "--rule", "money_is_exact"],
        ),
        (
            &[],
            vec![
                "cases",
                "--search",
                "FLOATS",
                "--repository",
                SHOP,
                "--since",
                LONG_AGO,
            ],
        ),
        (
            &["name"],
            vec![
                "case",
                "bare_word",
                "--repository",
                SHOP,
                "--sort",
                "oldest",
            ],
        ),
        (&["name"], vec!["case", "bare_word", "--until", LONG_AGO]),
        (&[], vec!["evaluations", "--rule", ERRORS_SAY]),
        (
            &[],
            vec![
                "evaluations",
                "--rule",
                ERRORS_SAY,
                "--discovered-by",
                "local",
            ],
        ),
        (&["suite", "case"], vec!["run", second, "bare_word"]),
        (&["suite", "case"], vec!["diff", second, "bare_word"]),
        (
            &["suite", "case"],
            vec!["run", machine.suite_id("first"), "no_such_place"],
        ),
        (&[], vec!["usage"]),
    ];
    for (named, command) in questions {
        let printed = machine.llmlint_test(&command);
        let route = format!("/tests/{}", command[0]);
        for client in [&served.api(), &mounted.client] {
            let answer = settled(client, &route, &command[1..], named);
            assert_eq!(answer.status, 200, "{command:?}: {}", answer.body);
            assert_eq!(answer.body, printed, "{command:?} at {}", client.path);
        }
    }

    let api = &mounted.api;
    let of = || TestRunRef {
        suite: second.to_string(),
        case: "bare_word".to_string(),
    };
    let rule = || TestQuery {
        rule: vec![ERRORS_SAY.to_string()],
        ..TestQuery::default()
    };
    let same = |answer: Result<llmlint_ui::TestDocument, llmlint_ui::ApiError>,
                command: &[&str]| {
        let printed = machine.llmlint_test(command);
        assert_eq!(
            answer.unwrap().as_bytes(),
            printed.as_bytes(),
            "{command:?}"
        );
    };
    same(
        mounted.wait(api.test_suites(TestQuery::default())),
        &["suites"],
    );
    same(mounted.wait(api.test_suite(second)), &["suite", second]);
    same(
        mounted.wait(api.test_cases(rule())),
        &["cases", "--rule", ERRORS_SAY],
    );
    let case = api.test_case("bare_word", TestQuery::default());
    same(mounted.wait(case), &["case", "bare_word"]);
    let evaluations = api.test_evaluations(rule());
    same(
        mounted.wait(evaluations),
        &["evaluations", "--rule", ERRORS_SAY],
    );
    same(
        mounted.wait(api.test_run(of())),
        &["run", second, "bare_word"],
    );
    same(
        mounted.wait(api.test_diff(of())),
        &["diff", second, "bare_word"],
    );
    let conversation = api.test_conversation(of(), 0);
    same(
        mounted.wait(conversation),
        &["conversation", second, "bare_word", "0"],
    );
    same(mounted.wait(api.test_usage()), &["usage"]);
}
