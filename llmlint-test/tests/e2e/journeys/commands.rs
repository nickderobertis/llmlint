//! The command surface: exit codes, `--deny-warnings`, `check` making no
//! model turn, case filters, parallel runs matching serial ones, settings
//! precedence across layers, `schema`, an llmlint too old, and the warnings
//! llmlint raises for ignores naming rules today's configs do not declare.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::basics::two_commits;
use crate::support::*;

/// Four cases over one history: `pass`, `fail`, `warned` (a file with no
/// historical place) and `refused` (an expectation on an undeclared rule).
pub fn four_cases() -> Sandbox {
    let (s, root, second) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    let third = s.commit("feat: add c");
    s.write("newdir/AGENTS.md", "New rules.\n");
    s.commit("docs: newdir rules");
    s.cases(&format!(
        "{}{}{}{}",
        case_yaml(
            &s,
            "pass",
            &second,
            "    expect:\n      - { rule: r, result: pass }\n"
        ),
        case_yaml(
            &s,
            "fail",
            &third,
            "    expect:\n      - { rule: r, result: fail }\n"
        ),
        case_yaml(
            &s,
            "warned",
            &root,
            "    expect:\n      - { rule: r, relevant: true }\n"
        ),
        case_yaml(
            &s,
            "refused",
            &third,
            "    expect:\n      - { rule: gone, result: pass }\n"
        ),
    ));
    s.verdicts(r#"{"r": true}"#);
    s
}

#[test]
fn exit_codes_say_passed_failed_or_refused_and_usage_errors() {
    let s = four_cases();
    for (filter, want) in [("pass", 0), ("fail", 1), ("refused", 1), ("warned", 0)] {
        let (code, report) = s.json(&["run", filter]);
        assert_eq!(code, want, "{filter}: {report:#}");
        assert_eq!(report["ok"], want == 0);
    }
    let (denied, report) = s.json(&["run", "warned", "--deny-warnings"]);
    assert_eq!(denied, 1, "{report:#}");
    // The root commit both adds the config and predates `newdir/`.
    assert_eq!(report["summary"]["warnings"], 2);

    // Usage, settings and case-file errors are 2, naming what is wrong.
    for (args, says) in [
        (&["run", "nope"][..], "case filter \"nope\" selects no case; the suite's cases are: pass, fail, warned, refused"),
        (&["run", "--set", "no.such=1"][..], "setting no.such: no such setting"),
        (&["run", "--set", "max_parallel=0"][..], "setting max_parallel: invalid value: integer `0`, expected a nonzero"),
        (&["run", "--config", "missing.yaml"][..], "missing.yaml: no such settings file"),
    ] {
        let out = s.cmd(args).output().unwrap();
        assert_eq!(code(&out), 2, "{args:?}: {out:?}");
        assert!(stderr(&out).contains(says), "{args:?}: {}", stderr(&out));
    }
    s.write(
        "llmlint-tests/bad.yaml",
        "schema_version: 1\ncases:\n  - { name: x, commit: abc, base: null }\n",
    );
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("\"abc\" is not a full commit id"),
        "{out:?}"
    );
    s.write("llmlint-tests/bad.yaml", "schema_version: 2\ncases: []\n");
    let out = s.cmd(&["check"]).output().unwrap();
    assert!(
        stderr(&out).contains("schema_version is 2; only 1 exists"),
        "{out:?}"
    );
}

