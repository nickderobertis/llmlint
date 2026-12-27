//! Runs of other machines, through the plugins registered with each tool: asked behind
//! the answers, kept when they go away, and only read.

use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use llmlint_ui::{LlmlintApi, TestProgram};
use serde_json::{json, Value};

use crate::support::*;

/// What llmlint's test plugin gives, and llmlint-test's.
const THEIRS: &str = "20260603T101112Z-0a1b2c3d-00112233445566778899aabb";
/// The newest of them.
const LATER: &str = "20260604T070000Z-0b1c2d3e-ffeeddccbbaa998877665544";
const THEIR_SUITE: &str = "20260605T140000Z-0b1c2d3e-ffeeddccbbaa998877665544";
const SINCE: &str = "/runs?since=2000-01-01";
const SUITES_SINCE: &str = "/tests/suites?since=2000-01-01";

fn total(client: &Client, route: &str) -> u64 {
    client.get(route).document()["total"].as_u64().unwrap()
}

/// How the plugin `name` stands by a document.
fn standing(document: &Value, name: &str) -> Value {
    let all = document["discovery"].as_array().unwrap();
    all.iter()
        .find(|one| one["name"] == name)
        .cloned()
        .unwrap_or_default()
}

/// Ask `route` until it holds `count` rows, as a person looking again does.
fn found(client: &Client, route: &str, count: u64) -> Value {
    until("what a plugin gave", || {
        let document = client.get(route).document();
        (document["total"] == count).then_some(document)
    })
}

