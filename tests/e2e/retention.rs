//! What history keeps, for how long, for whose eyes, and what removing it removes.
//! The same journey beside a released older llmlint is `llmlint-e2e-released`'s.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); every journey runs the real llmlint over real repositories and a real history directory

use std::collections::BTreeSet;
use std::time::Duration;

use llmlint::history::documents::Outcome;
use serde_json::json;

use super::history_support::*;
use super::*;

const MARKER: &str = "a_line_only_the_diff_holds";

fn shop(machine: &Machine) -> Checkout<'_> {
    one_rule(machine, "shop", "")
}

/// A repository with one rule and one uncommitted line, and `extra` in its config.
fn one_rule<'a>(machine: &'a Machine, name: &str, extra: &str) -> Checkout<'a> {
    let config = format!(
        "version: 1\nfiles:\n  include: [\"src/**\"]\n{extra}rules:\n  \
         - {{ name: errors_say, description: \"{RULE} In {name}.\" }}\n"
    );
    let files = [
        ("llmlint.yml", config.as_str()),
        ("src/a.rs", "fn a() {}\n"),
    ];
    let checkout = machine.repository(name, &format!("https://github.com/acme/{name}"), &files);
    checkout.write("src/a.rs", &format!("fn a() {{}}\n// {MARKER} of {name}\n"));
    checkout
}

fn verdicts() -> Value {
    json!({"errors_say": true})
}

fn total(directory: &Path) -> u64 {
    tree(directory).iter().map(|(_, size)| size).sum()
}

/// What an llmlint before this history layout leaves: one record, open to others.
fn older_record(directory: &Path, id: &str, name: &str) {
    let record = json!({
        "id": id, "timestamp": "2026-01-02T03:04:05Z", "llmlint_version": "0.4.2",
        "command": "lint", "cwd": "/srv/example/old", "exit_code": 1,
        "config_files": ["llmlint.yml"], "labels": {"turn": "1"},
        "summary": {"total": 1, "passed": 0, "failed": 1, "skipped": 0, "errored": 0},
        "rules": [{"name": name, "outcome": "fail", "votes_total": 1, "votes_hold": 0,
                   "rationale": "It says nothing."}],
        "errors": [],
    });
    fs::create_dir_all(directory).unwrap();
    fs::write(directory.join(format!("{id}.json")), record.to_string()).unwrap();
}

