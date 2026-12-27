//! Links beside the rows and never before them, from one start of onevcs for an answer.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use llmlint::history::documents::Url;
use llmlint::history::links::{LinkRequest, LinkResolver, LinksUnavailable};
use llmlint::history::MIN_ONEVCS;
use llmlint_ui::{LlmlintApi, TestProgram};
use serde_json::{json, Value};

use crate::support::*;

/// What clap says of a command an onevcs before `link` has not.
const TOO_OLD: &str = "error: unrecognized subcommand 'link'\n\nUsage: onevcs <COMMAND>\n";

/// Every address in `document`.
fn addresses(document: &Value) -> Vec<String> {
    match document {
        Value::Object(members) => members
            .iter()
            .flat_map(|(name, member)| match member.as_str() {
                Some(url) if name.ends_with("url") => vec![url.to_string()],
                _ => addresses(member),
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(addresses).collect(),
        _ => Vec::new(),
    }
}

fn over(machine: &Machine, onevcs: &StandIn) -> Served {
    machine.serve_bare(|command| {
        command.arg("--dir").arg(machine.at("history"));
        command.args(["--no-discovery", "--no-llmlint-test"]);
        command.arg("--onevcs").arg(&onevcs.program);
    })
}

#[test]
fn a_page_of_rows_and_a_run_lead_to_the_commit_the_change_and_the_rules_line() {
    let machine = Machine::recorded();
    let onevcs = machine.stand_in("tools/onevcs", json!({"real": onevcs()}));
    let served = over(&machine, &onevcs);
    let run = until("a run with its links", || {
        let answer = served
            .api()
            .ask("/run", &[("id", machine.run_id("failing"))]);
        (answer.links() == "ready").then(|| answer.document())
    });
    assert_eq!(onevcs.started("link"), 1, "one start for one answer");
    let commit = |name: &str| machine.about["commits"][name].as_str().unwrap().to_string();
    let shop = "https://github.com/acme/shop";
    assert_eq!(
        run["diff"]["head_url"],
        format!("{shop}/commit/{}", commit("parse"))
    );
    let compare = format!("{shop}/compare/{}...{}", commit("start"), commit("parse"));
    assert_eq!(run["diff"]["compare_url"], compare);
    let rules = run["rule_set"]["rules"].as_array().unwrap();
    let shared = rules
        .iter()
        .find(|rule| rule["name"] == "errors_say")
        .unwrap();
    let url = shared["url"].as_str().unwrap();
    assert!(
        url.starts_with("https://github.com/acme/shared-rules/blob/"),
        "{url}"
    );
    assert!(url.contains("/rules/shared.yml?"), "{url}");
    assert!(url.ends_with("#L3"), "{url}");

    // Asked again, nothing is started for what is already known.
    served
        .api()
        .ask("/run", &[("id", machine.run_id("failing"))]);
    assert_eq!(onevcs.started("link"), 1);
    until("the rules' links", || {
        (served.api().get("/rules").links() == "ready").then_some(())
    });
    assert!(onevcs.started("link") <= 2, "one more for a page of rules");
    let standing = served.api().get("/links").document();
    let ready = json!({"state": "ready", "reason": null, "found": null, "needs": null});
    assert_eq!(standing, ready);
}

#[test]
fn a_slow_onevcs_holds_up_no_row_and_its_links_are_there_at_a_later_ask() {
    let machine = Machine::recorded();
    let onevcs = machine.stand_in("tools/onevcs", json!({"real": onevcs(), "delay_ms": 1500}));
    let served = over(&machine, &onevcs);
    let answer = served.api().get("/runs");
    assert_eq!(answer.links(), "pending");
    let rows = answer.document();
    assert_eq!(rows["total"], 4);
    assert_eq!(addresses(&rows), Vec::<String>::new());
    // Whoever asks meanwhile waits for the same batch.
    assert_eq!(served.api().get("/runs").links(), "pending");
    let linked = until("the links", || {
        let answer = served.api().get("/runs");
        (answer.links() == "ready").then(|| answer.document())
    });
    assert!(!addresses(&linked).is_empty());
    assert_eq!(onevcs.started("link"), 1);
}

/// The onevcs that `client`'s first rows wait for, running.
fn asked_by(client: &Client, onevcs: &StandIn) -> [Value; 1] {
    assert_eq!(client.get("/runs").links(), "pending");
    let start = until("onevcs is asked", || onevcs.starts().pop());
    assert!(is_running(&start["pid"]));
    [start["pid"].clone()]
}

/// That `asked` ends well before the 5 seconds a batch has would have ended it.
fn ends_now(asked: &[Value], told: Instant) {
    all_end(asked);
    assert!(told.elapsed() < Duration::from_secs(4), "{told:?}");
}

#[cfg(unix)]
#[test]
fn a_server_told_to_end_ends_the_onevcs_it_waits_for() {
    let machine = Machine::recorded();
    let onevcs = machine.stand_in("tools/onevcs", json!({"delay_ms": 600_000}));
    let served = over(&machine, &onevcs);
    let asked = asked_by(&served.api(), &onevcs);
    let told = Instant::now();
    assert!(served.interrupt().success());
    ends_now(&asked, told);
}

#[test]
fn a_product_about_to_end_ends_the_onevcs_its_mounted_router_waits_for() {
    let machine = Machine::recorded();
    let onevcs = machine.stand_in("tools/onevcs", json!({"delay_ms": 600_000}));
    let api = LlmlintApi::builder()
        .directory(machine.at("history"))
        .discovery(Vec::new())
        .tests(TestProgram::Off)
        .onevcs(onevcs.program.clone());
    let mounted = Mounted::new(api.build().unwrap());
    let asked = asked_by(&mounted.client, &onevcs);
    let told = Instant::now();
    llmlint_ui::end_programs();
    ends_now(&asked, told);
    // Rows still go out, and no onevcs is started for them.
    until("an answer that knows", || {
        let answer = mounted.client.get("/runs");
        assert_eq!(answer.document()["total"], 4);
        (answer.links() == "unavailable").then_some(())
    });
    assert_eq!(onevcs.starts().len(), 1);
}

#[test]
fn an_onevcs_that_makes_no_links_is_found_out_once_and_told_with_the_version_needed() {
    let machine = Machine::recorded();
    let old = json!({"version": "onevcs 0.30.0", "stderr": TOO_OLD, "code": 2});
    let failing = json!({"version": "onevcs 0.80.0", "stderr": "it broke", "code": 1});
    let other = json!({"stdout": "{\"schema_version\": 9, \"answers\": []}"});
    for (name, being, found) in [
        ("old", old, json!("0.30.0")),
        ("failing", failing, json!("0.80.0")),
        ("other", other, json!(null)),
    ] {
        let onevcs = machine.stand_in(&format!("{name}/onevcs"), being);
        let served = over(&machine, &onevcs);
        let first = until("an answer that knows", || {
            let answer = served.api().get("/runs");
            (answer.links() != "pending").then_some(answer)
        });
        assert_eq!(first.links(), "unavailable", "{name}");
        assert_eq!(first.document()["total"], 4);
        assert_eq!(addresses(&first.document()), Vec::<String>::new());
        for route in ["/runs", "/rules", "/rule?id=errors_say", "/run?id=latest"] {
            assert_eq!(
                served.api().get(route).links(),
                "unavailable",
                "{name} {route}"
            );
        }
        let standing = served.api().get("/links").document();
        assert_eq!(standing["state"], "unavailable");
        assert_eq!(
            (&standing["found"], &standing["needs"]),
            (&found, &json!(MIN_ONEVCS))
        );
        let reason = standing["reason"].as_str().unwrap();
        assert!(
            reason.contains("onevcs") && !reason.contains(MIN_ONEVCS),
            "{reason}"
        );
        assert_eq!(
            onevcs.started("link"),
            1,
            "{name} is not tried for each answer"
        );
    }

    // None at all: nothing named one, and none is on PATH.
    let served = machine.serve_bare(|command| {
        command
            .arg("--dir")
            .arg(machine.at("history"))
            .args(["--no-discovery", "--no-llmlint-test"]);
    });
    let standing = served.api().get("/links").document();
    let none = json!({"state": "unavailable", "reason": "onevcs is not on PATH", "found": null,
                      "needs": MIN_ONEVCS});
    assert_eq!(standing, none);
    assert_eq!(served.api().get("/rules").links(), "unavailable");
}

#[test]
fn onevcs_is_found_by_its_flag_then_its_variable_then_beside_the_program_then_on_the_path() {
    let machine = Machine::recorded();
    // One of each, told apart by its version, none making links.
    let one = |path: &str, version: &str| {
        let being = json!({"version": format!("onevcs {version}"), "stderr": TOO_OLD, "code": 2});
        machine.stand_in(path, being)
    };
    let flag = one("flag/onevcs", "0.1.0");
    let variable = one("variable/onevcs", "0.2.0");
    let beside = machine
        .at("install")
        .join(format!("llmlint-ui{}", std::env::consts::EXE_SUFFIX));
    one("install/onevcs", "0.3.0");
    one("bin/onevcs", "0.4.0");
    std::fs::copy(built("llmlint-ui"), &beside).unwrap();
    let found = |program: &std::path::Path, more: &[&StandIn], named: bool| {
        let mut command = machine.command(program);
        command.args([
            "serve",
            "--bind",
            "127.0.0.1:0",
            "--no-llmlint-test",
            "--dir",
        ]);
        command.arg(machine.at("history"));
        if named {
            command.env("LLMLINT_UI_ONEVCS", &variable.program);
        }
        for given in more {
            command.arg("--onevcs").arg(&given.program);
        }
        let served = Served::start(command);
        served.api().get("/links").document()["found"].clone()
    };
    assert_eq!(found(&beside, &[&flag], true), "0.1.0");
    assert_eq!(found(&beside, &[], true), "0.2.0");
    assert_eq!(found(&beside, &[], false), "0.3.0");
    assert_eq!(found(&built("llmlint-ui"), &[], false), "0.4.0");

    let mut command = machine.command(built("llmlint-ui"));
    let out = command
        .args(["serve", "--onevcs", "/srv/no-such-onevcs"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        words.contains("--onevcs names /srv/no-such-onevcs"),
        "{words}"
    );
}

type Made = Result<Vec<Option<Url>>, LinksUnavailable>;

/// A product's own way to its code, counted.
struct Own {
    asked: Arc<AtomicUsize>,
    takes: Duration,
    gives: fn(&[LinkRequest]) -> Made,
}

impl LinkResolver for Own {
    fn resolve(&self, requests: &[LinkRequest]) -> Made {
        self.asked.fetch_add(1, Ordering::SeqCst);
        thread::sleep(self.takes);
        (self.gives)(requests)
    }
}

#[test]
fn a_product_may_make_the_links_itself() {
    let machine = Machine::recorded();
    let mounted = |takes: u64, gives| {
        let asked = Arc::new(AtomicUsize::new(0));
        let own = Own {
            asked: Arc::clone(&asked),
            takes: Duration::from_millis(takes),
            gives,
        };
        let api = LlmlintApi::builder().directory(machine.at("history"));
        let api = api.discovery(Vec::new()).links(own).build().unwrap();
        (Mounted::new(api), asked)
    };
    let (there, asked) = mounted(0, |requests| {
        let code = Url::try_from("https://code.example.com/x".to_string()).unwrap();
        Ok(vec![Some(code); requests.len()])
    });
    let answer = there.client.get("/runs");
    assert_eq!(answer.links(), "ready");
    let addresses = addresses(&answer.document());
    assert!(!addresses.is_empty());
    assert!(addresses
        .iter()
        .all(|url| url == "https://code.example.com/x"));
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    let (there, _) = mounted(0, |_| Err(LinksUnavailable("the code host is down".into())));
    assert_eq!(there.client.get("/runs").links(), "unavailable");
    let standing = json!({"state": "unavailable", "reason": "the code host is down", "found": null,
                          "needs": null});
    assert_eq!(there.client.get("/links").document(), standing);

    let (there, _) = mounted(0, |_| Ok(Vec::new()));
    let reason = there.client.get("/runs");
    assert_eq!(reason.links(), "unavailable");
    let reason = there.client.get("/links").document()["reason"].clone();
    assert!(
        reason.as_str().unwrap().ends_with("and 0 came back"),
        "{reason}"
    );

    // One that never comes back is given up on, and the rows go out all the while.
    let (there, _) = mounted(60_000, |requests| Ok(vec![None; requests.len()]));
    assert_eq!(there.client.get("/runs").links(), "pending");
    assert_eq!(
        there.client.get("/links").document()["state"],
        "pending",
        "after five seconds"
    );
    until("giving up", || {
        (there.client.get("/runs").links() == "unavailable").then_some(())
    });
}
