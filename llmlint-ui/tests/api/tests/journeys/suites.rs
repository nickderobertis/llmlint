//! llmlint-test beside the server: found, absent, too old, of a later document version,
//! and hanging.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use llmlint_ui::{LlmlintApi, TestProgram, MIN_LLMLINT_TEST};
use serde_json::{json, Value};

use crate::support::*;

const ROUTES: [&str; 6] = [
    "/overview",
    "/runs",
    "/run?id=latest",
    "/rules",
    "/rule?id=errors_say",
    "/usage",
];

fn over(machine: &Machine, llmlint_test: &StandIn) -> Served {
    machine.serve_bare(|command| {
        command
            .arg("--dir")
            .arg(machine.at("history"))
            .arg("--no-discovery");
        command.arg("--llmlint-test").arg(&llmlint_test.program);
    })
}

#[test]
fn llmlint_test_is_found_by_its_flag_then_its_variable_then_on_the_path() {
    let machine = Machine::recorded();
    let one = |path: &str, version: &str| {
        let suites = json!({"schema_version": 1}).to_string();
        let being = json!({"version": format!("llmlint-test {version}"), "stdout": suites});
        machine.stand_in(path, being)
    };
    let flag = one("flag/llmlint-test", "1.0.0");
    let variable = one("variable/llmlint-test", "2.0.0");
    let version = |more: &dyn Fn(&mut std::process::Command)| {
        let served = machine.serve_bare(|command| {
            command
                .arg("--dir")
                .arg(machine.at("history"))
                .arg("--no-discovery");
            more(command);
        });
        let tests = served.api().get("/tests").document();
        (tests["state"].clone(), tests["version"].clone())
    };
    let absent = (json!("absent"), Value::Null);
    assert_eq!(version(&|_| ()), absent, "nowhere on this machine");
    one("bin/llmlint-test", "3.0.0");
    let available = |version: &str| (json!("available"), json!(version));
    assert_eq!(version(&|_| ()), available("3.0.0"));
    let named = |command: &mut std::process::Command| {
        command.env("LLMLINT_UI_LLMLINT_TEST", &variable.program);
    };
    assert_eq!(version(&named), available("2.0.0"));
    let flagged = |command: &mut std::process::Command| {
        named(command);
        command.arg("--llmlint-test").arg(&flag.program);
    };
    assert_eq!(version(&flagged), available("1.0.0"));
    let off = |command: &mut std::process::Command| {
        named(command);
        command.arg("--no-llmlint-test");
    };
    assert_eq!(version(&off), absent);

    let mut command = machine.command(built("llmlint-ui"));
    command.env("LLMLINT_UI_LLMLINT_TEST", "/srv/no-such-program");
    let out = command.arg("serve").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        words.contains("LLMLINT_UI_LLMLINT_TEST names /srv/no-such-program"),
        "{words}"
    );
}

#[test]
fn its_settings_are_given_it_as_its_own_and_else_resolve_as_its_own_command_does() {
    let machine = Machine::recorded();
    let total = |served: &Served| served.api().get("/tests/suites").document()["total"].clone();
    // By flag, by its own environment, and by its own user-level file.
    assert_eq!(total(&machine.serve(alone)), 2);
    let bare = |more: &dyn Fn(&mut std::process::Command)| {
        machine.serve_bare(|command| {
            command
                .arg("--dir")
                .arg(machine.at("history"))
                .arg("--no-discovery");
            command.arg("--llmlint-test").arg(built("llmlint-test"));
            more(command);
        })
    };
    assert_eq!(total(&bare(&|_| ())), 0, "its default place holds none");
    let by_environment = |command: &mut std::process::Command| {
        command.env("LLMLINT_TEST_HISTORY__DIR", machine.at("suites"));
    };
    assert_eq!(total(&bare(&by_environment)), 2);
    let settings = json!({"history": {"dir": machine.at("suites")}}).to_string();
    std::fs::write(machine.at("home/.llmlint-test.yaml"), settings).unwrap();
    assert_eq!(total(&bare(&|_| ())), 2);
    let empty = format!("history.dir={}", machine.at("empty").display());
    let flagged = |command: &mut std::process::Command| {
        by_environment(command);
        command.args(["--llmlint-test-set", &empty]);
    };
    assert_eq!(total(&bare(&flagged)), 0, "the flag is above both");
    // A setting it refuses is its own to say, on its own routes alone.
    let wrong = bare(&|command| {
        command.args(["--llmlint-test-set", "no.such=1"]);
    });
    let words = wrong.api().get("/tests/suites").refused(500, "failed");
    assert!(words.contains("no.such"), "{words}");
    assert_eq!(wrong.api().get("/runs").status, 200);
}