#[test]
fn every_run_is_kept_however_many_end_together() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let kept: BTreeSet<String> = thread::scope(|s| {
        let writers: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    (0..14)
                        .map(|_| shop.lint(&[], verdicts()))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        writers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    assert_eq!(kept.len(), 112, "each run has an id of its own");
    let listed = |machine: &Machine| -> BTreeSet<String> {
        machine.runs(&["--limit", "500"]).into_iter().collect()
    };
    assert_eq!(listed(&machine), kept);

    // Files that are no run change nothing.
    let runs = machine.history().join("store/runs");
    fs::write(runs.join("20260101T000000Z-torn.json"), "{\"id\": \"2026").unwrap();
    fs::write(runs.join("notes.txt"), "mine").unwrap();
    fs::write(machine.history().join("other.json"), "{\"some\": \"file\"}").unwrap();
    assert_eq!(listed(&machine), kept);

    // One of them torn after the fact is passed over, and the rest stand.
    let mut kept = kept;
    let torn = kept.pop_first().unwrap();
    fs::write(runs.join(format!("{torn}.json")), "{").unwrap();
    assert_eq!(listed(&machine), kept);

    // The index is only a summary of the runs.
    let since = ["--since", "2000-01-01"];
    let answers = |machine: &Machine| {
        [
            vec!["history", "overview"],
            vec!["history", "runs", "--limit", "7"],
            vec!["history", "rules"],
            vec!["history", "rule", "errors_say"],
        ]
        .map(|question| machine.ask(&[question.as_slice(), &since].concat()))
    };
    let before = answers(&machine);
    fs::remove_dir_all(machine.history().join("store/index")).unwrap();
    assert_eq!(answers(&machine), before);
    assert_eq!(
        answers(&machine),
        before,
        "and again from the index rebuilt"
    );
}

#[test]
fn a_damaged_store_answers_with_what_is_left_of_it() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let store = machine.history().join("store");
    let runs: Vec<String> = (0..4)
        .map(|n| {
            shop.write("src/a.rs", &format!("fn a() {{}}\n// {MARKER} {n}\n"));
            shop.lint(&["--diff"], verdicts())
        })
        .collect();
    let whole = machine.ask(&["history", "runs"]);

    // The index: a line cut short, one that contradicts its rules, a list gone.
    let index = store.join("index/runs.ndjson");
    let text = fs::read_to_string(&index).unwrap();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    lines[0].truncate(40);
    lines[1] = lines[1].replace("\"outcomes\":\"p\"", "\"outcomes\":\"pp\"");
    lines[2] = lines[2].replace("\"outcomes\":\"p\"", "\"outcomes\":\"?\"");
    let damaged = lines.join("\n");
    assert_eq!(
        damaged.matches("\"pp\"").count() + damaged.matches("\"?\"").count(),
        2
    );
    fs::write(&index, &damaged).unwrap();
    assert_eq!(machine.ask(&["history", "runs"]), whole);
    // Counts that say something else than the outcomes beside them.
    let contradicting = text.replace("\"pass\":1,\"fail\":0", "\"pass\":0,\"fail\":1");
    assert_ne!(contradicting, text);
    fs::write(&index, contradicting).unwrap();
    assert_eq!(machine.ask(&["history", "runs"]), whole);
    fs::write(&index, text).unwrap();
    fs::remove_dir_all(store.join("index/rules")).unwrap();
    assert_eq!(machine.ask(&["history", "runs"]), whole);

    // A list that lost its texts must not cost a run its own when another goes.
    let lists: Vec<PathBuf> = tree(&store.join("index/rules"))
        .into_iter()
        .map(|f| f.0)
        .collect();
    for list in &lists {
        let mut emptied: Value = serde_json::from_str(&fs::read_to_string(list).unwrap()).unwrap();
        emptied["texts"] = json!([]);
        fs::write(list, emptied.to_string()).unwrap();
    }
    shop.write("src/a.rs", "fn a() {}\n// one more\n");
    let extra = shop.lint(&["--diff"], verdicts());
    machine.ask(&["history", "prune", "--run", &extra, "--yes"]);
    assert_eq!(
        machine.ask(&["history", "run", &runs[0]])["recorded"],
        "full"
    );
    assert_eq!(machine.ask(&["history", "runs"]), whole);

    // A diff's text: gone, then unreadable.
    let patches: Vec<PathBuf> = tree(&store.join("patches"))
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(patches.len(), runs.len());
    fs::write(&patches[0], "not compressed").unwrap();
    fs::remove_file(&patches[1]).unwrap();
    let mut states: Vec<Value> = runs
        .iter()
        .map(|run| {
            let diff = machine.ask(&["history", "diff", run]);
            assert_eq!(diff["patch"].is_null(), !diff["unavailable"].is_null());
            diff["unavailable"].clone()
        })
        .collect();
    states.sort_by_key(Value::to_string);
    assert_eq!(
        states,
        [
            json!("missing"),
            json!("unreadable"),
            Value::Null,
            Value::Null
        ]
    );

    // What only the facts said is gone with them, and the outcomes are left.
    fs::write(store.join(format!("facts/{}.json.gz", runs[0])), "torn").unwrap();
    fs::remove_file(store.join(format!("facts/{}.json.gz", runs[1]))).unwrap();
    for run in &runs[..2] {
        let left = machine.ask(&["history", "run", run]);
        assert_eq!(left["recorded"], "outcomes-only");
        assert_eq!(left["outcomes"][0]["outcome"], "pass");
        assert_eq!(left["repository"], Value::Null);
    }

    // A rule whose text is gone is not listed, and every other answer stands.
    let mut texts = tree(&store.join("texts")).into_iter().map(|f| f.0);
    let rule_text = texts
        .find(|path| fs::read_to_string(path).unwrap().contains(RULE))
        .unwrap();
    let kept = fs::read_to_string(&rule_text).unwrap();
    fs::remove_file(&rule_text).unwrap();
    assert_eq!(machine.ask(&["history", "rules"])["total"], 0);
    let left = machine.ask(&["history", "run", &runs[3]]);
    assert_eq!(left["recorded"], "outcomes-only");
    assert_eq!(machine.runs(&[]).len(), runs.len());
    fs::write(&rule_text, kept).unwrap();
    assert_eq!(machine.ask(&["history", "rules"])["total"], 1);

    // While what one run needs is unknown, a prune keeps every shared file.
    let shared = |store: &Path| [tree(&store.join("texts")), tree(&store.join("patches"))];
    let before = shared(&store);
    machine.ask(&["history", "prune", "--run", &runs[3], "--yes"]);
    assert!(!machine.runs(&[]).contains(&runs[3]));
    assert_eq!(shared(&store), before);
    let runs = &runs[..3];

    // A name in a stored file is never followed out of the store.
    let secret = machine.p.path().join("secret.txt");
    fs::write(&secret, "outside").unwrap();
    let facts = store.join(format!("facts/{}.json.gz", runs[2]));
    let mut plain = String::new();
    let packed = fs::read(&facts).unwrap();
    flate2::read::GzDecoder::new(packed.as_slice())
        .read_to_string(&mut plain)
        .unwrap();
    let mut value: Value = serde_json::from_str(&plain).unwrap();
    value["texts"][0] = json!(secret);
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), Default::default());
    packed.write_all(value.to_string().as_bytes()).unwrap();
    fs::write(&facts, packed.finish().unwrap()).unwrap();
    let answer = machine.ask(&["history", "run", &runs[2]]);
    assert_eq!(answer["recorded"], "outcomes-only", "{answer:#}");
    assert!(!answer.to_string().contains("outside"), "{answer:#}");

    // What a writer stopped midway left is cleared by the next, and nothing else.
    fs::write(store.join("partial/abandoned.json"), "{").unwrap();
    let next = shop.lint(&[], verdicts());
    assert!(!store.join("partial/abandoned.json").exists());
    let listed: BTreeSet<String> = machine.runs(&[]).into_iter().collect();
    assert_eq!(listed, runs.iter().cloned().chain([next]).collect());
}