#[test]
fn check_validates_and_prepares_every_case_without_a_model_turn() {
    let s = four_cases();
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "the refused case fails check too: {report:#}");
    assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());
    assert!(s.prompts().is_empty());
    let pass = case(&report, "pass");
    assert_eq!(pass["status"], "ready");
    assert_eq!(pass["expectations"][0]["outcome"], "unchecked");
    assert_eq!(placed_at(pass, "AGENTS.md").as_deref(), Some("AGENTS.md"));
    assert_eq!(
        warning_keys(case(&report, "warned")),
        [
            "instruction-not-placed:newdir/AGENTS.md",
            "config-changed:llmlint.yml"
        ]
    );
    // Per-phase seconds for every prepared case.
    let timings = &pass["timings"];
    for phase in [
        "validate", "open", "follow", "place", "apply", "close", "total",
    ] {
        assert!(timings[phase].as_f64().is_some(), "{phase}: {timings}");
    }
    assert_eq!(timings["lint"], 0.0);
    assert_eq!(timings["judge"], 0.0);

    // The human report says it plainly.
    let out = s.cmd(&["check"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ready pass"), "{text}");
    assert!(text.contains("REFUSED refused"), "{text}");
    assert!(
        text.contains("warning [instruction-not-placed:newdir/AGENTS.md]"),
        "{text}"
    );
    assert!(text.contains("4 case(s): 3 ready, 1 refused"), "{text}");
}

#[test]
fn filters_select_cases_by_name_or_glob() {
    let s = four_cases();
    let names = |report: &Value| -> Vec<String> {
        report["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, report) = s.json(&["check", "pass"]);
    assert_eq!(names(&report), ["pass"]);
    let (_, report) = s.json(&["check", "*a*", "refused"]);
    assert_eq!(names(&report), ["pass", "fail", "warned", "refused"]);
    let (_, report) = s.json(&["check", "f*"]);
    assert_eq!(names(&report), ["fail"]);
}

#[test]
fn case_files_are_found_as_git_sees_the_tree() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "tracked", &second, ""));
    let names = |report: &Value| -> Vec<String> {
        report["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .map(|c| c["name"].as_str().expect("name").to_string())
            .collect()
    };
    // A case file `.gitignore` excludes is no case file, as in any clone.
    s.write(
        "llmlint-tests/scratch.yaml",
        &format!(
            "schema_version: 1\ncases:\n{}",
            case_yaml(&s, "scratch", &second, "")
        ),
    );
    s.write(".gitignore", "llmlint-tests/scratch.yaml\n");
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 0, "{report}");
    assert_eq!(names(&report), ["tracked"]);
    s.remove(".gitignore");
    let (_, report) = s.json(&["check"]);
    assert_eq!(names(&report), ["tracked", "scratch"], "the control");
    s.remove("llmlint-tests/scratch.yaml");
    // A symlinked case file is read through its link.
    #[cfg(unix)]
    {
        s.write(
            "shared/linked.yaml",
            &format!(
                "schema_version: 1\ncases:\n{}",
                case_yaml(&s, "linked", &second, "")
            ),
        );
        std::os::unix::fs::symlink(
            "../shared/linked.yaml",
            s.root().join("llmlint-tests/linked.yaml"),
        )
        .expect("link a case file");
        let (code, report) = s.json(&["check"]);
        assert_eq!(code, 0, "{report}");
        assert_eq!(names(&report), ["tracked", "linked"]);
    }
}

/// A symlinked directory's case files are found under the link's own path, but
/// for one git ignores; a link to neither a file nor a directory is no case
/// file; a link back to a directory it is under is refused.
#[cfg(unix)]
#[test]
fn case_files_beneath_a_symlinked_directory_are_found_under_the_links_path() {
    let (s, _, second) = two_commits();
    let suite = |name: &str| {
        let case = case_yaml(&s, name, &second, "");
        format!("schema_version: 1\ncases:\n{case}")
    };
    // One link in the repository to a directory there, holding another link to
    // one outside it, a hidden directory and an ignored file.
    let outside = s.base().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("far.yaml"), suite("far")).unwrap();
    s.write("shared/near.yaml", &suite("near"))
        .write("shared/.hidden/deep.yaml", &suite("deep"))
        .write("shared/scratch.yaml", &suite("scratch"))
        .write(".gitignore", "scratch.yaml\n")
        .symlink("shared/more", "../../outside")
        .symlink("shared/device.yaml", "/dev/null")
        .symlink("llmlint-tests/linked", "../shared");
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 0, "{report:#}");
    let found: Vec<(&str, &str)> = report["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap(), c["file"].as_str().unwrap()))
        .collect();
    assert_eq!(
        found,
        [
            ("deep", "llmlint-tests/linked/.hidden/deep.yaml"),
            ("far", "llmlint-tests/linked/more/far.yaml"),
            ("near", "llmlint-tests/linked/near.yaml"),
        ]
    );

    s.symlink("llmlint-tests/back", "..");
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let message = stderr(&out);
    assert!(
        message.contains("cannot list the case files: File system loop found: ")
            && message.contains("llmlint-tests/back points to an ancestor "),
        "{message}"
    );
}

