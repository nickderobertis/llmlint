//! Removing old runs: only what was named, of one tool alone, and only for this page's own
//! user.

use llmlint_ui::{LlmlintApi, TestProgram};
use serde_json::{json, Value};

use crate::support::*;

fn runs(machine: &Machine) -> u64 {
    machine.llmlint(&["usage"])["runs"].as_u64().unwrap()
}

fn suites(machine: &Machine) -> u64 {
    let usage: Value = serde_json::from_str(&machine.llmlint_test(&["usage"])).unwrap();
    usage["suites"].as_u64().unwrap()
}

#[test]
fn a_removal_counts_first_then_takes_what_it_counted_from_that_tool_alone() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let api = served.api();
    let shop = json!({"keep": 1, "repository": "github.com/acme/shop", "apply": false});
    let counted = api.post("/prune", &shop, &[]).document();
    let printed = [
        "prune",
        "--keep",
        "1",
        "--repository",
        "github.com/acme/shop",
    ];
    assert_eq!(counted, machine.llmlint(&printed));
    assert_eq!(
        (&counted["runs"], runs(&machine)),
        (&json!(1), 4),
        "nothing is gone yet"
    );

    let origin = format!("http://{}", served.address);
    let own = [("Origin", origin.as_str())];
    let mut apply = shop.clone();
    apply["apply"] = json!(true);
    let removed = api.post("/prune", &apply, &own).document();
    assert_eq!(removed["runs"], 1);
    assert_eq!(
        (runs(&machine), suites(&machine)),
        (3, 2),
        "no suite run went with it"
    );
    api.ask("/run", &[("id", machine.run_id("passing"))])
        .refused(404, "not-found");
    assert_eq!(
        api.ask("/run", &[("id", machine.run_id("failing"))]).status,
        200
    );

    let before = json!({"before": "2999-01-01", "apply": false});
    let counted = api.post("/tests/prune", &before, &[]).document();
    let printed = machine.llmlint_test(&["prune", "--before", "2999-01-01"]);
    assert_eq!(counted, serde_json::from_str::<Value>(&printed).unwrap());
    let keep = json!({"keep": 1, "apply": true});
    assert_eq!(
        api.post("/tests/prune", &keep, &own).document()["suites"],
        1
    );
    assert_eq!(
        (runs(&machine), suites(&machine)),
        (3, 1),
        "no run went with it"
    );

    for (body, named) in [
        (json!({"apply": true}), "before"),
        (
            json!({"before": "2026-01-01", "keep": 3, "apply": true}),
            "keep",
        ),
        (json!({"before": "yesterday", "apply": true}), "before"),
        (json!({"keep": 3}), "apply"),
        (
            json!({"keep": 3, "repository": "shop", "apply": true}),
            "repository",
        ),
        (
            json!({"run": [machine.run_id("failing")], "apply": true}),
            "run",
        ),
    ] {
        for route in ["/prune", "/tests/prune"] {
            let words = api.post(route, &body, &own).refused(400, "bad-query");
            assert!(words.contains(named), "{route} {body}: {words}");
        }
    }
    // One byte more than any may have, and it would otherwise remove everything.
    let everything = json!({"keep": 0, "apply": true}).to_string();
    let too_long = everything.clone() + &" ".repeat(64 * 1024 + 1 - everything.len());
    let headers = [("Content-Type", "application/json"), own[0]];
    for route in ["/prune", "/tests/prune"] {
        let words = api
            .send("POST", route, &headers, &too_long)
            .refused(400, "bad-query");
        assert!(words.contains("limit"), "{route}: {words}");
    }
    assert_eq!((runs(&machine), suites(&machine)), (3, 1), "all are there");
    // A directory names a repository to llmlint-test alone.
    let by_directory = json!({"keep": 0, "repository": machine.at("shop"), "apply": false});
    let words = api
        .post("/prune", &by_directory, &own)
        .refused(400, "bad-query");
    assert!(words.contains("host/owner/name"), "{words}");
    let counted = api.post("/tests/prune", &by_directory, &own).document();
    assert_eq!(counted["suites"], 0, "the shop is a hosted one");
    assert_eq!((runs(&machine), suites(&machine)), (3, 1));
}

#[test]
fn nothing_is_removed_for_another_site_a_foreign_host_or_an_api_that_did_not_allow_it() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let api = served.api();
    let all = json!({"keep": 0, "apply": true});
    let text = all.to_string();
    // Its own address over another scheme is another origin too.
    let secure = format!("https://{}", served.address);
    for route in ["/prune", "/tests/prune"] {
        for origin in [
            "https://evil.example",
            "http://127.0.0.1:1",
            "null",
            &secure,
        ] {
            api.post(route, &all, &[("Origin", origin)])
                .refused(403, "foreign-origin");
        }
        // What a form of another site can send without asking.
        let form = [("Content-Type", "text/plain")];
        api.send("POST", route, &form, &text)
            .refused(400, "bad-query");
        for host in ["evil.example", "127.0.0.1:1", "evil.example:80"] {
            api.post(route, &all, &[("Host", host)])
                .refused(421, "foreign-host");
        }
    }

    let mounted = Mounted::new(
        LlmlintApi::builder()
            .directory(machine.at("history"))
            .discovery(Vec::new())
            .tests(TestProgram::At {
                program: built("llmlint-test"),
                set: machine.test_settings().to_vec(),
            })
            .build()
            .unwrap(),
    );
    let count = json!({"keep": 0, "apply": false});
    for route in ["/prune", "/tests/prune"] {
        mounted
            .client
            .post(route, &all, &[])
            .refused(403, "removal-refused");
        // From its own page, which a proxy in front of the product may serve over https.
        let secure = format!("https://{}", mounted.client.address);
        for own in [vec![], vec![("Origin", secure.as_str())]] {
            let counted = mounted.client.post(route, &count, &own).document();
            assert_eq!(counted["applied"], false);
        }
        for origin in ["https://evil.example", "ftp://evil.example", "null"] {
            mounted
                .client
                .post(route, &count, &[("Origin", origin)])
                .refused(403, "foreign-origin");
            // Nor where the request names no host to compare it with.
            mounted
                .client
                .post(route, &count, &[("Origin", origin), ("Host", "")])
                .refused(403, "foreign-origin");
        }
    }
    assert_eq!((runs(&machine), suites(&machine)), (4, 2));
}