#[test]
fn a_shared_text_that_changed_is_damage_until_a_run_mends_it() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let store = machine.history().join("store");
    let run = shop.lint(&["--diff"], verdicts());
    let whole = machine.ask(&["history", "run", &run]);
    let diff = machine.ask(&["history", "diff", &run]);
    let files = |name: &str| tree(&store.join(name)).into_iter().map(|f| f.0);
    let rule_text = files("texts")
        .find(|path| fs::read_to_string(path).unwrap().contains(RULE))
        .unwrap();
    let patch = files("patches").next().unwrap();

    // Each is still a readable file, of something this run never said.
    fs::write(&rule_text, "Another rule entirely.").unwrap();
    let mut other = flate2::write::GzEncoder::new(Vec::new(), Default::default());
    other.write_all(b"diff --git a/other b/other\n").unwrap();
    fs::write(&patch, other.finish().unwrap()).unwrap();
    let damaged = machine.ask(&["history", "run", &run]);
    assert_eq!(damaged["recorded"], "outcomes-only", "{damaged:#}");
    assert_eq!(damaged["outcomes"][0]["outcome"], "pass");
    assert!(!damaged.to_string().contains("Another rule"), "{damaged:#}");
    let unread = machine.ask(&["history", "diff", &run]);
    assert_eq!(unread["patch"], Value::Null, "{unread:#}");

    // The next run under the same rule and over the same diff stores both again.
    shop.lint(&["--diff"], verdicts());
    assert_eq!(machine.ask(&["history", "run", &run]), whole);
    assert_eq!(machine.ask(&["history", "diff", &run]), diff);
}

#[test]
fn a_damaged_list_of_the_index_is_mended_once() {
    let machine = Machine::new();
    let shop = shop(&machine);
    shop.lint(&[], verdicts());
    let whole = machine.ask(&["history", "rules"]);
    let index = machine.history().join("store/index");
    let list = tree(&index.join("rules")).remove(0).0;
    fs::write(&list, "{}").unwrap();

    assert_eq!(machine.ask(&["history", "rules"]), whole);
    let mended = tree(&index);
    assert_ne!(fs::read_to_string(&list).unwrap(), "{}");

    // Asked again, there is nothing left to read again or to write.
    assert_eq!(machine.ask(&["history", "rules"]), whole);
    assert_eq!(tree(&index), mended);
}

#[cfg(unix)]
#[test]
fn a_history_that_cannot_be_written_can_still_be_asked() {
    use std::os::unix::fs::PermissionsExt;
    let machine = Machine::new();
    let shop = shop(&machine);
    shop.lint(&[], verdicts());
    let store = machine.history().join("store");
    let whole = machine.ask(&["history", "rules"]);
    fs::remove_dir_all(store.join("index")).unwrap();
    let allow = |mode| fs::set_permissions(&store, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let answer = machine.ask(&["history", "rules"]);
    let rebuilt = store.join("index").exists();
    allow(0o700);
    assert_eq!(answer, whole);
    // An account that ignores permissions writes it all the same.
    let ignores_permissions = std::process::Command::new("id").arg("-u").output().unwrap();
    assert_eq!(rebuilt, ignores_permissions.stdout.starts_with(b"0\n"));
}

#[test]
fn the_last_of_two_opposite_flags_wins() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let run = |flags: &[&str]| {
        let args = [&["--diff"], flags].concat();
        let out = shop
            .command(&args, verdicts())
            .args(["--format", "json"])
            .output();
        let report: Value = serde_json::from_slice(&out.unwrap().stdout).unwrap();
        report["history_id"].as_str().map(String::from)
    };
    assert_eq!(run(&["--history", "--no-history"]), None);
    assert!(run(&["--no-history", "--history"]).is_some());
    // The flag is above the older off-switch too.
    for (flags, records) in [(vec![], false), (vec!["--history"], true)] {
        let mut command = shop.command(&flags, verdicts());
        command
            .env("LLMLINT_NO_HISTORY", "1")
            .args(["--format", "json"]);
        let report: Value = serde_json::from_slice(&command.output().unwrap().stdout).unwrap();
        assert_eq!(report.get("history_id").is_some(), records, "{flags:?}");
    }
    for (flags, kept) in [
        (["--history-diffs", "--no-history-diffs"], false),
        (["--no-history-diffs", "--history-diffs"], true),
    ] {
        let id = run(&flags).unwrap();
        let diff = machine.ask(&["history", "diff", &id]);
        assert_eq!(diff["diff"]["patch"], kept, "{flags:?}");
    }
}

