//! Removing suite runs: by date, count and id, with their lint runs and no others;
//! finished by the next prune or suite when stopped anywhere; and what a killed
//! suite leaves.

// llmlint: ignore-file[e2e_not_mocked] fake-llmlint runs the real built llmlint, and only fails a prune or kills the llmlint-test that started it at the moment a journey names, which nothing else can time; everything else is the built binaries over real repositories, with only the oneharness model boundary stood in by the repository's fixture

use std::collections::BTreeSet;
use std::fs;
#[cfg(unix)]
use std::process::Output;

use serde_json::{json, Value};

use super::edges::with_fake;
use super::history::{
    ask, id, kept_in, read, refused, rows, shop, size_of, suite, texts, two_cases,
};
use crate::support::*;

/// The ids of every lint run llmlint keeps for the sandbox's suites.
fn lint_runs(s: &Sandbox) -> BTreeSet<String> {
    let mut command = std::process::Command::new(built("llmlint"));
    s.wire(&mut command);
    let directory = kept_in(s).join("lint");
    let out = command
        .args(["history", "runs", "--limit", "1000", "--format", "json"])
        .arg("--dir")
        .arg(directory)
        .current_dir(s.base())
        .output()
        .unwrap();
    texts(&rows(&parse(&out), "rows"), "id")
        .into_iter()
        .collect()
}

fn lint_runs_of(s: &Sandbox, suites: &[&String]) -> BTreeSet<String> {
    let cases = suites
        .iter()
        .flat_map(|suite| rows(&ask(s, &["suite", suite]), "cases"));
    let runs = cases.filter_map(|case| case["lint_run"].as_str().map(String::from));
    runs.collect()
}

fn suites(s: &Sandbox) -> Vec<String> {
    texts(&rows(&ask(s, &["suites"]), "rows"), "id")
}

/// The files that carry suite run `id` in their name.
fn files_of(s: &Sandbox, id: &str) -> Vec<String> {
    let all = tree_state(&kept_in(s)).into_keys();
    let all = all.map(|path| path.display().to_string());
    all.filter(|path| path.contains(id)).collect()
}

#[test]
fn a_prune_removes_the_suite_runs_it_names_with_their_lint_runs_and_no_others() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let mut kept: Vec<String> = Vec::new();
    for _ in 0..5 {
        if kept.len() == 2 {
            // A date names a second, and the third must begin in a later one.
            std::thread::sleep(std::time::Duration::from_millis(1050));
        }
        kept.push(id(&suite(&s, &[])));
    }
    s.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/acme/web.git",
    ]);
    let web = id(&suite(&s, &["split"]));

    let third = started(&s, &kept[2]);
    let mut left: Vec<&String> = kept.iter().chain([&web]).collect();
    let shop_only = ["--keep", "1", "--repository", "github.com/acme/shop"];
    for (args, gone) in [
        (vec!["--before", third.as_str()], vec![&kept[0], &kept[1]]),
        (
            vec!["--suite", kept[3].as_str(), "never-kept"],
            vec![&kept[3]],
        ),
        (shop_only.to_vec(), vec![&kept[2]]),
        (vec!["--keep", "1"], vec![]),
        (vec!["--keep", "0"], vec![&kept[4], &web]),
    ] {
        let state = tree_state(&kept_in(&s));
        let expected_runs = lint_runs_of(&s, &gone);
        let counted = ask(&s, &[&["prune"], &args[..]].concat());
        assert_eq!(counted["applied"], false);
        assert_eq!(counted["suites"], gone.len(), "{args:?}");
        assert_eq!(counted["runs"], expected_runs.len(), "{args:?}");
        let said = read(&s, &[&["prune"], &args[..]].concat());
        assert!(said.starts_with("Would remove"), "{said}");
        assert_eq!(tree_state(&kept_in(&s)), state, "a dry run removes nothing");

        let (size, runs) = (size_of(&kept_in(&s)), lint_runs(&s));
        let pruned = ask(&s, &[&["prune"], &args[..], &["--yes"]].concat());
        assert_eq!(pruned["applied"], true);
        for member in ["suites", "runs", "bytes"] {
            assert_eq!(pruned[member], counted[member], "{args:?}: {member}");
        }
        assert_eq!(
            size - size_of(&kept_in(&s)),
            pruned["bytes"].as_u64().unwrap()
        );
        assert_eq!(&runs - &expected_runs, lint_runs(&s), "{args:?}");
        left.retain(|id| !gone.contains(id));
        let newest_first: Vec<&String> = left.iter().rev().copied().collect();
        assert_eq!(
            suites(&s).iter().collect::<Vec<_>>(),
            newest_first,
            "{args:?}"
        );
        for id in gone {
            assert_eq!(files_of(&s, id), Vec::<String>::new());
        }
    }
    let nothing = ask(&s, &["prune", "--keep", "0", "--yes"]);
    assert_eq!(nothing["suites"], 0);
    let said = read(&s, &["prune", "--keep", "0", "--yes"]);
    assert!(
        said.starts_with("Removed 0 suite runs and 0 lint runs"),
        "{said}"
    );
    let which = s.cmd(&["history", "prune", "--yes"]).output().unwrap();
    assert_eq!(code(&which), 2, "a prune says which: {which:?}");
}