#[test]
fn without_llmlint_test_nothing_but_one_answer_tells_of_it() {
    let machine = Machine::recorded();
    let served = machine.serve_bare(|command| {
        command
            .arg("--dir")
            .arg(machine.at("history"))
            .arg("--no-discovery");
    });
    let api = served.api();
    let absent = json!({"state": "absent", "version": null, "needs": null});
    assert_eq!(api.get("/tests").document(), absent);
    // The rest are routes there are not, in the words of any other.
    for route in [
        "/tests/suites",
        "/tests/usage",
        "/tests/case?name=bare_word",
        "/nobody",
    ] {
        let path = route.split('?').next().unwrap();
        let words = api.get(route).refused(404, "not-found");
        assert_eq!(words, format!("there is no route {}{path}", ""));
    }
    let count = json!({"keep": 1, "apply": false});
    let words = api
        .post("/tests/prune", &count, &[])
        .refused(404, "not-found");
    assert_eq!(words, "there is no route /tests/prune");
    for route in ROUTES {
        let answer = api.get(route);
        assert_eq!(answer.status, 200, "{route}: {answer:?}");
        assert!(!answer.body.contains("llmlint-test"), "{route}");
    }
    let mounted = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(Vec::new())
        .tests(TestProgram::Off);
    let mounted = Mounted::new(mounted.build().unwrap());
    assert_eq!(mounted.client.get("/tests").document(), absent);
}

#[test]
fn one_whose_documents_cannot_be_read_is_named_with_the_version_that_can() {
    let machine = Machine::recorded();
    // One of later documents, one from before it kept any, and one that is something else.
    let later = json!({"version": "llmlint-test 9.1.0", "stdout": "{\"schema_version\": 2}"});
    let old = json!({"version": "llmlint-test 0.1.3", "code": 2,
                     "stderr": "error: unrecognized subcommand 'history'\n\nUsage: x\n"});
    let other = json!({"version": "llmlint-test 0.2.4", "stdout": "hello"});
    for (being, version) in [(later, "9.1.0"), (old, "0.1.3"), (other, "0.2.4")] {
        let llmlint_test = machine.stand_in("tools/llmlint-test", being);
        let served = over(&machine, &llmlint_test);
        let unreadable =
            json!({"state": "unreadable", "version": version, "needs": MIN_LLMLINT_TEST});
        assert_eq!(served.api().get("/tests").document(), unreadable);
        let words = served.api().get("/tests/cases").refused(502, "unreadable");
        assert!(words.contains(MIN_LLMLINT_TEST), "{words}");
        for route in ROUTES {
            assert_eq!(served.api().get(route).status, 200, "{version} {route}");
        }
    }
}

#[test]
fn its_version_is_asked_once_for_each_program_and_given_only_where_it_says_one() {
    let machine = Machine::recorded();
    let of = |version: &str| json!({"version": format!("llmlint-test {version}"), "stdout": "{\"schema_version\": 1}"});
    let llmlint_test = machine.stand_in("tools/llmlint-test", of("3.1.0"));
    let served = over(&machine, &llmlint_test);
    let version = || {
        let tests = served.api().get("/tests").document();
        assert_eq!(tests["state"], "available");
        tests["version"].clone()
    };
    assert_eq!([version(), version()], ["3.1.0", "3.1.0"]);
    assert_eq!(llmlint_test.started("--version"), 1);

    // Another put in its place, as an update does.
    let llmlint_test = machine.stand_in("tools/llmlint-test", of("3.2.0"));
    assert_eq!([version(), version()], ["3.2.0", "3.2.0"]);
    assert_eq!(llmlint_test.started("--version"), 2);

    // One that fails or says something else has none to give, and is asked again.
    let mut failing = of("3.3.0");
    failing["version_code"] = json!(1);
    let llmlint_test = machine.stand_in("tools/llmlint-test", failing);
    assert_eq!([version(), version()], [Value::Null, Value::Null]);
    llmlint_test.be(of("is broken"));
    assert_eq!(version(), Value::Null);
    llmlint_test.be(of("3.3.0"));
    assert_eq!(version(), "3.3.0");
}