#[test]
fn an_older_llmlints_runs_show_what_it_recorded_and_no_more() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let old = "20260102T030405Z-1a2b3";
    older_record(&machine.history(), old, "errors_say");
    let since = ["--since", "2026-01-01"];
    let check = |machine: &Machine, expected: &[&str]| {
        assert_eq!(machine.runs(&since), expected);
        let run = machine.ask(&["history", "run", old]);
        assert_eq!(run["recorded"], "outcomes-only");
        assert_eq!(run["repository"], Value::Null);
        assert_eq!(run["rule_set"], Value::Null);
        assert_eq!(run["outcomes"][0]["rule_id"], "#errors_say");
        assert_eq!(run["outcomes"][0]["rationale"], "It says nothing.");
        let diff = machine.ask(&["history", "diff", old]);
        assert_eq!(diff["unavailable"], "not-recorded");
    };
    check(&machine, &[old]);
    // Alone, it names a rule it never defined.
    let said = machine.refusal(&["history", "rule", "errors_say"]);
    assert!(said.contains("older llmlint"), "{said}");

    let new = shop.lint(&[], verdicts());
    // What that llmlint does once it holds more than it keeps.
    fs::remove_file(machine.history().join(format!("{old}.json"))).unwrap();
    check(&machine, &[new.as_str(), old]);
    let listing = machine.text(&["history"]);
    assert!(listing.contains(old) && listing.contains(&new), "{listing}");
    let shown = machine.text(&["history", old]);
    assert!(shown.contains("rationale: It says nothing."), "{shown}");
    // Its name does not make the defined rule's ambiguous.
    assert_eq!(machine.ask(&["history", "rule", "errors_say"])["total"], 1);
}

#[test]
fn a_diff_is_told_to_a_person_whatever_became_of_its_text() {
    let machine = Machine::new();
    let shop = shop(&machine);
    let old = "20260102T030405Z-1a2b3";
    older_record(&machine.history(), old, "errors_say");
    let whole_files = shop.lint(&[], verdicts());
    let kept = shop.lint(&["--diff"], verdicts());
    let without = shop.lint(&["--diff", "--no-history-diffs"], verdicts());
    fs::write(shop.path.join("src/logo.png"), b"\x89PNG\r\n\x1a\n\0\0").unwrap();
    shop.commit();
    let binary = shop.lint(&["--diff", "--diff-base", "HEAD~1"], verdicts());

    let told = |run: &str| machine.text(&["history", "diff", run]);
    let changed = "..working tree\n  src/a.rs  +1 -0\n";
    let text = told(&kept);
    let patch = machine.ask(&["history", "diff", &kept])["patch"].clone();
    assert!(text.starts_with(&format!("Run {kept}\n")), "{text}");
    assert!(text.contains(changed), "{text}");
    assert!(text.contains(patch.as_str().unwrap()), "{text}");
    let text = told(&without);
    assert!(text.contains(changed) && !text.contains(MARKER), "{text}");
    assert!(
        text.contains("Its text was not kept (history.diffs was off)."),
        "{text}"
    );
    let text = told(&whole_files);
    assert!(
        text.contains("It judged whole files, not a change."),
        "{text}"
    );
    let text = told(old);
    assert!(
        text.contains("An older llmlint recorded it, without what it judged."),
        "{text}"
    );

    // A binary file has no lines to count.
    let run = machine.ask(&["history", "run", &binary]);
    let files = run["diff"]["files"].as_array().unwrap();
    let logo = json!({"path": "src/logo.png", "added": null, "removed": null});
    assert!(files.contains(&logo), "{files:#?}");
    let text = told(&binary);
    assert!(text.contains("  src/logo.png  binary\n"), "{text}");

    for (name, _) in tree(&machine.history().join("store/patches")) {
        fs::write(name, "not compressed").unwrap();
    }
    let text = told(&kept);
    assert!(
        text.contains(changed) && text.contains("Its text is unreadable."),
        "{text}"
    );
    fs::remove_dir_all(machine.history().join("store/patches")).unwrap();
    let text = told(&kept);
    assert!(
        text.contains(changed) && text.contains("Its text is missing."),
        "{text}"
    );
}