fn started(s: &Sandbox, id: &str) -> String {
    let suite = ask(s, &["suite", id]);
    suite["started"].as_str().unwrap().to_string()
}

#[test]
fn suites_run_side_by_side_are_each_kept_whole() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let running: Vec<std::process::Child> = (0..4)
        .map(|_| {
            let mut run = s.cmd(&["run", "--format", "json"]);
            run.stdout(std::process::Stdio::piped()).spawn().unwrap()
        })
        .collect();
    let kept: BTreeSet<String> = running
        .into_iter()
        .map(|run| id(&parse(&run.wait_with_output().unwrap())))
        .collect();
    assert_eq!(kept.len(), 4);
    assert_eq!(suites(&s).into_iter().collect::<BTreeSet<_>>(), kept);
    let of_all = lint_runs_of(&s, &kept.iter().collect::<Vec<_>>());
    assert_eq!((of_all.len(), &of_all), (8, &lint_runs(&s)));
}

#[test]
fn a_repository_keeps_its_newest_suite_runs_up_to_the_limit() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let limit = ["split", "--set", "history.max_suites=2"];
    let first = id(&suite(&s, &limit));
    s.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/acme/web.git",
    ]);
    let web = id(&suite(&s, &limit));
    s.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/acme/shop.git",
    ]);
    let (second, third) = (id(&suite(&s, &limit)), id(&suite(&s, &limit)));
    assert_eq!(suites(&s), [&third, &second, &web].map(String::clone));
    assert_eq!(files_of(&s, &first), Vec::<String>::new());
    assert_eq!(lint_runs(&s), lint_runs_of(&s, &[&second, &third, &web]));
}

/// A host corrects its clock: the suite run that follows is still the newest, and the
/// one a limit keeps.
#[test]
fn a_clock_that_stepped_back_leaves_the_newest_suite_run_the_newest() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let before = id(&suite(&s, &["split"]));
    // llmlint: ignore-block[tests_mirror_real_usage] only root can move the host's clock, so the store's own note of the last moment it stamped is put ahead of it instead
    let latest = kept_in(&s).join("suites/latest");
    let stamped: u64 = fs::read_to_string(&latest).unwrap().parse().unwrap();
    fs::write(&latest, (stamped + 4_000_000_000).to_string()).unwrap();
    // llmlint: ignore-end[tests_mirror_real_usage]
    let ahead = id(&suite(&s, &["split"]));
    let after = id(&suite(&s, &["split"]));
    assert_eq!(suites(&s), [&after, &ahead, &before].map(String::clone));
    let kept = id(&suite(&s, &["split", "--set", "history.max_suites=1"]));
    assert_eq!(suites(&s), [kept]);
}

