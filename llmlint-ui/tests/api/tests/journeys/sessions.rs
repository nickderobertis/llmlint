//! Which run a judge's oneharness session belongs to, as a product showing the session
//! asks.

use llmlint_ui::{LlmlintApi, TestProgram, TestRunRef};
use serde_json::{json, Value};

use crate::support::*;

fn api(machine: &Machine, tests: TestProgram) -> Mounted {
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(Vec::new())
        .tests(tests);
    Mounted::new(api.build().unwrap())
}

#[test]
fn a_session_gives_the_run_it_judged_in_and_a_tests_its_case_too() {
    let machine = Machine::recorded();
    let there = api(
        &machine,
        TestProgram::At {
            program: built("llmlint-test"),
            set: machine.test_settings().to_vec(),
        },
    );
    let failing = machine.run_id("failing");
    let run = machine.llmlint(&["run", failing]);
    let judged = &run["conversations"][0];
    // By the session's name, or by the id of one of its records.
    for name in [&judged["session"], &judged["history_ids"][0]] {
        let found = there.wait(there.api.session(name.as_str().unwrap()));
        let found = found.unwrap().expect("an ordinary run's");
        assert_eq!(found.run.row.id.as_str(), failing);
        assert_eq!((found.conversation, found.test), (0, None));
    }

    let suite = machine.suite_id("second");
    let printed = machine.llmlint_test(&["run", suite, "names_the_text"]);
    let lint: Value = serde_json::from_str(&printed).unwrap();
    let session = lint["run"]["conversations"][0]["session"].as_str().unwrap();
    let found = there.wait(there.api.session(session)).unwrap();
    let found = found.expect("a test's lint run");
    assert_eq!(json!(found.run), lint["run"]);
    assert_eq!(found.conversation, 0);
    let test = TestRunRef {
        suite: suite.to_string(),
        case: "names_the_text".to_string(),
    };
    assert_eq!(found.test, Some(test));

    for unknown in ["nobody", "two words", ""] {
        assert_eq!(there.wait(there.api.session(unknown)).unwrap(), None);
    }
    // Without llmlint-test a test's session is one nobody knows.
    let alone = api(&machine, TestProgram::Off);
    assert_eq!(alone.wait(alone.api.session(session)).unwrap(), None);
    let judged = judged["session"].as_str().unwrap();
    assert!(alone.wait(alone.api.session(judged)).unwrap().is_some());
}

#[test]
fn a_conversation_no_recorded_run_names_is_not_served() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let sessions = machine.at("sessions");
    let shop = std::fs::read_dir(&sessions)
        .unwrap()
        .map(|folder| folder.unwrap().path())
        .find(|folder| folder.to_string_lossy().ends_with("shop"))
        .unwrap();
    // Beside the ones a run names, and as whole as they are.
    let known = std::fs::read_dir(&shop)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = std::fs::read_to_string(known).unwrap();
    std::fs::write(
        shop.join("private.jsonl"),
        text.replace("judge-", "private-"),
    )
    .unwrap();
    for run in ["private", "../sessions/private", "judge-1"] {
        let asked = [("run", run), ("index", "0")];
        served
            .api()
            .ask("/conversation", &asked)
            .refused(404, "not-found");
    }
    let mut asked = vec![("run", machine.run_id("failing")), ("index", "0")];
    asked.push(("session", "private"));
    served
        .api()
        .ask("/conversation", &asked)
        .refused(400, "bad-query");
}