#[test]
fn usage_is_what_is_on_disk_and_a_prune_removes_only_what_nothing_else_needs() {
    let machine = Machine::new();
    let (shop, billing) = (shop(&machine), one_rule(&machine, "billing", ""));
    let first = shop.lint(&["--diff"], verdicts());
    let second = shop.lint(&["--diff"], verdicts());
    let other = billing.lint(&["--diff"], verdicts());
    older_record(&machine.history(), "20260102T030405Z-1a2b3", "errors_say");
    let last = billing.lint(&["--diff"], verdicts());

    let usage = |machine: &Machine| {
        let usage = machine.ask(&["history", "usage"]);
        assert_eq!(usage["bytes"], total(&machine.history()), "{usage:#}");
        let rows = usage["repositories"].as_array().unwrap();
        let of_all: u64 = rows.iter().map(|r| r["bytes"].as_u64().unwrap()).sum();
        assert_eq!(
            usage["bytes"], of_all,
            "each byte is some repository's: {usage:#}"
        );
        usage
    };
    let before = usage(&machine);
    assert_eq!(before["runs"], 5);
    assert_eq!(before["oldest"], "2026-01-02T03:04:05Z");
    let patches = machine.history().join("store/patches");
    assert_eq!(before["diff_bytes"], total(&patches));
    assert_eq!(
        tree(&patches).len(),
        2,
        "one diff of each repository, stored once"
    );

    // Counted, then removed: the same answer, and only the second changes a file.
    let prune = |machine: &Machine, which: &[&str]| {
        let args = [&["history", "prune"], which].concat();
        let files = tree(&machine.history());
        let would = machine.ask(&args);
        assert_eq!(would["applied"], false);
        assert_eq!(
            tree(&machine.history()),
            files,
            "nothing is removed unasked"
        );
        let said = machine.text(&args);
        assert!(said.contains("Nothing was removed; add --yes"), "{said}");
        let bytes = usage(machine)["bytes"].as_u64().unwrap();
        let did = machine.ask(&[&args[..], &["--yes"]].concat());
        assert_eq!(did["applied"], true);
        assert_eq!(
            (&did["runs"], &did["bytes"]),
            (&would["runs"], &would["bytes"])
        );
        let left = usage(machine)["bytes"].as_u64().unwrap();
        assert_eq!(bytes - left, did["bytes"].as_u64().unwrap());
        did["runs"].as_u64().unwrap()
    };

    // By id: that run alone, though the next shares its diff and its rule's text.
    assert_eq!(prune(&machine, &["--run", &first]), 1);
    assert_eq!(machine.runs(&[]), [last.as_str(), &other, &second]);
    let diff = machine.ask(&["history", "diff", &second]);
    assert!(diff["patch"].as_str().unwrap().contains(MARKER));
    let rule = "github.com/acme/shop/llmlint.yml#errors_say";
    machine.ask(&["history", "rule", rule]);
    // Already gone is removed.
    let said = machine.text(&["history", "prune", "--run", &first, "--yes"]);
    assert!(said.contains("Already gone: 1 run"), "{said}");

    // By date, the older llmlint's run and its own file of it.
    assert_eq!(prune(&machine, &["--before", "2026-02-01"]), 1);
    assert!(!machine
        .history()
        .join("20260102T030405Z-1a2b3.json")
        .exists());

    // By count, of one repository.
    let one = ["--keep", "0", "--repository", "github.com/acme/shop"];
    assert_eq!(prune(&machine, &one), 1);
    assert_eq!(machine.runs(&[]), [last.as_str(), &other]);
    assert_eq!(
        tree(&patches).len(),
        1,
        "the shop's diff went with its last run"
    );
    assert!(machine
        .refusal(&["history", "rule", rule])
        .contains("no recorded rule"));
    // And of each.
    shop.lint(&[], verdicts());
    assert_eq!(prune(&machine, &["--keep", "1"]), 1);
    assert_eq!(machine.runs(&[]).len(), 2);

    let text = machine.text(&["history", "usage"]);
    let left = usage(&machine);
    assert!(
        text.starts_with(left["directory"].as_str().unwrap()),
        "{text}"
    );
    assert!(text.contains(" in 2 runs, "), "{text}");
    for row in left["repositories"].as_array().unwrap() {
        let named = format!("{}  ", row["repository"].as_str().unwrap());
        assert!(text.lines().any(|line| line.starts_with(&named)), "{text}");
    }
    let nothing = machine.refusal(&["history", "prune", "--yes"]);
    assert!(nothing.contains("--before"), "{nothing}");
}

#[test]
fn a_clock_set_back_leaves_runs_in_the_order_they_were_recorded() {
    let machine = Machine::new();
    let ended = |age: Duration| Seed {
        age,
        repository: "github.com/acme/shop",
        wording: RULE,
        outcome: Outcome::Pass,
        labels: &[],
    };
    // Each ends "earlier" than the one before it, as when a host corrects its clock.
    let steps = [100, 400, 900, 2000].map(Duration::from_millis);
    let mut runs = steps
        .map(|age| seed(&machine.history(), &ended(age)))
        .to_vec();
    runs.reverse();
    assert_eq!(machine.runs(&[]), runs);
    // One that really ended long before is not moved.
    let old = seed(&machine.history(), &ended(DAY));
    assert_eq!(machine.runs(&[]).last(), Some(&old));
}