/// Remove suite run `gone` through a prune that `how` stops, which leaves it in no
/// answer and still counted, with what it leaves on disk there to finish.
fn stop_a_removal(s: &Sandbox, how: &str, gone: &str) {
    let out = with_fake(s, how, &["history", "prune", "--suite", gone, "--yes"]);
    assert!(!out.status.success(), "{how}: {out:?}");
    if how == "prune-fails" {
        assert!(stderr(&out).contains("the disk is read-only"), "{out:?}");
    }
    assert!(!suites(s).contains(&gone.to_string()), "{how}");
    let asked = s.cmd(&["history", "suite", gone]).output().unwrap();
    assert_eq!(code(&asked), 2, "{how}");
    if !suites(s).is_empty() {
        let rule = ask(s, &["evaluations", "--rule", "small"]);
        let judged = texts(&rows(&rule, "evaluations"), "suite");
        assert!(!judged.contains(&gone.to_string()), "{how}");
    }
    let usage = ask(s, &["usage"]);
    assert_eq!(usage["suites"], suites(s).len() + 1, "{how}: still on disk");
    assert_eq!(usage["bytes"], size_of(&kept_in(s)), "{how}");
    assert_ne!(files_of(s, gone), Vec::<String>::new(), "{how}");
}

#[test]
fn a_removal_stopped_anywhere_is_finished_by_the_next_prune_or_suite() {
    let ways: &[&str] = if cfg!(unix) {
        &[
            "prune-fails",
            "prune-unapplied",
            "prune-stops-before",
            "prune-stops-after",
        ]
    } else {
        &["prune-fails", "prune-unapplied"]
    };
    for how in ways {
        let (s, first, second) = shop("shop");
        two_cases(&s, &first, &second);
        let (gone, stays) = (id(&suite(&s, &[])), id(&suite(&s, &[])));
        let others = lint_runs_of(&s, &[&stays]);
        stop_a_removal(&s, how, &gone);
        // A prune that names nothing else finishes it, and says so.
        let size = size_of(&kept_in(&s));
        let pruned = ask(&s, &["prune", "--suite", "never-kept", "--yes"]);
        assert_eq!(pruned["suites"], 1, "{how}");
        let freed = size - size_of(&kept_in(&s));
        assert_eq!(pruned["bytes"], freed, "{how}");
        assert_eq!(files_of(&s, &gone), Vec::<String>::new(), "{how}");
        assert_eq!(lint_runs(&s), others, "{how}");

        // So does the next suite run.
        stop_a_removal(&s, how, &stays);
        let newest = id(&suite(&s, &["split"]));
        assert_eq!(suites(&s), std::slice::from_ref(&newest), "{how}");
        assert_eq!(files_of(&s, &stays), Vec::<String>::new(), "{how}");
        assert_eq!(lint_runs(&s), lint_runs_of(&s, &[&newest]), "{how}");
    }
}

/// Run the suite against an llmlint that kills llmlint-test as `how` says.
#[cfg(unix)]
fn killed(s: &Sandbox, how: &str) -> Output {
    use std::os::unix::process::ExitStatusExt;
    let log = s.base().join(format!("{how}-calls"));
    let out = s
        .cmd(&["run", "--set", "max_parallel=1"])
        .env(
            "LLMLINT_TEST_LLMLINT__BIN",
            env!("CARGO_BIN_EXE_fake-llmlint"),
        )
        .env("LLMLINT_E2E_REAL", built("llmlint"))
        .env("LLMLINT_E2E_LACKS", how)
        .env("LLMLINT_E2E_ARGLOG", log)
        .output()
        .unwrap();
    assert_eq!(out.status.signal(), Some(9), "{out:?}");
    out
}

