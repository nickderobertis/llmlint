//! What a route answers where it has no document to give.

use crate::support::*;

#[test]
fn a_question_that_cannot_be_answered_is_refused_in_one_shape() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let api = served.api();
    let failing = machine.run_id("failing");
    let first = machine.suite_id("first");

    // Nothing there of that name.
    for (route, asked) in [
        ("/run", vec![("id", "nobody")]),
        ("/diff", vec![("run", "nobody")]),
        ("/conversation", vec![("run", "nobody"), ("index", "0")]),
        ("/conversation", vec![("run", failing), ("index", "7")]),
        (
            "/rule",
            vec![("id", "github.com/acme/shop/llmlint.yml#nobody")],
        ),
        ("/nobody", vec![]),
        ("/tests/nobody", vec![]),
        ("/tests/suite", vec![("id", "nobody")]),
        ("/tests/case", vec![("name", "nobody")]),
        ("/tests/run", vec![("suite", first), ("case", "nobody")]),
        (
            "/tests/diff",
            vec![("suite", "nobody"), ("case", "bare_word")],
        ),
        (
            "/tests/conversation",
            vec![("suite", first), ("case", "nobody"), ("index", "0")],
        ),
        ("/tests/evaluations", vec![("rule", "nobody")]),
    ] {
        api.ask(route, &asked).refused(404, "not-found");
    }

    for (route, cursor) in [
        ("/runs", "x"),
        ("/rules", "~~many~a~b"),
        ("/tests/cases", "x"),
        ("/tests/suites", "x~~0~a~b"),
    ] {
        api.ask(route, &[("cursor", cursor)])
            .refused(400, "bad-cursor");
    }
    let asked = [("id", "errors_say"), ("cursor", "a b")];
    api.ask("/rule", &asked).refused(400, "bad-cursor");

    // A filter no command has, one it cannot read, one given twice or left out. Each is
    // named.
    for (route, asked, named) in [
        ("/overview", vec![("colour", "red")], "colour"),
        ("/overview", vec![("cursor", "x")], "cursor"),
        // Given and left empty is neither left out nor a filter there is.
        ("/overview", vec![("colour", "")], "colour"),
        ("/runs", vec![("limit", "")], "limit"),
        ("/runs", vec![("repository", "")], "repository"),
        ("/runs", vec![("outcome", "maybe")], "outcome"),
        ("/runs", vec![("since", "yesterday")], "since"),
        ("/runs", vec![("limit", "0")], "limit"),
        ("/runs", vec![("sort", "sideways")], "sort"),
        ("/runs", vec![("label", "turn")], "label"),
        ("/runs", vec![("repository", "shop")], "repository"),
        ("/runs", vec![("search", "a"), ("search", "b")], "search"),
        ("/run", vec![], "id"),
        ("/run", vec![("id", failing), ("run", failing)], "run"),
        ("/conversation", vec![("run", failing)], "index"),
        (
            "/conversation",
            vec![("run", failing), ("index", "-1")],
            "index",
        ),
        ("/rule", vec![("id", "two words")], "id"),
        (
            "/rule",
            vec![("id", "errors_say"), ("rule", "docs_hold")],
            "rule",
        ),
        ("/usage", vec![("limit", "3")], "limit"),
        ("/links", vec![("limit", "3")], "limit"),
        ("/tests", vec![("limit", "3")], "limit"),
        ("/tests/usage", vec![("limit", "3")], "limit"),
        ("/tests/cases", vec![("outcome", "fail")], "outcome"),
        (
            "/tests/cases",
            vec![("as_expected", "maybe")],
            "as-expected",
        ),
        ("/tests/cases", vec![("since", "yesterday")], "since"),
        ("/tests/cases", vec![("limit", "none")], "limit"),
        ("/tests/case", vec![], "name"),
        ("/tests/evaluations", vec![], "rule"),
        ("/tests/run", vec![("suite", first)], "case"),
    ] {
        let words = api.ask(route, &asked).refused(400, "bad-query");
        assert!(words.contains(named), "{route} {asked:?}: {words}");
    }
    // By name only where one rule has it, whose ids the refusal gives.
    let words = api.ask("/rule", &[("id", "money_is_exact")]);
    assert!(words.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("github.com/acme/billing/llmlint.yml#money_is_exact"));

    // An argument that looks like a flag is one name of nothing.
    api.ask("/tests/suite", &[("id", "--help")])
        .refused(404, "not-found");
    api.ask("/tests/case", &[("name", "--set=history.dir=/")])
        .refused(404, "not-found");

    for (method, route) in [
        ("POST", "/runs"),
        ("GET", "/prune"),
        ("DELETE", "/run"),
        ("GET", "/tests/prune"),
    ] {
        api.send(method, route, &[], "").refused(405, "bad-method");
    }
}

#[test]
fn a_history_a_later_llmlint_wrote_is_told_and_harms_nothing_of_the_others() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let form = r#"{"form": 99, "llmlint": "9.1.0"}"#;
    std::fs::write(machine.at("history/store/form.json"), form).unwrap();
    let words = served.api().get("/runs").refused(500, "failed");
    assert!(words.contains("9.1.0"), "{words}");
    assert_eq!(served.api().get("/tests/suites").status, 200);
    // One that is there already is told of before anything is served.
    let mut command = machine.command(built("llmlint-ui"));
    command.args(["serve", "--no-discovery", "--dir"]);
    let out = command.arg(machine.at("history")).output().unwrap();
    assert_eq!((out.status.code(), out.stdout.len()), (Some(2), 0));
    assert!(String::from_utf8_lossy(&out.stderr).contains("9.1.0"));
}