#[test]
fn asking_where_nothing_is_recorded_makes_nothing() {
    let machine = Machine::new();
    // Beside a config that does not parse, too.
    machine.p.write("llmlint.yml", "rules: [not, a, rule\n");
    let pruned = machine.ask(&["history", "prune", "--keep", "0", "--yes"]);
    assert_eq!((&pruned["runs"], &pruned["bytes"]), (&json!(0), &json!(0)));
    assert_eq!(machine.ask(&["history", "usage"])["bytes"], 0);
    assert!(machine.runs(&[]).is_empty());
    assert!(!machine.history().exists());
    let shop = shop(&machine);
    let run = shop.lint(&["--config", "llmlint.yml"], verdicts());
    assert_eq!(
        machine.runs(&[]),
        [run],
        "asked from beside the broken config"
    );
}

#[test]
fn a_limit_removes_only_its_own_repositorys_runs() {
    let machine = Machine::new();
    let billing = one_rule(&machine, "billing", "");
    let limited = one_rule(&machine, "shop", "history:\n  max_runs: 2\n");
    let others: Vec<String> = (0..3).map(|_| billing.lint(&[], verdicts())).collect();
    let ours: Vec<String> = (0..4).map(|_| limited.lint(&[], verdicts())).collect();
    let of = |repository: &str| machine.runs(&["--repository", repository]);
    assert_eq!(of("github.com/acme/shop"), [ours[3].as_str(), &ours[2]]);
    assert_eq!(of("github.com/acme/billing").len(), others.len());
}

#[test]
fn a_directory_in_no_hosted_repository_is_counted_on_its_own() {
    let machine = Machine::new();
    let config =
        format!("version: 1\nrules:\n  - {{ name: errors_say, description: \"{RULE}\" }}\n");
    let lint = |name: &str, args: &[&str]| {
        let directory = machine.p.path().join(name);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("llmlint.yml"), &config).unwrap();
        let mut command = machine.llmlint(&directory);
        command.args(args);
        recorded(command)
    };
    let one: Vec<String> = (0..3).map(|_| lint("one", &[])).collect();
    let two: Vec<String> = (0..3)
        .map(|_| lint("two", &["--history-max-runs", "2"]))
        .collect();
    let listed = || -> BTreeSet<String> { machine.runs(&[]).into_iter().collect() };
    let kept = |runs: &[&[String]]| -> BTreeSet<String> { runs.concat().into_iter().collect() };
    assert_eq!(listed(), kept(&[&one, &two[1..]]));
    machine.ask(&["history", "prune", "--keep", "1", "--yes"]);
    assert_eq!(listed(), kept(&[&one[2..], &two[2..]]));
}

/// Whether any file of the history holds `text`, compressed ones opened.
fn on_disk(directory: &Path, text: &str) -> bool {
    tree(directory).iter().any(|(path, _)| {
        let bytes = fs::read(path).unwrap();
        let mut plain = Vec::new();
        let opened = flate2::read::GzDecoder::new(bytes.as_slice()).read_to_end(&mut plain);
        let held = if opened.is_ok() { plain } else { bytes };
        String::from_utf8_lossy(&held).contains(text)
    })
}

/// One way to give a setting a value.
#[derive(Clone, Copy, Debug)]
enum Layer {
    Flag,
    Environment,
    Config,
}