#[cfg(unix)]
#[test]
fn a_suite_killed_part_way_leaves_nothing_a_prune_does_not_remove() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let whole = id(&suite(&s, &[]));
    let of_whole = lint_runs_of(&s, &[&whole]);
    killed(&s, "lint-stops-after");
    assert_eq!(lint_runs(&s).len(), 4, "it was killed after two lint runs");
    assert_eq!(
        suites(&s),
        std::slice::from_ref(&whole),
        "it is no suite run to list"
    );
    let usage = ask(&s, &["usage"]);
    assert_eq!(
        (&usage["suites"], &usage["bytes"]),
        (&json!(2), &json!(size_of(&kept_in(&s))))
    );

    // A prune that does not cover its start leaves it.
    let earlier = ask(&s, &["prune", "--before", "2020-01-01", "--yes"]);
    assert_eq!(earlier["suites"], 0);
    assert_eq!(lint_runs(&s).len(), 4);
    let counted = ask(&s, &["prune", "--keep", "0"]);
    let size = size_of(&kept_in(&s));
    let pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(2), &json!(4)));
    assert_eq!(pruned["bytes"], counted["bytes"]);
    assert_eq!(pruned["bytes"], size - size_of(&kept_in(&s)));
    assert!(!of_whole.is_empty() && lint_runs(&s).is_empty());
    let running = kept_in(&s).join("suites/running");
    assert_eq!(fs::read_dir(running).unwrap().count(), 0);
}

#[test]
fn a_prune_leaves_a_suite_that_is_still_running_and_what_it_has_recorded() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let done = id(&suite(&s, &[]));
    // The judge answers once a second one is there, which is this test's to say.
    let judges = s.base().join("judges");
    let mut running = s
        .cmd(&["run", "split", "--format", "json"])
        .env("LLMLINT_MOCK_BARRIER", &judges)
        .env("LLMLINT_MOCK_BARRIER_N", "2")
        .env("LLMLINT_MOCK_BARRIER_MS", "60000")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    while !judges.join("peer-0").exists() {
        assert!(
            running.try_wait().unwrap().is_none(),
            "it waits for a judge"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
    assert_eq!(pruned["suites"], 1, "the finished one alone");
    assert_eq!(files_of(&s, &done), Vec::<String>::new());
    assert_eq!(ask(&s, &["usage"])["suites"], 1, "the running one is there");

    fs::write(judges.join("peer-1"), "").unwrap();
    let out = running.wait_with_output().unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    let kept = id(&parse(&out));
    assert_eq!(suites(&s), std::slice::from_ref(&kept));
    assert_eq!(lint_runs(&s), lint_runs_of(&s, &[&kept]));
    let run = ask(&s, &["run", &kept, "split"]);
    assert_eq!(run["unavailable"], Value::Null);
}

/// The llmlint a killed suite started can go on and record its lint run after it.
#[cfg(unix)]
#[test]
fn a_lint_run_recorded_after_its_suite_was_killed_is_removed_too() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    killed(&s, "lint-outlives");
    // Until that llmlint ends, its suite run may still grow, and no prune takes it.
    let mut pruned = Value::Null;
    for _ in 0..600 {
        pruned = ask(&s, &["prune", "--keep", "0", "--yes"]);
        if pruned["suites"] == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(1), &json!(1)));
    assert!(lint_runs(&s).is_empty());
    assert_eq!(ask(&s, &["usage"])["suites"], 0);
}