/// Neither a repository nested in this one nor a submodule is part of the tree
/// git sees: its case files are not this suite's, nor its instruction files
/// this repository's. The same files in a plain directory are both, and a link
/// into the nested repository is followed, reading it as its own git does.
#[test]
fn a_nested_repository_or_submodule_is_left_out_unless_linked_to() {
    let (s, _, second) = two_commits();
    let suite = |name: &str| {
        let case = case_yaml(&s, name, &second, "");
        format!("schema_version: 1\ncases:\n{case}")
    };
    let repository = |dir: &std::path::Path, name: &str| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("cases.yaml"), suite(name)).unwrap();
        std::fs::write(dir.join("scratch.yaml"), suite("scratch")).unwrap();
        std::fs::write(dir.join(".gitignore"), "scratch.yaml\n").unwrap();
        std::fs::write(dir.join("AGENTS.md"), "Theirs.\n").unwrap();
        git_in(dir, &["init", "-q", "-b", "main"]);
        git_in(dir, &["add", "-A"]);
        let identity = ["-c", "user.email=e2e@example.com", "-c", "user.name=e2e"];
        let commit = ["commit", "-q", "-m", "chore: start"];
        git_in(dir, &[&identity[..], &commit[..]].concat());
    };
    s.cases(&case_yaml(&s, "own", &second, ""))
        .write("llmlint-tests/AGENTS.md", "Ours.\n");
    let nested = s.root().join("llmlint-tests/nested");
    repository(&nested, "nested");
    let upstream = s.base().join("upstream");
    repository(&upstream, "submodule");
    s.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        upstream.to_str().unwrap(),
        "llmlint-tests/submodule",
    ]);
    assert!(s.root().join("llmlint-tests/submodule/cases.yaml").exists());

    // The names of the cases found, and which directories' AGENTS.md were.
    let found = || {
        let (code, report) = s.json(&["check"]);
        assert_eq!(code, 0, "{report:#}");
        let cases = report["cases"].as_array().unwrap();
        let names: Vec<String> = cases
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect();
        // One with no place at the commit is warned about, by its path.
        let warned = warning_keys(&cases[0]).join(" ");
        let read = ["AGENTS.md", "nested/AGENTS.md", "submodule/AGENTS.md"]
            .map(|file| warned.contains(&format!("llmlint-tests/{file}")));
        (names, read)
    };
    assert_eq!(found(), (vec!["own".to_string()], [true, false, false]));

    #[cfg(unix)]
    {
        s.symlink("llmlint-tests/linked", "nested");
        let names = vec!["own".to_string(), "nested".to_string()];
        assert_eq!(found(), (names, [true, false, false]), "through a link");
        s.remove("llmlint-tests/linked");
    }

    std::fs::rename(nested.join(".git"), s.base().join("was-git")).unwrap();
    let names = vec!["own".to_string(), "nested".to_string()];
    assert_eq!(found(), (names, [true, true, false]), "a plain directory");
}

/// What git tracks it does not ignore, whatever pattern names it; and a file
/// only other tools read as an ignore list hides nothing.
#[test]
fn a_tracked_file_a_gitignore_pattern_names_is_discovered() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "tracked", &second, ""))
        .write("src/AGENTS.md", "Tracked rules.\n")
        .write(".gitignore", "llmlint-tests/\nAGENTS.md\n");
    s.git(&["add", "-f", "llmlint-tests/cases.yaml", "src/AGENTS.md"]);
    s.write("docs/AGENTS.md", "Ignored, untracked.\n");
    let ready = |why: &str| {
        let (code, report) = s.json(&["check"]);
        assert_eq!(code, 0, "{why}: {report:#}");
        let ready = case(&report, "tracked").clone();
        assert_eq!(
            placed_at(&ready, "src/AGENTS.md").as_deref(),
            Some("src/AGENTS.md"),
            "{why}: {ready:#}"
        );
        let shown = ready.to_string();
        assert!(!shown.contains("docs/AGENTS.md"), "{why}: {ready:#}");
    };
    ready("tracked, though .gitignore names it");
    s.write(".ignore", "llmlint-tests/\nsrc/\n");
    ready("named in .ignore, which git does not read");
}