fn read_theirs(client: &Client) {
    let diff = client.ask("/diff", &[("run", THEIRS)]).document();
    assert!(
        diff["patch"].as_str().unwrap().starts_with("diff --git "),
        "{diff:#}"
    );
    let asked = [("run", THEIRS), ("index", "0")];
    let conversation = client.ask("/conversation", &asked).document();
    assert!(!conversation["records"].as_array().unwrap().is_empty());
    let of = [("suite", THEIR_SUITE), ("case", "split"), ("index", "0")];
    let diff = client.ask("/tests/diff", &of[..2]).document();
    assert!(
        diff["diff"]["patch"]
            .as_str()
            .unwrap()
            .starts_with("diff --git "),
        "{diff:#}"
    );
    let conversation = client.ask("/tests/conversation", &of).document();
    assert!(!conversation["conversation"]["records"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn plugins_are_the_flags_then_the_environments_then_the_user_level_configs_or_the_builders() {
    let machine = Machine::recorded();
    let named = |name: &str| (plugin(name, &[]), test_plugin(name, &[]));
    let sources = |client: &Client| {
        let names = |route: &str| -> Vec<Value> {
            let document = client.get(route).document();
            let all = document["discovery"].as_array().unwrap().iter();
            all.map(|one| one["name"].clone()).collect()
        };
        (names("/runs"), names("/tests/suites"))
    };
    let both = |name: &str| {
        (
            vec![json!("local"), json!(name)],
            vec![json!("local"), json!(name)],
        )
    };
    let alone = (vec![json!("local")], vec![json!("local")]);

    assert_eq!(sources(&machine.serve(|_| ()).api()), alone);
    let (own, tests) = named("by-config");
    // JSON is YAML too.
    let own = json!({"history": {"discovery": [own]}}).to_string();
    std::fs::write(machine.at("home/.llmlint.yml"), own).unwrap();
    let tests = json!({"history": {"discovery": [tests]}}).to_string();
    std::fs::write(machine.at("home/.llmlint-test.yaml"), tests).unwrap();
    assert_eq!(sources(&machine.serve(|_| ()).api()), both("by-config"));

    let by_environment = |command: &mut Command| {
        let (own, tests) = named("by-environment");
        command.env("LLMLINT_HISTORY_DISCOVERY", json!([own]).to_string());
        command.env(
            "LLMLINT_TEST_HISTORY__DISCOVERY",
            json!([tests]).to_string(),
        );
    };
    let served = machine.serve(by_environment);
    assert_eq!(sources(&served.api()), both("by-environment"));

    let (own, tests) = named("by-flag");
    let set = format!("history.discovery={}", json!([tests]));
    let served = machine.serve(|command| {
        by_environment(command);
        command.args(["--discovery", &own.to_string(), "--llmlint-test-set", &set]);
    });
    assert_eq!(sources(&served.api()), both("by-flag"));
    let served = machine.serve(|command| {
        by_environment(command);
        command.args([
            "--no-discovery",
            "--llmlint-test-set",
            "history.discovery=[]",
        ]);
    });
    assert_eq!(sources(&served.api()), alone);

    let (own, tests) = named("by-builder");
    let mut set = machine.test_settings().to_vec();
    set.push(format!("history.discovery={}", json!([tests])));
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(vec![serde_json::from_value(own).unwrap()])
        .tests(TestProgram::At {
            program: built("llmlint-test"),
            set,
        });
    let mounted = Mounted::new(api.build().unwrap());
    assert_eq!(sources(&mounted.client), both("by-builder"));

    let mut command = machine.command(built("llmlint-ui"));
    let out = command
        .args(["serve", "--discovery", "{}"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--discovery"));
}

/// Both a server of its own and a mounted router, over plugins told `options`.
fn both_ways(machine: &Machine, options: &[&str], check: impl Fn(&Client)) {
    let own = plugin("other-machine", options);
    let tests = json!([test_plugin("other-machine", options)]);
    let set = format!("history.discovery={tests}");
    let served = machine.serve(|command| {
        command.args(["--discovery", &own.to_string(), "--llmlint-test-set", &set]);
    });
    check(&served.api());
    let mut set = vec![set];
    set.extend(machine.test_settings());
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(vec![serde_json::from_value(own).unwrap()])
        .removal(true)
        .tests(TestProgram::At {
            program: built("llmlint-test"),
            set,
        });
    check(&Mounted::new(api.build().unwrap()).client);
}

#[test]
fn runs_of_another_machine_are_there_at_the_next_look_and_stay_once_it_is_out_of_reach() {
    let machine = Machine::recorded();
    both_ways(&machine, &[], |client| {
        // The first look is answered from here, whatever the plugin takes.
        let runs = found(client, SINCE, 7);
        assert_eq!(standing(&runs, "other-machine")["state"], "ok");
        let theirs = runs["rows"].as_array().unwrap().iter();
        let theirs = theirs.filter(|row| row["discovered_by"] == "other-machine");
        assert_eq!(theirs.count(), 3);
        found(client, SUITES_SINCE, 4);
        let rules = client.get("/rules?discovered_by=other-machine&since=2000-01-01");
        assert!(rules.document()["total"].as_u64().unwrap() > 0);
        read_theirs(client);
        let words = client.get("/runs?discovered_by=nobody").json();
        assert!(words["error"]["message"]
            .as_str()
            .unwrap()
            .contains("other-machine"));
    });

    both_ways(&machine, &["--as", "unreachable"], |client| {
        for (route, count) in [(SINCE, 7), (SUITES_SINCE, 4)] {
            // From here, whatever becomes of the plugin.
            let first = client.get(route);
            assert_eq!(first.document()["total"], count, "what they gave before");
            let missing = until("a plugin named as missing", || {
                let document = client.get(route).document();
                let one = standing(&document, "other-machine");
                (one["state"] == "unavailable").then_some(one)
            });
            assert_eq!(missing["reason"], "unavailable");
            assert!(!missing["last_reached"].is_null(), "{missing}");
        }
        let diff = client.ask("/diff", &[("run", THEIRS)]).document();
        assert_eq!(
            (&diff["patch"], &diff["unavailable"]),
            (&Value::Null, &json!("unreachable"))
        );
        let of = [("suite", THEIR_SUITE), ("case", "split")];
        let diff = client.ask("/tests/diff", &of).document();
        let said = [&diff["unavailable"], &diff["diff"]["unavailable"]];
        assert!(said.contains(&&json!("unreachable")), "{diff:#}");
    });
}

#[test]
fn a_run_another_machine_records_later_is_there_without_a_restart() {
    let machine = Machine::recorded();
    let documents = root().join("tests/discovery-plugin/documents");
    let theirs = machine.at("theirs");
    for kind in ["runs", "rule-sets", "diffs", "conversations"] {
        fs::create_dir_all(theirs.join(kind)).unwrap();
        for file in fs::read_dir(documents.join(kind)).unwrap() {
            let file = file.unwrap();
            fs::copy(file.path(), theirs.join(kind).join(file.file_name())).unwrap();
        }
    }
    let later = theirs.join("runs").join(format!("{LATER}.json"));
    let recorded = fs::read(&later).unwrap();
    fs::remove_file(&later).unwrap();
    let mut own = plugin("other-machine", &[]);
    own["command"][2] = json!(theirs);
    let served = machine.serve_bare(|command| {
        command.arg("--dir").arg(machine.at("history"));
        command.args(["--no-llmlint-test", "--discovery", &own.to_string()]);
    });
    let client = served.api();
    found(&client, SINCE, 6);
    let looked = Instant::now();
    fs::write(&later, recorded).unwrap();
    let runs = found(&client, SINCE, 7);
    // Not at each look, but once a while has passed since the last time.
    assert!(looked.elapsed() > Duration::from_secs(5), "{looked:?}");
    let rows = runs["rows"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["id"] == LATER), "{runs:#}");
}

#[test]
fn their_runs_cannot_be_removed_from_here() {
    let machine = Machine::recorded();
    both_ways(&machine, &[], |client| {
        let (runs, suites) = (total(client, SINCE), total(client, SUITES_SINCE));
        found(client, SINCE, runs.max(3 + own_runs(&machine)));
        found(client, SUITES_SINCE, suites.max(2 + own_suites(&machine)));
        // Named, as only the command line can name one, it is refused by both.
        let theirs = json!({"run": [THEIRS], "apply": true});
        client
            .post("/prune", &theirs, &[])
            .refused(400, "bad-query");
        let theirs = json!({"suite": [THEIR_SUITE], "apply": true});
        client
            .post("/tests/prune", &theirs, &[])
            .refused(400, "bad-query");
        // Everything this machine has is none of theirs.
        let all = json!({"before": "2999-01-01", "apply": true});
        let removed = client.post("/prune", &all, &[]).document()["runs"].clone();
        let suites = client.post("/tests/prune", &all, &[]).document()["suites"].clone();
        assert!(removed == 4 || removed == 0, "{removed}");
        assert!(suites == 2 || suites == 0, "{suites}");
        assert_eq!(total(client, SINCE), 3, "theirs are all that is left");
        assert_eq!(total(client, SUITES_SINCE), 2);
        read_theirs(client);
    });
}

fn own_runs(machine: &Machine) -> u64 {
    machine.llmlint(&["usage", "--no-discovery"])["runs"]
        .as_u64()
        .unwrap()
}

fn own_suites(machine: &Machine) -> u64 {
    let usage: Value = serde_json::from_str(&machine.llmlint_test(&["usage"])).unwrap();
    usage["suites"].as_u64().unwrap()
}

#[test]
fn a_record_of_theirs_that_names_a_file_or_a_session_here_opens_neither() {
    let machine = Machine::recorded();
    let own = machine.llmlint(&["run", machine.run_id("failing")]);
    let session = own["conversations"][0]["session"].as_str().unwrap();
    // A file of this machine's in every path of theirs, and a session it does have.
    let secret = machine.at("sessions/secret.txt");
    std::fs::write(&secret, "nobody may read this").unwrap();
    let options = ["--path", secret.to_str().unwrap(), "--session", session];
    let read = |client: &Client| {
        found(client, SINCE, 7);
        found(client, SUITES_SINCE, 4);
        let of = [("suite", THEIR_SUITE), ("case", "split"), ("index", "0")];
        let answers = [
            client.ask("/run", &[("id", THEIRS)]),
            client.ask("/diff", &[("run", THEIRS)]),
            client.ask("/conversation", &[("run", THEIRS), ("index", "0")]),
            client.ask("/tests/run", &of[..2]),
            client.ask("/tests/diff", &of[..2]),
            client.ask("/tests/conversation", &of),
        ];
        let own = machine.llmlint(&["conversation", machine.run_id("failing"), "0"]);
        let prompt = own["records"][0]["text"].as_str().unwrap();
        for answer in answers {
            assert!(!answer.body.contains("nobody may read this"), "{answer:?}");
            assert!(
                !answer.body.contains(&json!(prompt).to_string()),
                "{answer:?}"
            );
            assert!(!answer.body.contains("javascript:"), "{answer:?}");
        }
    };
    both_ways(&machine, &options, read);
}
