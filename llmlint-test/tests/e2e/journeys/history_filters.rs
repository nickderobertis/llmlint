//! Each filter of `history cases` and `history evaluations` keeps the rows it names and
//! no others, a case shows its newest 20 runs, and a session leads to the newest lint
//! run judged in it.

// llmlint: ignore-file[e2e_not_mocked] these run the built llmlint-test and llmlint over real stores; the one stand-in is the repository's mock-oneharness fixture for the oneharness subprocess, which AGENTS.md makes the only thing the e2e suites stand in, and history_transcripts.rs drives the released oneharness

use llmlint_test::history::History;
use serde_json::{json, Value};

use super::history::{
    ask, id, kept_in, made_up, read, refused, rows, shop, suite, texts, two_cases, MadeUp,
};
use crate::support::*;

const SHOP: &str = "github.com/acme/shop";
const WEB: &str = "github.com/acme/web";

/// Suite runs of two repositories, each with a rule `small` of its own.
fn two_repositories() -> Sandbox {
    let s = Sandbox::new();
    let made = [
        made_up(
            SHOP,
            "2026-03-01T10:00:00Z",
            1,
            &[("menu", true), ("cart", false)],
        ),
        made_up(SHOP, "2026-03-02T10:00:00Z", 2, &[("menu", true)]),
        made_up(
            WEB,
            "2026-03-03T10:00:00Z",
            3,
            &[("menu", false), ("home", true)],
        ),
    ];
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        for one in &made {
            history
                .record(&one.suite, &one.evaluations, &one.wordings)
                .unwrap();
        }
    });
    s
}

#[test]
fn each_filter_of_the_cases_keeps_the_cases_it_names() {
    let s = two_repositories();
    let rule = format!("{WEB}/llmlint.yml#small");
    for (filter, expected) in [
        (
            vec!["--repository", SHOP],
            vec![(SHOP, "cart"), (SHOP, "menu")],
        ),
        (vec!["--rule", &rule], vec![(WEB, "home"), (WEB, "menu")]),
        (
            vec!["--rule", "small", "--status", "failed"],
            vec![(SHOP, "cart"), (WEB, "menu")],
        ),
        (
            vec!["--as-expected", "yes"],
            vec![(SHOP, "menu"), (WEB, "home")],
        ),
        (vec!["--search", "CART"], vec![(SHOP, "cart")]),
        (
            vec!["--search", "change 3"],
            vec![(WEB, "home"), (WEB, "menu")],
        ),
        (
            vec![
                "--repository",
                SHOP,
                "--repository",
                WEB,
                "--status",
                "passed",
            ],
            vec![(SHOP, "menu"), (WEB, "home")],
        ),
        (vec!["--rule", "large"], vec![]),
    ] {
        let found = ask(&s, &[&["cases", "--sort", "name"], &filter[..]].concat());
        let found = rows(&found, "rows");
        let mut found: Vec<(&str, &str)> = found
            .iter()
            .map(|row| {
                let text = |member: &str| row[member].as_str().unwrap();
                (text("repository"), text("name"))
            })
            .collect();
        found.sort_unstable();
        assert_eq!(found, expected, "{filter:?}");
    }
}

#[test]
fn a_suite_run_is_as_expected_by_the_cases_its_other_filters_pick() {
    let s = two_repositories();
    let shop = format!("{SHOP}/llmlint.yml#small");
    for (filter, expected) in [
        (vec!["--as-expected", "yes"], vec!["2"]),
        (vec!["--as-expected", "no"], vec!["3", "1"]),
        (
            vec!["--status", "passed", "--as-expected", "yes"],
            vec!["3", "2", "1"],
        ),
        (vec!["--status", "passed", "--as-expected", "no"], vec![]),
        (
            vec!["--status", "failed", "--as-expected", "no"],
            vec!["3", "1"],
        ),
        (vec!["--rule", &shop, "--as-expected", "no"], vec!["1"]),
    ] {
        let all = ["suites", "--since", "2026-01-01"];
        let found = ask(&s, &[&all, &filter[..]].concat());
        let ids = texts(&rows(&found, "rows"), "id");
        let serials: Vec<&str> = ids.iter().map(|id| &id[id.len() - 1..]).collect();
        assert_eq!(serials, expected, "{filter:?}");
    }
}