/// The tree is the same one from a directory below its root, and from a linked
/// worktree, whose root holds no repository directory of its own.
#[test]
fn a_subdirectory_and_a_linked_worktree_find_their_own_root() {
    let (s, _, second) = two_commits();
    let cases = case_yaml(&s, "add-b", &second, "");
    let linked = s.base().join("linked");
    s.git(&["worktree", "add", "-q", "--detach", "../linked"]);
    std::fs::create_dir_all(linked.join("llmlint-tests")).unwrap();
    std::fs::write(
        linked.join("llmlint-tests/cases.yaml"),
        format!("schema_version: 1\ncases:\n{cases}"),
    )
    .unwrap();
    // Untracked, so in the main checkout alone.
    s.cases(&cases).write("src/AGENTS.md", "Main checkout.\n");
    let placed = |dir: &std::path::Path, args: &[&str]| {
        let (code, report) = s.json_in(dir, args);
        assert_eq!(code, 0, "{report:#}");
        let own = case(&report, "add-b");
        assert_eq!(own["status"], "ready", "{own:#}");
        assert_eq!(placed_at(own, "AGENTS.md").as_deref(), Some("AGENTS.md"));
        placed_at(own, "src/AGENTS.md")
    };
    s.write("suite.yaml", "{}\n");
    let below = placed(
        &s.root().join("src"),
        &["check", "--config", "../suite.yaml"],
    );
    assert_eq!(below.as_deref(), Some("src/AGENTS.md"));
    assert_eq!(placed(&linked, &["check"]), None);
}