/// A reader who may not write, of a history on a disk mounted so, is answered all the
/// same.
#[cfg(unix)]
#[test]
fn an_index_that_cannot_be_mended_answers_as_a_whole_one_does() {
    use std::os::unix::fs::PermissionsExt;
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let kept = id(&suite(&s, &[]));
    let questions: [&[&str]; 3] = [&["suites"], &["cases"], &["evaluations", "--rule", "small"]];
    let before = questions.map(|args| ask(&s, args));
    let index = kept_in(&s).join("suites/index");
    fs::remove_file(index.join(format!("{kept}.json"))).unwrap();
    let mode = |mode| fs::set_permissions(&index, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let state = tree_state(&kept_in(&s));
    let answers = questions.map(|args| ask(&s, args));
    let left = tree_state(&kept_in(&s));
    mode(0o700);
    assert_eq!(answers, before);
    assert_eq!(left, state, "and leaves nothing behind");
}

#[test]
fn a_damaged_record_is_named_and_removed_by_its_id_and_a_newer_store_is_left_alone() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let (damaged, whole) = (id(&suite(&s, &[])), id(&suite(&s, &[])));
    let store = kept_in(&s).join("suites");
    fs::write(store.join(format!("records/{damaged}.json.gz")), "torn").unwrap();
    // An index that is gone is made again, and so is one that leads nowhere.
    let cases = ask(&s, &["cases", "--rule", "small"]);
    fs::remove_dir_all(store.join("index")).unwrap();
    assert_eq!(suites(&s), std::slice::from_ref(&whole));
    let index = store.join(format!("index/{whole}.json"));
    let made = fs::read_to_string(&index).unwrap();
    let mut astray: Value = serde_json::from_str(&made).unwrap();
    astray["summary"]["cases"][0]["expects"] = json!([99]);
    fs::write(&index, astray.to_string()).unwrap();
    assert_eq!(ask(&s, &["cases", "--rule", "small"]), cases);
    let mut miscounted: Value = serde_json::from_str(&made).unwrap();
    miscounted["summary"]["row"]["passed_count"] = json!(0);
    fs::write(&index, miscounted.to_string()).unwrap();
    assert_eq!(ask(&s, &["suites"])["rows"][0]["passed_count"], 1);
    assert_eq!(fs::read_to_string(&index).unwrap(), made);
    let mut ghost: Value = serde_json::from_str(&made).unwrap();
    let mut extra = ghost["summary"]["cases"][0].clone();
    extra["name"] = json!("ghost");
    ghost["summary"]["cases"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    fs::write(&index, ghost.to_string()).unwrap();
    let error = refused(&s, &["case", "ghost"]);
    assert!(error.contains("no case \"ghost\" was ever run"), "{error}");
    assert_eq!(fs::read_to_string(&index).unwrap(), made);
    let out = s.cmd(&["history", "suite", &damaged]).output().unwrap();
    assert!(stderr(&out).contains("is damaged"), "{out:?}");
    let usage = ask(&s, &["usage"]);
    assert_eq!(
        (&usage["suites"], &usage["bytes"]),
        (&json!(2), &json!(size_of(&kept_in(&s))))
    );
    let pruned = ask(&s, &["prune", "--suite", &damaged, "--yes"]);
    assert_eq!((&pruned["suites"], &pruned["runs"]), (&json!(1), &json!(2)));
    assert_eq!(lint_runs(&s), lint_runs_of(&s, &[&whole]));

    fs::write(store.join("form.json"), "torn").unwrap();
    let state = tree_state(&kept_in(&s));
    let error = refused(&s, &["suites"]);
    assert!(
        error.contains("does not say which llmlint-test wrote"),
        "{error}"
    );
    assert_eq!(tree_state(&kept_in(&s)), state);
    fs::write(
        store.join("form.json"),
        r#"{"form": 9, "llmlint_test": "9.9.9"}"#,
    )
    .unwrap();
    let state = tree_state(&kept_in(&s));
    let out = s.cmd(&["history", "suites"]).output().unwrap();
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("llmlint-test 9.9.9 and later read"),
        "{out:?}"
    );
    let out = s.cmd(&["run", "split"]).output().unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    assert!(stderr(&out).contains("is not kept"), "{out:?}");
    assert_eq!(tree_state(&kept_in(&s)), state);
}