#[test]
fn one_that_hangs_costs_llmlints_routes_nothing_and_is_ended_after_its_time() {
    let machine = Machine::recorded();
    let hanging = machine.stand_in("tools/llmlint-test", json!({"delay_ms": 600_000}));
    let served = over(&machine, &hanging);
    let tests = served.at("/api");
    let asked =
        std::thread::spawn(move || (Instant::now(), tests.get("/tests/cases"), Instant::now()));
    until("its start", || {
        (hanging.started("history") > 0).then_some(())
    });
    for route in ROUTES {
        let answer = served.api().get(route);
        assert_eq!(answer.status, 200, "{route}");
    }
    assert!(!asked.is_finished(), "all of them while it hung");
    let (began, answer, ended) = asked.join().unwrap();
    let words = answer.refused(504, "timed-out");
    assert!(words.contains("30 seconds"), "{words}");
    let took = ended - began;
    assert!((29..40).contains(&took.as_secs()), "{took:?}");
    #[cfg(unix)]
    for start in hanging.starts() {
        let first = start["arguments"][1].as_str().unwrap_or_default();
        // The refresh behind the answer has a time of its own.
        if first != "--format=json" || start["arguments"][2] != "refresh" {
            assert!(!is_running(&start["pid"]), "{start}");
        }
    }
}

/// Whether it runs; one that ended and nobody has taken note of does not.
fn is_running(pid: &Value) -> bool {
    let pid = pid.to_string();
    let mut command = if cfg!(windows) {
        let mut command = Command::new("tasklist");
        command.args(["/NH", "/FI", &format!("PID eq {pid}")]);
        command
    } else {
        let mut command = Command::new("ps");
        command.args(["-o", "stat=", "-p", &pid]);
        command
    };
    let said = String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned();
    match cfg!(windows) {
        true => said.contains(&pid),
        false => !said.trim().is_empty() && !said.trim().starts_with('Z'),
    }
}

/// A plugin of each tool that hangs, and with it a process of its own.
struct Hanging {
    own: Value,
    tests: Value,
    logs: [PathBuf; 2],
}

impl Hanging {
    fn new(machine: &Machine) -> Hanging {
        let logs = ["own.log", "tests.log"].map(|name| machine.at(name));
        let [own, tests] = logs.each_ref().map(|log| log.to_str().unwrap());
        Hanging {
            own: plugin("elsewhere", &["--as", "hang", "--log", own]),
            tests: test_plugin("other-machine", &["--as", "hang", "--log", tests]),
            logs,
        }
    }

    fn test_setting(&self) -> String {
        format!("history.discovery={}", json!([self.tests]))
    }

    /// The processes that hang behind an answer of each tool's.
    fn processes(&self, client: &Client) -> Vec<Value> {
        client.get("/runs").document();
        client.get("/tests/suites").document();
        let hanging = self.logs.iter().flat_map(|log| {
            until("a hanging plugin", || {
                let text = std::fs::read_to_string(log).ok()?;
                let mut lines = text
                    .lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok());
                lines.find_map(|line| line["hanging"].as_array().cloned())
            })
        });
        let hanging: Vec<Value> = hanging.collect();
        assert_eq!(hanging.len(), 4, "each hangs with a process of its own");
        assert!(hanging.iter().all(is_running));
        hanging
    }
}

fn all_end(processes: &[Value]) {
    for process in processes {
        until("its end", || (!is_running(process)).then_some(()));
    }
}

#[cfg(unix)]
#[test]
fn a_server_told_to_end_ends_what_it_started_and_what_that_started() {
    let machine = Machine::recorded();
    let hanging = Hanging::new(&machine);
    let served = machine.serve(|command| {
        command.args(["--discovery", &hanging.own.to_string()]);
        command.args(["--llmlint-test-set", &hanging.test_setting()]);
    });
    let processes = hanging.processes(&served.api());
    assert!(served.interrupt().success());
    all_end(&processes);
}

#[test]
fn a_product_about_to_end_ends_what_its_mounted_router_started_and_none_starts_after() {
    let machine = Machine::recorded();
    let hanging = Hanging::new(&machine);
    let mut set = machine.test_settings().to_vec();
    set.push(hanging.test_setting());
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(vec![serde_json::from_value(hanging.own.clone()).unwrap()])
        .tests(TestProgram::At {
            program: built("llmlint-test"),
            set,
        });
    let mounted = Mounted::new(api.build().unwrap());
    let processes = hanging.processes(&mounted.client);
    llmlint_ui::end_programs();
    all_end(&processes);
    // The product still answers for a moment: what needs no program, and why the rest cannot.
    assert_eq!(mounted.client.get("/runs").status, 200);
    let words = mounted.client.get("/tests/suites").refused(500, "failed");
    assert!(words.contains("this process is ending"), "{words}");
}