/// A link that cannot be followed to an end would hide what it leads to, so it
/// is refused by name, wherever the walk meets it.
#[cfg(unix)]
#[test]
fn a_link_that_cannot_be_followed_to_an_end_is_refused_by_name() {
    use std::os::unix::fs::PermissionsExt;
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""))
        .write(".gitignore", "private/\n")
        .write("shared/deep/x.txt", "x\n")
        .write("private/x.txt", "x\n")
        .symlink("llmlint-tests/shared", "../shared")
        .symlink("llmlint-tests/private", "../private");
    let refused = |link: &str, says: &str| {
        let out = s.cmd(&["check"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{link}: {out:?}");
        let message = stderr(&out);
        assert!(
            message.contains("cannot list the case files") && message.contains(says),
            "{link}: {message}"
        );
    };
    for (link, target, says) in [
        ("llmlint-tests/gone", "nowhere", "llmlint-tests/gone: "),
        // Loops met beneath a followed link, named by the path they are met at:
        // in the tree git lists, and in an ignored directory read as it stands.
        (
            "shared/deep/up",
            "..",
            "shared/deep/up points to an ancestor ",
        ),
        (
            "private/up",
            "../llmlint-tests/private",
            "llmlint-tests/private/up points to an ancestor ",
        ),
    ] {
        s.symlink(link, target);
        refused(link, says);
        s.remove(link);
    }
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 0, "the control: {report:#}");

    // Outside the repository, only the link leads to it.
    let locked = s.base().join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    s.symlink("llmlint-tests/locked", "../../locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    // A user who can read it anyway (root) cannot see this refusal.
    if std::fs::read_dir(&locked).is_err() {
        refused("locked", "llmlint-tests/locked: ");
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Outside Windows a directory's name may hold a `\\`, which no path here can
/// spell: an instruction file today, or any file of the commit's tree, under one
/// is refused by name rather than carried or cleaned up under another path.
#[cfg(unix)]
#[test]
fn a_file_under_a_directory_holding_a_backslash_is_refused_by_name() {
    let (s, _, _) = two_commits();
    s.write("odd\\dir/x.rs", "fn x() {}\n");
    s.commit("feat: an odd directory");
    s.write("src/lib.rs", "fn a() {}\n");
    let within = s.commit("refactor: drop b");
    s.cases(&case_yaml(&s, "within", &within, ""));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "{report:#}");
    let errored = case(&report, "within");
    assert_eq!(errored["status"], "errored", "{errored:#}");
    let error = errored["error"].as_str().unwrap();
    assert!(error.contains("odd\\\\dir/x.rs"), "{error}");

    s.write("odd\\dir/AGENTS.md", "Odd rules.\n");
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let message = stderr(&out);
    assert!(message.contains("odd\\\\dir/AGENTS.md"), "{message}");
}

/// A settings file whose suite git lists nothing of, outside any repository or
/// in a directory git ignores, still has its case files found.
#[test]
fn a_suite_git_lists_nothing_of_is_read_as_it_stands() {
    let (s, _, second) = two_commits();
    let suite = format!(
        "schema_version: 1\ncases:\n{}",
        case_yaml(&s, "add-b", &second, "")
    );
    s.write(".gitignore", "private/\n");
    for (dir, config) in [
        (s.base().join("elsewhere"), "../elsewhere/suite.yaml"),
        (s.root().join("private"), "private/suite.yaml"),
    ] {
        std::fs::create_dir_all(dir.join("llmlint-tests/more")).unwrap();
        std::fs::write(dir.join("suite.yaml"), "{}\n").unwrap();
        std::fs::write(dir.join("llmlint-tests/more/cases.yaml"), &suite).unwrap();
        let (code, report) = s.json(&["check", "--config", config]);
        assert_eq!(code, 0, "{config}: {report:#}");
        assert_eq!(case(&report, "add-b")["status"], "ready", "{config}");
    }
}

/// A directory holding no file git lists is opened, never searched: an ignored
/// build output passes, whatever is inside it, and one that cannot be opened
/// is refused, saying that git ignoring it changes nothing.
#[cfg(unix)]
#[test]
fn an_ignored_directory_is_never_searched_and_must_only_be_readable() {
    use std::os::unix::fs::PermissionsExt;
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""))
        .write(".gitignore", "build/\n")
        .write("build/AGENTS.md", "Generated.\n")
        .write("build/locked/x", "x\n");
    let lock = |dir: &str, mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(s.root().join(dir), mode).unwrap();
    };
    lock("build/locked", 0o000);
    let nested = s.cmd(&["check"]).output().unwrap();
    // A user who can read it anyway (root) cannot see the refusal below.
    let root = std::fs::read_dir(s.root().join("build/locked")).is_ok();
    lock("build/locked", 0o755);
    assert_eq!(nested.status.code(), Some(0), "{nested:?}");
    if root {
        return;
    }
    lock("build", 0o000);
    let refused = s.cmd(&["check"]).output().unwrap();
    lock("build", 0o755);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let message = stderr(&refused);
    let build = dunce::canonicalize(s.root()).unwrap().join("build");
    assert!(
        message.contains(&format!("{}: ", build.display()))
            && message.contains("refused even if git ignores it"),
        "{message}"
    );
}

#[test]
fn a_parallel_run_reports_what_a_serial_run_does() {
    let s = four_cases();
    let (code, serial) = s.json(&["run", "--set", "max_parallel=1"]);
    assert_eq!(code, 1);
    let (_, parallel) = s.json_env(&["run"], &[("LLMLINT_TEST_MAX_PARALLEL", "4")]);
    assert_eq!(without_timings(serial), without_timings(parallel));
}