/// One setting: its key, its variable, and for each value the flags that give it.
struct Setting {
    key: &'static str,
    variable: &'static str,
    /// `(value, flags)`: the first turns something off or down, the second lifts it.
    values: [(&'static str, &'static [&'static str]); 2],
}

/// Record one run with `given`, over a config holding the config layer's value, and
/// say what `where` names as the setting's source.
fn lint_with(shop: &Checkout, setting: &Setting, given: &[(Layer, usize)]) -> (Command, String) {
    let field = setting.key.strip_prefix("history.").unwrap();
    let mut command = shop.command(&["--diff"], verdicts());
    let mut source = String::new();
    let mut config = String::new();
    let mut variable = None;
    for (layer, value) in given {
        let (value, flags) = setting.values[*value];
        match layer {
            Layer::Flag => {
                command.args(flags);
            }
            Layer::Environment => variable = Some(value),
            Layer::Config => config = format!("history:\n  {field}: {value}\n"),
        }
    }
    shop.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\n{config}rules:\n  \
             - {{ name: errors_say, description: \"{RULE}\" }}\n"
        ),
    );
    if variable.is_some() || !config.is_empty() {
        let mut ask = shop.command(&["where", setting.key], json!({}));
        if let Some(value) = variable {
            ask.env(setting.variable, value);
            command.env(setting.variable, value);
        }
        source = String::from_utf8(ask.output().unwrap().stdout).unwrap();
    }
    (command, source.trim().to_string())
}

/// Every layer alone, then each pair with the upper one lifting what the lower set.
fn each_layer(setting: &Setting, mut check: impl FnMut(&Machine, Command, bool, String)) {
    let layers = [Layer::Flag, Layer::Environment, Layer::Config];
    let alone = layers.map(|layer| (vec![(layer, 0)], true));
    let lifted = [
        vec![(Layer::Flag, 1), (Layer::Environment, 0)],
        vec![
            (Layer::Flag, 1),
            (Layer::Environment, 0),
            (Layer::Config, 0),
        ],
        vec![(Layer::Environment, 1), (Layer::Config, 0)],
    ];
    let cases = alone.into_iter().chain(lifted.map(|given| (given, false)));
    for (given, off) in cases {
        let machine = Machine::new();
        let shop = shop(&machine);
        let (command, source) = lint_with(&shop, setting, &given);
        let named = given.iter().find_map(|(layer, _)| match layer {
            Layer::Flag => None,
            Layer::Environment => Some(format!("env:{}", setting.variable)),
            Layer::Config => Some(shop.path.join("llmlint.yml").display().to_string()),
        });
        assert_eq!(
            source,
            named.unwrap_or_default(),
            "where {}, {given:?}",
            setting.key
        );
        check(&machine, command, off, format!("{} {given:?}", setting.key));
    }
}

#[test]
fn recording_is_turned_off_and_on_by_every_layer() {
    let setting = Setting {
        key: "history.enabled",
        variable: "LLMLINT_HISTORY_ENABLED",
        values: [("false", &["--no-history"]), ("true", &["--history"])],
    };
    each_layer(&setting, |machine, mut command, off, case| {
        assert!(command.output().unwrap().status.success(), "{case}");
        assert_eq!(machine.runs(&[]).len(), usize::from(!off), "{case}");
        assert_eq!(machine.history().exists(), !off, "{case}");
    });
}

#[test]
fn diff_text_is_dropped_and_kept_by_every_layer() {
    let setting = Setting {
        key: "history.diffs",
        variable: "LLMLINT_HISTORY_DIFFS",
        values: [
            ("false", &["--no-history-diffs"]),
            ("true", &["--history-diffs"]),
        ],
    };
    each_layer(&setting, |machine, command, off, case| {
        let id = recorded(command);
        assert_eq!(on_disk(&machine.history(), MARKER), !off, "{case}");
        let diff = machine.ask(&["history", "diff", &id]);
        assert_eq!(diff["diff"]["patch"], !off, "{case}");
        assert_eq!(
            diff["diff"]["files"][0]["added"], 1,
            "{case}: its facts stay"
        );
        assert_eq!(diff["patch"].is_null(), off, "{case}");
        let why = if off {
            json!("not-recorded")
        } else {
            Value::Null
        };
        assert_eq!(diff["unavailable"], why, "{case}");
    });
}

#[test]
fn a_limit_is_set_and_lifted_by_every_layer() {
    let setting = Setting {
        key: "history.max_runs",
        variable: "LLMLINT_HISTORY_MAX_RUNS",
        values: [
            ("1", &["--history-max-runs", "1"]),
            ("none", &["--history-max-runs", "none"]),
        ],
    };
    each_layer(&setting, |machine, command, limited, case| {
        for _ in 0..2 {
            seed(
                &machine.history(),
                &Seed {
                    age: DAY,
                    repository: "github.com/acme/shop",
                    wording: RULE,
                    outcome: Outcome::Pass,
                    labels: &[],
                },
            );
        }
        let id = recorded(command);
        let kept = machine.runs(&[]);
        assert_eq!(kept[0], id, "{case}");
        assert_eq!(kept.len(), if limited { 1 } else { 3 }, "{case}");
    });
}

#[test]
fn the_directory_is_named_by_every_layer() {
    let root = TempDir::new().unwrap();
    let at = |name: &str| root.path().join(name).display().to_string();
    let runs_in = |machine: &Machine, name: &str| {
        let list = machine.ask(&["history", "runs", "--dir", &at(name)]);
        list["total"].as_u64().unwrap()
    };
    let machine = Machine::new();
    let shop = one_rule(
        &machine,
        "shop",
        &format!("history:\n  dir: '{}'\n", at("config")),
    );
    let source = |variable: Option<&str>| {
        let mut ask = shop.command(&["where", "history.dir"], json!({}));
        ask.env_remove("LLMLINT_HISTORY_DIR");
        if let Some(dir) = variable {
            ask.env("LLMLINT_HISTORY_DIR", dir);
        }
        let out = ask.output().unwrap().stdout;
        String::from_utf8(out).unwrap().trim().to_string()
    };

    let mut by_config = shop.command(&[], verdicts());
    recorded({
        by_config.env_remove("LLMLINT_HISTORY_DIR");
        by_config
    });
    assert_eq!(runs_in(&machine, "config"), 1);
    assert_eq!(
        source(None),
        shop.path.join("llmlint.yml").display().to_string()
    );

    let mut by_variable = shop.command(&[], verdicts());
    recorded({
        by_variable.env("LLMLINT_HISTORY_DIR", at("variable"));
        by_variable
    });
    assert_eq!(source(Some(&at("variable"))), "env:LLMLINT_HISTORY_DIR");
    let mut by_flag = shop.command(&["--history-dir", &at("flag")], verdicts());
    recorded({
        by_flag.env("LLMLINT_HISTORY_DIR", at("variable"));
        by_flag
    });
    for name in ["config", "variable", "flag"] {
        assert_eq!(runs_in(&machine, name), 1, "{name}");
    }
}

#[test]
fn lint_config_records_by_the_same_settings() {
    let machine = Machine::new();
    let shop = one_rule(&machine, "shop", "history:\n  enabled: false\n");
    let lint_config = |args: &[&str]| {
        let mut command = shop.command(&[&["lint-config"], args].concat(), json!({}));
        command.output().unwrap()
    };
    lint_config(&[]);
    assert!(machine.runs(&[]).is_empty(), "the project keeps no history");
    lint_config(&[
        "--history",
        "--history-max-runs",
        "none",
        "--no-history-diffs",
    ]);
    let list = machine.ask(&["history", "runs"]);
    assert_eq!(list["rows"][0]["command"], "lint-config", "{list:#}");
    let run = machine.ask(&["history", "run", "latest"]);
    assert_eq!(
        run["rule_set"]["sources"][0]["id"],
        "github.com/nickderobertis/llmlint/assets/config_lint.yml"
    );
}

#[test]
fn lint_config_takes_each_setting_from_the_nearest_config_that_has_it() {
    let machine = Machine::new();
    let rules = format!("rules:\n  - {{ name: errors_say, description: \"{RULE}\" }}\n");
    let outer = format!("version: 1\nhistory:\n  enabled: false\n  diffs: false\n{rules}");
    let files = [
        ("llmlint.yml", outer.as_str()),
        (
            "inner/llmlint.yml",
            "version: 1\nhistory:\n  enabled: true\n",
        ),
        ("inner/broken/llmlint.yml", "history: [not, a, mapping\n"),
    ];
    let shop = machine.repository("shop", "https://github.com/acme/shop", &files);
    let lint_config = |directory: &str| {
        let path = shop.path.join(directory).join("llmlint.yml");
        let text = fs::read_to_string(&path).unwrap() + "# Changed.\n";
        fs::write(path, text).unwrap();
        let mut command = shop.command(&["lint-config", "--diff"], json!({}));
        command
            .current_dir(shop.path.join(directory))
            .output()
            .unwrap();
        machine.runs(&[]).len()
    };
    assert_eq!(lint_config(""), 0, "the outer config records nothing");
    assert_eq!(lint_config("inner"), 1, "the nearer one records");
    assert_eq!(
        lint_config("inner/broken"),
        2,
        "one that does not parse says nothing"
    );
    for run in machine.runs(&[]) {
        let diff = machine.ask(&["history", "diff", &run]);
        assert_eq!(
            diff["diff"]["patch"], false,
            "and the outer one's diffs still holds"
        );
    }
}

#[cfg(unix)]
#[test]
fn no_other_account_can_open_what_a_run_writes() {
    use std::os::unix::fs::PermissionsExt;

    fn open_to_others(directory: &Path) -> Vec<PathBuf> {
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let mut found = Vec::new();
        if mode(directory) & 0o077 != 0 {
            found.push(directory.to_path_buf());
        }
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(open_to_others(&path));
            } else if mode(&path) & 0o077 != 0 {
                found.push(path);
            }
        }
        found
    }

    // With no umask, a file is as open as its writer makes it.
    let permissive = |checkout: &Checkout| {
        let real = checkout.command(&[], verdicts());
        let mut shell = Command::new("sh");
        shell.current_dir(&checkout.path);
        shell.args(["-c", "umask 000; exec \"$0\" \"$@\""]);
        shell.arg(real.get_program()).args(["--diff"]);
        for (name, value) in real.get_envs() {
            match value {
                Some(value) => shell.env(name, value),
                None => shell.env_remove(name),
            };
        }
        recorded(shell)
    };
    let machine = Machine::new();
    let shop = shop(&machine);
    permissive(&shop);
    permissive(&shop);
    machine.ask(&["history", "rules"]);
    assert_eq!(open_to_others(&machine.history()), Vec::<PathBuf>::new());

    // A directory an older llmlint made, open and with an open record in it.
    let machine = Machine::new();
    let shop = one_rule(&machine, "shop", "");
    older_record(&machine.history(), "20260102T030405Z-1a2b3", "errors_say");
    let open = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
    open(&machine.history(), 0o755).unwrap();
    open(
        &machine.history().join("20260102T030405Z-1a2b3.json"),
        0o644,
    )
    .unwrap();
    permissive(&shop);
    assert_eq!(open_to_others(&machine.history()), Vec::<PathBuf>::new());
}