/// Each search finds by one thing only: what it names is said nowhere else.
#[test]
fn a_search_finds_a_row_by_everything_its_help_names() {
    let s = two_repositories();
    let commit = format!("{:040x}", 1);
    let found = |question: &[&str], search: &str, list: &str, member: &str| -> Vec<String> {
        let all = ["--since", "2026-01-01", "--search", search];
        texts(&rows(&ask(&s, &[question, &all].concat()), list), member)
    };
    let id = |day: usize| format!("2026030{day}T100000Z-000{day}");
    for (search, days) in [
        ("z-0002", vec![2]),
        ("ACME/WEB", vec![3]),
        ("srv/example", vec![3, 2, 1]),
        ("turn=2", vec![2]),
        ("home", vec![3]),
        ("change 1", vec![1]),
        (&commit, vec![1]),
    ] {
        let days: Vec<String> = days.into_iter().map(id).collect();
        assert_eq!(found(&["suites"], search, "rows", "id"), days, "{search}");
    }
    for (search, names) in [
        ("cart", vec!["cart"]),
        ("ACME/WEB", vec!["home", "menu"]),
        (&commit, vec!["cart"]),
    ] {
        let cases = ["cases", "--sort", "name"];
        assert_eq!(found(&cases, search, "rows", "name"), names, "{search}");
    }
    let rule = format!("{SHOP}/llmlint.yml#small");
    for (search, names) in [
        ("cart", vec!["cart"]),
        ("ACME/SHOP", vec!["menu", "cart", "menu"]),
        ("change 1", vec!["cart", "menu"]),
        (&commit, vec!["cart", "menu"]),
        ("ACME/WEB", vec![]),
    ] {
        let judged = ["evaluations", "--rule", &rule];
        let found = found(&judged, search, "evaluations", "case");
        assert_eq!(found, names, "{search}");
    }
}

#[test]
fn a_wording_is_dated_by_the_first_and_last_suite_run_that_judged_it() {
    let s = two_repositories();
    let rule = format!("{SHOP}/llmlint.yml#small");
    let found = ask(
        &s,
        &["evaluations", "--rule", &rule, "--since", "2026-01-01"],
    );
    let wordings = rows(&found, "versions");
    assert_eq!(texts(&wordings, "first_seen"), ["2026-03-01T10:00:00Z"]);
    assert_eq!(texts(&wordings, "last_seen"), ["2026-03-02T10:00:00Z"]);
}

#[test]
fn each_filter_of_the_evaluations_keeps_and_counts_the_ones_it_names() {
    let s = two_repositories();
    let rule = format!("{SHOP}/llmlint.yml#small");
    let judged = |filter: &[&str]| -> Vec<(String, String)> {
        let all = ["evaluations", "--rule", &rule, "--since", "2026-01-01"];
        let found = ask(&s, &[&all, filter].concat());
        let list = rows(&found, "evaluations");
        // The counts are of what is listed.
        assert_eq!(found["counts"]["fail"], list.len(), "{filter:?}");
        let commit = |row: &Value| row["commit"].as_str().unwrap()[39..].to_string();
        let commits: Vec<String> = list.iter().map(commit).collect();
        texts(&list, "case").into_iter().zip(commits).collect()
    };
    let of = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        rows.iter()
            .map(|(c, n)| (c.to_string(), n.to_string()))
            .collect()
    };
    assert_eq!(
        judged(&[]),
        of(&[("menu", "2"), ("cart", "1"), ("menu", "1")])
    );
    assert_eq!(judged(&["--repository", WEB]), of(&[]));
    assert_eq!(judged(&["--repository", SHOP]).len(), 3);
    assert_eq!(judged(&["--status", "failed"]), of(&[("cart", "1")]));
    let expected = of(&[("menu", "2"), ("menu", "1")]);
    assert_eq!(judged(&["--as-expected", "yes"]), expected);
    assert_eq!(judged(&["--search", "reason 2"]), of(&[("menu", "2")]));
    assert_eq!(
        judged(&["--until", "2026-03-01"]),
        of(&[("cart", "1"), ("menu", "1")])
    );
}

#[test]
fn a_case_shows_its_newest_twenty_runs_oldest_first() {
    let s = Sandbox::new();
    let started = |n: usize| format!("2026-03-{:02}T10:00:00Z", n + 1);
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        for n in 0..23 {
            let one = made_up(SHOP, &started(n), n, &[("menu", n % 2 == 0)]);
            history
                .record(&one.suite, &one.evaluations, &one.wordings)
                .unwrap();
        }
    });
    let recent = rows(&ask(&s, &["cases"])["rows"][0], "recent");
    let expected: Vec<String> = (3..23).map(started).collect();
    assert_eq!(texts(&recent, "timestamp"), expected);
}