/// Every case is prepared before any is judged. One worker takes the cases in
/// order, so judging the first as soon as it was ready would leave the second
/// unprepared. While the first's judge is held, the branch holding the second's
/// commit is deleted and pruned: only a second case prepared by then can still
/// say why that commit is refused.
#[test]
fn no_case_is_judged_until_every_case_is_prepared() {
    let (s, _, second) = two_commits();
    s.git(&["checkout", "-q", "-b", "side"]);
    let outside = s.commit("feat: never merged");
    s.git(&["checkout", "-q", "main"]);
    let expect = "    expect:\n      - { rule: r, result: pass }\n";
    s.cases(&format!(
        "{}{}",
        case_yaml(&s, "ready", &second, expect),
        case_yaml(&s, "refused", &outside, "")
    ));
    s.verdicts(r#"{"r": true}"#);
    let gate = s.base().join("gate");
    // The binary alone: the SDK's run would prune the commit before it.
    let run = s
        .cmd(&["run", "--set", "max_parallel=1", "--format", "json"])
        .env("LLMLINT_MOCK_BARRIER", &gate)
        .env("LLMLINT_MOCK_BARRIER_N", "2")
        .env("LLMLINT_MOCK_BARRIER_MS", "60000")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let held = || std::fs::read_dir(&gate).is_ok_and(|mut peers| peers.next().is_some());
    let deadline = Instant::now() + Duration::from_secs(60);
    while !held() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    s.git(&["branch", "-q", "-D", "side"]);
    s.git(&["reflog", "expire", "--expire=now", "--all"]);
    s.git(&["prune", "--expire=now"]);
    std::fs::write(gate.join("released"), "").expect("a judge is held");

    let out = run.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = parse(&out);
    assert_eq!(case(&report, "ready")["status"], "passed", "{report:#}");
    let refused = &case(&report, "refused")["refusal"];
    assert_eq!(refused["kind"], "not-in-history", "{report:#}");

    // Preparing it now, without the commit, ends otherwise.
    let (code, report) = s.json(&["check", "refused"]);
    assert_eq!(code, 1, "{report:#}");
    let refused = &case(&report, "refused")["refusal"];
    assert_eq!(refused["kind"], "commit-missing", "{report:#}");
}

#[test]
fn settings_resolve_cli_over_environment_over_file_over_default() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    s.write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  bin: from-the-file\n",
    );
    let real = built("llmlint");
    let real = real.to_str().unwrap();
    // The default is `llmlint` looked up on PATH: a PATH holding git's
    // directory alone (onevcs runs git), and no llmlint, so the default is seen
    // by name whatever the host has installed.
    let git = format!("git{}", std::env::consts::EXE_SUFFIX);
    let llmlint = format!("llmlint{}", std::env::consts::EXE_SUFFIX);
    let git_only = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join(&git).is_file())
        .expect("git is on PATH");
    assert!(
        !git_only.join(&llmlint).exists(),
        "{} holds both git and an llmlint, so no PATH here lacks llmlint",
        git_only.display()
    );
    let run = |env: Option<&str>, set: Option<&str>| {
        let mut args = vec!["check"];
        let assignment = set.map(|v| format!("llmlint.bin={v}"));
        if let Some(a) = &assignment {
            args.extend(["--set", a.as_str()]);
        }
        let mut cmd = s.cmd(&args);
        match env {
            Some(value) => cmd.env("LLMLINT_TEST_LLMLINT__BIN", value),
            None => cmd.env_remove("LLMLINT_TEST_LLMLINT__BIN"),
        };
        cmd.env("PATH", &git_only);
        cmd.output().unwrap()
    };
    let out = run(Some("from-the-env"), Some(real));
    assert_eq!(code(&out), 0, "--set wins: {out:?}");
    let out = run(Some("from-the-env"), None);
    assert!(
        stderr(&out).contains("(from-the-env)"),
        "the environment wins: {out:?}"
    );
    let out = run(None, None);
    assert!(
        stderr(&out).contains("(from-the-file)"),
        "the file wins: {out:?}"
    );
    // A whole block set from the environment or `--set` merges key by key:
    // the `llmlint` block, naming only `args`, keeps the file's `bin`.
    let block = |cmd: &mut Command| {
        cmd.env_remove("LLMLINT_TEST_LLMLINT__BIN")
            .env("PATH", &git_only)
            .output()
            .unwrap()
    };
    let out = block(
        s.cmd(&["check"])
            .env("LLMLINT_TEST_LLMLINT", r#"{"args": ["--verbose"]}"#),
    );
    assert!(
        stderr(&out).contains("(from-the-file)"),
        "an environment block keeps the file's keys: {out:?}"
    );
    let out = block(&mut s.cmd(&["check", "--set", r#"llmlint={"args": ["--verbose"]}"#]));
    assert!(
        stderr(&out).contains("(from-the-file)"),
        "a --set block keeps the file's keys: {out:?}"
    );
    let assignment = format!(r#"llmlint={{"bin": "{}"}}"#, real.replace('\\', "\\\\"));
    let out = block(&mut s.cmd(&["check", "--set", &assignment]));
    assert_eq!(code(&out), 0, "a block's own key wins: {out:?}");
    s.remove("llmlint-test.yaml");
    // Windows looks a bare program name up in the running executable's own
    // directory before PATH, and the built llmlint-test sits beside the built
    // llmlint: the default layer runs a copy of llmlint-test kept apart from it.
    let lone = s.base().join("lone");
    std::fs::create_dir_all(&lone).unwrap();
    let copy = lone.join(format!("llmlint-test{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(built("llmlint-test"), &copy).unwrap();
    let lone_check = || {
        let mut cmd = Command::new(&copy);
        cmd.arg("check").current_dir(s.root());
        s.wire(&mut cmd);
        block(&mut cmd)
    };
    // The default: no llmlint is configured, none is on PATH and none is
    // beside llmlint-test, so the run names it and how to install it.
    let out = lone_check();
    assert_eq!(code(&out), 2, "the default: {out:?}");
    let said = stderr(&out);
    assert!(
        said.contains("cannot find llmlint: no `llmlint` is on PATH or beside llmlint-test in")
            && said.contains("pip install llmlint-cli")
            && said.contains("`llmlint.bin` setting"),
        "the default names the missing llmlint and how to install it: {out:?}"
    );
    // One beside llmlint-test, where a tool environment installs it, is found
    // when PATH has none.
    std::fs::copy(built("llmlint"), lone.join(&llmlint)).unwrap();
    let out = lone_check();
    assert_eq!(
        code(&out),
        0,
        "the llmlint beside llmlint-test runs: {out:?}"
    );
}

#[test]
fn schema_prints_the_committed_schemas() {
    let s = Sandbox::new();
    for (target, file) in [
        ("config", "llmlint-test.schema.json"),
        ("case", "llmlint-test-case.schema.json"),
    ] {
        let out = s.cmd(&["schema", target]).output().unwrap();
        assert_eq!(code(&out), 0, "{out:?}");
        let committed = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../schemas")
                .join(file),
        )
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), committed, "{target}");
    }
}

// llmlint: ignore-block[e2e_not_mocked] the llmlint this journey needs is a released one older than the capability, which a test cannot install offline; a two-line script answering `--version` and `lint --help` as llmlint 0.4.12 did is the whole surface llmlint-test probes before refusing it
#[cfg(unix)]
#[test]
fn an_llmlint_too_old_is_refused_naming_its_version_and_what_it_lacks() {
    use std::os::unix::fs::PermissionsExt;
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    let old = s.base().join("old-llmlint");
    std::fs::write(
        &old,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'llmlint 0.4.12'; exit 0; fi\n\
         echo 'Usage: llmlint lint [--diff] [--diff-base <REF>]'\n",
    )
    .unwrap();
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = s
        .cmd(&["run"])
        .env("LLMLINT_TEST_LLMLINT__BIN", &old)
        .output()
        .unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    let err = stderr(&out);
    assert!(err.contains("llmlint 0.4.12"), "{err}");
    assert!(
        err.contains("is too old for llmlint-test: it lacks `lint --unknown-rule-ignores`"),
        "{err}"
    );
    assert!(s.judge_calls().is_empty());
}
// llmlint: ignore-end[e2e_not_mocked]

#[test]
fn an_ignore_naming_a_rule_no_config_declares_warns_until_acknowledged() {
    let (s, _, _) = two_commits();
    s.write(
        "src/lib.rs",
        "fn a() {}\nfn b() {}\n// llmlint: ignore[retired_rule] written under the old rules\nfn c() {}\n",
    );
    let commit = s.commit("feat: add c");
    s.cases(&case_yaml(
        &s,
        "add-c",
        &commit,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-c");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert_eq!(
        warning_keys(case),
        ["unknown-rule-ignore:src/lib.rs:retired_rule"]
    );
    let message = case["warnings"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("src/lib.rs:3 ignores rule \"retired_rule\""),
        "{message}"
    );

    s.write(
        "llmlint-test.yaml",
        "acknowledge: [\"unknown-rule-ignore:src/lib.rs:retired_rule\"]\n",
    );
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(report["summary"]["acknowledged"], 1);
}

/// llmlint-test's lists of `llmlint lint` options (those taking a value, those
/// taking none, and those it refuses in `llmlint.args`) match the built
/// llmlint's own `lint --help`: together they are exactly its options, so a
/// flag llmlint adds or renames fails here rather than being let through or
/// refused as unknown.
#[test]
fn the_llmlint_args_option_lists_match_the_built_llmlints_lint_help() {
    use llmlint_test::settings::{FLAG_OPTIONS, HISTORY_FLAGS, REFUSED_FLAGS, VALUE_FLAGS};
    use std::collections::BTreeSet;

    let out = std::process::Command::new(built("llmlint"))
        .args(["lint", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let help = String::from_utf8_lossy(&out.stdout);
    // `  -c, --config <PATH>`: each name an option line gives, and whether it
    // requires a value (`<V>`; an optional `[<V>]` does not).
    let mut options: BTreeSet<String> = BTreeSet::new();
    let mut valued: BTreeSet<String> = BTreeSet::new();
    for line in help.lines() {
        let line = line.trim_start();
        if !line.starts_with('-') {
            continue;
        }
        let spec = line.split("  ").next().unwrap_or(line);
        let takes_value = spec.contains(" <");
        // An option's name: `-x` or `--name` (a `- value:` line documents a
        // possible value, not an option).
        let named = |part: &&str| {
            part.trim_start_matches('-')
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
                && part.starts_with('-')
        };
        for name in spec.split([',', ' ']).filter(named) {
            let name = name.trim_end_matches("...").to_string();
            options.insert(name.clone());
            if takes_value {
                valued.insert(name);
            }
        }
    }
    let refused = REFUSED_FLAGS.iter().chain(HISTORY_FLAGS);
    let refused: BTreeSet<String> = refused.map(|(f, _)| f.to_string()).collect();
    let listed: BTreeSet<String> = VALUE_FLAGS.iter().map(|f| f.to_string()).collect();
    let flags: BTreeSet<String> = FLAG_OPTIONS.iter().map(|f| f.to_string()).collect();
    let unlisted: Vec<&String> = options
        .iter()
        .filter(|f| !listed.contains(*f) && !refused.contains(*f) && !flags.contains(*f))
        .collect();
    assert!(
        unlisted.is_empty(),
        "llmlint lint options llmlint-test's VALUE_FLAGS, FLAG_OPTIONS, REFUSED_FLAGS and HISTORY_FLAGS \
         lack: {unlisted:?}"
    );
    let gone: Vec<&String> = listed
        .iter()
        .chain(&refused)
        .chain(&flags)
        .filter(|f| !options.contains(*f))
        .collect();
    assert!(
        gone.is_empty(),
        "options llmlint-test lists that llmlint lint no longer has: {gone:?}"
    );
    let not_valued: Vec<&String> = listed.iter().filter(|f| !valued.contains(*f)).collect();
    assert!(
        not_valued.is_empty(),
        "VALUE_FLAGS entries llmlint lint gives no value: {not_valued:?}"
    );
    let valued_flags: Vec<&String> = flags.iter().filter(|f| valued.contains(*f)).collect();
    assert!(
        valued_flags.is_empty(),
        "FLAG_OPTIONS entries llmlint lint gives a value: {valued_flags:?}"
    );
}