/// Another writer's moments may be finer than a second.
#[test]
fn moments_within_one_second_are_in_order_and_filtered_as_such() {
    let s = Sandbox::new();
    let moments = [
        "2026-03-01T10:00:00Z",
        "2026-03-01T10:00:00.25Z",
        "2026-03-01T10:00:00.5Z",
        "2026-03-01T10:00:01Z",
    ];
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        for (serial, moment) in moments.iter().enumerate() {
            let one = made_up(SHOP, moment, serial, &[("menu", true)]);
            history
                .record(&one.suite, &one.evaluations, &one.wordings)
                .unwrap();
        }
    });
    let started = |args: &[&str]| -> Vec<String> {
        let found = ask(&s, &[&["suites", "--sort", "oldest"], args].concat());
        texts(&rows(&found, "rows"), "started")
    };
    assert_eq!(started(&["--since", "2026-03-01"]), moments);
    assert_eq!(
        started(&["--since", moments[1], "--until", moments[2]]),
        moments[1..3]
    );
    let first = ask(&s, &["suites", "--since", "2026-03-01", "--limit", "2"]);
    let next = first["next_cursor"].as_str().unwrap();
    let next = ask(&s, &["suites", "--cursor", next]);
    let pages = [rows(&first, "rows"), rows(&next, "rows")].concat();
    assert!(texts(&pages, "started").iter().rev().eq(moments.iter()));
}

#[test]
fn a_session_leads_to_the_newest_lint_run_judged_in_it() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    // A harness names its sessions within one store, so two stores repeat a name.
    let run = |store: &str| -> String {
        let store = s.base().join(store);
        let out = s
            .cmd(&["run", "split", "--format", "json"])
            .env("LLMLINT_MOCK_HISTORY", store)
            .output()
            .unwrap();
        id(&parse(&out))
    };
    let (older, newer) = (run("one"), run("two"));
    let session = |suite: &str| {
        let run = ask(&s, &["run", suite, "split"]);
        run["run"]["conversations"][0]["session"].clone()
    };
    let shared = session(&newer);
    assert_eq!(session(&older), shared);
    let found = ask(&s, &["run", "--session", shared.as_str().unwrap()]);
    assert_eq!(
        (&found["suite"], &found["case"]),
        (&json!(newer), &json!("split"))
    );
    // One no harness kept a session of is found by none.
    suite(&s, &["split"]);
    assert_eq!(
        ask(&s, &["run", "--session", shared.as_str().unwrap()]),
        found
    );
}

/// Every way a rule can come out of a lint run is counted as what it was.
#[test]
fn a_rule_not_judged_is_counted_by_why() {
    let (s, _, _) = shop("shop");
    // Assembled, so this repository's own directive scan does not read it as one here.
    let ignored = format!("// llmlint: {}[quiet]", "ignore-file");
    s.write(
        "llmlint.yml",
        "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
         - { name: small, description: \"Functions are small.\" }\n  \
         - { name: quiet, description: \"Nothing is said.\" }\n  \
         - { name: elsewhere, description: \"Docs hold.\", files: { include: [\"docs/**\"] } }\n",
    )
    .write(
        "src/a.rs",
        &format!("{ignored} it has to say something\nfn a() {{}}\n"),
    );
    let changed = s.commit("Say something");
    s.cases(&case_yaml(
        &s,
        "said",
        &changed,
        "    expect:\n      - { rule: small, result: fail }\n",
    ));
    suite(&s, &["--all-rules"]);
    let broken = s
        .cmd(&["run", "--format", "json"])
        .env("LLMLINT_MOCK_FAIL_SCHEMA", "1")
        .output()
        .unwrap();
    assert_eq!(parse(&broken)["summary"]["errored"], 1);
    for (rule, expected) in [
        ("small", json!({"fail": 1, "errored": 1})),
        ("quiet", json!({"ignored": 1})),
        ("elsewhere", json!({"skipped": 1})),
    ] {
        let mut counts = ask(&s, &["evaluations", "--rule", rule])["counts"].clone();
        let counts = counts.as_object_mut().unwrap();
        counts.retain(|_, count| *count != 0);
        assert_eq!(json!(counts), expected, "{rule}");
        let text = read(&s, &["evaluations", "--rule", rule]);
        for outcome in expected.as_object().unwrap().keys() {
            assert!(text.contains(&format!("  {outcome}  said\n")), "{text}");
        }
    }

    // A case that asks only for a rule not judged has no conversation to show.
    s.cases(&case_yaml(
        &s,
        "unasked",
        &changed,
        "    expect:\n      - { rule: elsewhere, result: pass }\n",
    ));
    let unasked = id(&suite(&s, &[]));
    let text = read(&s, &["suite", &unasked]);
    assert!(
        text.contains("NOT MET elsewhere: result pass (llmlint: skipped)"),
        "{text}"
    );
    let error = refused(&s, &["conversation", &unasked, "unasked", "0"]);
    assert!(error.contains("has no conversation"), "{error}");
}

#[test]
fn a_rationale_expected_is_kept_beside_the_one_llmlint_gave() {
    let (s, first, _) = shop("shop");
    s.cases(&case_yaml(
        &s,
        "split",
        &first,
        "    expect:\n      - { rule: small, rationale: \"names both things\" }\n",
    ));
    let kept = id(&suite(&s, &[]));
    let expectation = ask(&s, &["suite", &kept])["cases"][0]["expectations"][0].clone();
    assert_eq!(
        (&expectation["kind"], &expectation["expected"]),
        (&json!("rationale"), &json!("names both things"))
    );
    assert_eq!(expectation["rationale"], "add_b does two things.");
    let text = read(&s, &["suite", &kept]);
    assert!(
        text.contains("small: rationale \"names both things\" (llmlint: fail)"),
        "{text}"
    );
    // A search finds what a violation says, as it does a rationale.
    for (search, found) in [("split it", 1), ("src/a.rs", 1), ("no such words", 0)] {
        let asked = ["evaluations", "--rule", "small", "--search", search];
        assert_eq!(ask(&s, &asked)["total"], found, "{search}");
    }
}

/// The suite run's label is what finds the lint runs of a killed one, so none that
/// `llmlint.args` gives stands in its place.
#[test]
fn a_label_of_the_users_own_never_takes_the_suite_runs_place() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let args = r#"llmlint.args=["--label", "llmlint-test.suite=mine", "--label", "team=shop"]"#;
    let kept = id(&suite(&s, &["split", "--set", args]));
    let labels = &ask(&s, &["run", &kept, "split"])["run"]["labels"];
    assert_eq!(*labels, json!({"llmlint-test.suite": kept, "team": "shop"}));
}

#[test]
fn a_suite_run_that_disagrees_with_itself_is_not_recorded() {
    let s = Sandbox::new();
    let good = || made_up(SHOP, "2026-03-01T10:00:00Z", 1, &[("menu", true)]);
    let mut miscounted = good();
    miscounted.suite.row.case_count = 2;
    let mut overcounted = good();
    overcounted.suite.row.passed_count = 0;
    let mut stray = good();
    stray.evaluations[0].evaluation.case = "cart".try_into().unwrap();
    let mut twice = good();
    twice.evaluations.push(twice.evaluations[0].clone());
    let mut unworded = good();
    unworded.wordings.clear();
    let namesakes = made_up(
        SHOP,
        "2026-03-01T10:00:00Z",
        1,
        &[("menu", true), ("menu", true)],
    );
    let namesakes = MadeUp {
        evaluations: Vec::new(),
        ..namesakes
    };
    let mut unnamed = good();
    unnamed.suite.row.id = "../outside".to_string().try_into().unwrap();
    unnamed.evaluations.clear();
    s.with_wired_env(&[], || {
        let history = History::open(&[]).unwrap();
        for (one, says) in [
            (miscounted, "does not agree with itself"),
            (overcounted, "does not agree with itself"),
            (stray, "does not agree with itself"),
            (twice, "does not agree with itself"),
            (unworded, "does not agree with itself"),
            (namesakes, "does not agree with itself"),
            (unnamed, "can name its files"),
        ] {
            let refused = history.record(&one.suite, &one.evaluations, &one.wordings);
            let error = refused.unwrap_err().to_string();
            assert!(error.contains(says), "{error}");
        }
    });
    assert!(!kept_in(&s).exists(), "nothing was written");
}
