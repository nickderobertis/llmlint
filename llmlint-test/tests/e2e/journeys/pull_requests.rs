//! A case names the pull request its commit came from: the commit a squash
//! merge left out of the main line is registered, checked and judged from a
//! clone that never fetched it, and refused, saying why, where the pull
//! request's history cannot be had or no longer holds it.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::support::*;

/// The `origin` every clone here names: a GitHub repository, which git is
/// pointed away from (`stand_in`), so nothing reaches the network.
const ORIGIN: &str = "https://github.com/acme/widgets.git";

const NESTED: &str = "version: 1\nrules:\n  \
     - { name: api_rule, description: \"Handlers log failures.\" }\n";

const NUMBER: &str = "7";

/// A repository that squash-merged a pull request of two commits, then renamed
/// the directory they changed, and the bare repository standing in for its host.
pub struct Squashed {
    pub s: Sandbox,
    /// The commit the reviewer objected to: only the pull request holds it.
    pub objected: String,
    /// The pull request's head.
    head: String,
}

impl Squashed {
    pub fn new() -> Self {
        let s = Sandbox::new();
        s.write("llmlint.yml", ROOT_CONFIG)
            .write("AGENTS.md", "Keep functions small.\n")
            .write("services/api/AGENTS.md", "Old service rules.\n")
            .write("services/api/llmlint.yml", NESTED)
            .write("services/api/handler.rs", "fn handle() {}\nfn other() {}\n")
            .write("services/api/store.rs", "fn load() {}\nfn save() {}\n");
        s.commit("chore: start");
        s.git(&["checkout", "-q", "-b", "feature"]);
        s.write(
            "services/api/handler.rs",
            "fn handle() { log(\"failed\"); }\nfn other() {}\n",
        );
        let objected = s.commit("feat: log failures");
        s.write(
            "services/api/handler.rs",
            "fn handle() { log(\"failed\", id); }\nfn other() {}\n",
        );
        let head = s.commit("fix: say which request failed");
        s.git(&["checkout", "-q", "main"]);
        s.git(&["merge", "-q", "--squash", "feature"]);
        s.commit("feat: log failures (#7)");
        s.git(&["mv", "services", "backend"]);
        s.commit("refactor: rename services to backend");
        s.write("backend/api/AGENTS.md", "Service rules, today.\n");
        s.commit("docs: reword the service rules");
        let host = Squashed { s, objected, head };
        git_in(
            host.s.base(),
            &["init", "-q", "--bare", "-b", "main", "host.git"],
        );
        host.publish("main", "refs/heads/main");
        host.publish(&host.head, &format!("refs/pull/{NUMBER}/head"));
        host
    }

    /// Put `rev` at `name` on the host, as a push or a force-push does.
    fn publish(&self, rev: &str, name: &str) {
        let url = file_url(&self.s.base().join("host.git"));
        self.s.git(&["push", "-q", &url, &format!("+{rev}:{name}")]);
    }

    /// A user's clone of the host's branches, made with `options`, its `origin`
    /// a GitHub URL the host stands in for.
    pub fn clone(&self, name: &str, options: &[&str]) -> PathBuf {
        let url = file_url(&self.s.base().join("host.git"));
        let mut args = vec!["clone", "-q"];
        args.extend(options);
        args.extend([url.as_str(), name]);
        git_in(self.s.base(), &args);
        let clone = self.s.base().join(name);
        git_in(&clone, &["config", "remote.origin.url", ORIGIN]);
        git_in(&clone, &["config", "include.path", "stand-in"]);
        stand_in(&clone, &url);
        clone
    }

    /// Write a case at the commit the reviewer objected to, with `extra` YAML
    /// lines after its base.
    fn write_case(&self, clone: &Path, extra: &str) {
        self.write_cases(
            clone,
            &case_yaml(&self.s, "objected", &self.objected, extra),
        );
    }

    pub fn write_cases(&self, clone: &Path, cases: &str) {
        let dir = clone.join("llmlint-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let text = format!("schema_version: 1\ncases:\n{cases}");
        std::fs::write(dir.join("cases.yaml"), text).unwrap();
    }
}

fn file_url(path: &Path) -> String {
    let path = path.to_str().unwrap().replace('\\', "/");
    format!("file:///{}", path.trim_start_matches('/'))
}

/// Have git in `clone` reach `url` wherever [`ORIGIN`] is asked for.
fn stand_in(clone: &Path, url: &str) {
    std::fs::write(
        clone.join(".git/stand-in"),
        format!("[url \"{url}\"]\n\tinsteadOf = {ORIGIN}\n[http]\n\tproxy =\n"),
    )
    .unwrap();
}

fn unreachable(s: &Sandbox, clone: &Path) {
    stand_in(clone, &file_url(&s.base().join("no-such-host.git")));
}

/// A host that answers every request `403 Forbidden`, as one does when the
/// credentials offered may not read the repository.
fn refusing_host() -> String {
    refusing_host_seen_by(|| {})
}

/// [`refusing_host`], calling `asked` before it answers each request.
fn refusing_host_seen_by(asked: impl Fn() + Send + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/widgets.git", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request: Vec<u8> = Vec::new();
            let mut chunk = [0; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(read) if read > 0 => request.extend(&chunk[..read]),
                    _ => break,
                }
            }
            asked();
            // A client that hung up has had its answer.
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    url
}

fn holds(clone: &Path, commit: &str) -> bool {
    std::process::Command::new("git")
        .args(["cat-file", "-e", commit])
        .current_dir(clone)
        .output()
        .unwrap()
        .status
        .success()
}

/// Everything of the user's a fetch could move: branches, remote-tracking refs
/// and tags, HEAD, the index, and every file of the working tree.
fn users_state(clone: &Path) -> (BTreeMap<&'static str, String>, BTreeMap<PathBuf, Entry>) {
    let git = [
        (
            "refs",
            &["for-each-ref", "refs/heads", "refs/remotes", "refs/tags"][..],
        ),
        ("head", &["rev-parse", "HEAD"][..]),
        ("symbolic-head", &["symbolic-ref", "HEAD"][..]),
        ("index", &["ls-files", "--stage"][..]),
        ("staged", &["diff", "--cached"][..]),
        (
            "status",
            &["status", "--porcelain=v2", "--untracked-files=all"][..],
        ),
    ]
    .map(|(what, args)| (what, git_in(clone, args)));
    (BTreeMap::from(git), tree_state(clone))
}

fn refusal<'a>(report: &'a Value, name: &str) -> (&'a str, &'a str) {
    let case = case(report, name);
    assert_eq!(case["status"], "refused", "{case:#}");
    (
        case["refusal"]["kind"].as_str().unwrap(),
        case["refusal"]["message"].as_str().unwrap(),
    )
}

const EXPECT: &str = "    pull_request: 7\n    expect:\n      \
     - { rule: r, result: pass }\n      - { rule: api_rule, result: fail }\n";

#[test]
fn a_squashed_away_commit_is_registered_checked_and_judged_by_its_pull_request() {
    let host = Squashed::new();
    let s = &host.s;
    s.verdicts(r#"{"r": true, "api_rule": false}"#);
    let user = |name: &str| {
        let clone = host.clone(name, &[]);
        std::fs::write(clone.join("staged.rs"), "fn staged() {}\n").unwrap();
        git_in(&clone, &["add", "staged.rs"]);
        std::fs::write(clone.join("untracked.rs"), "fn u() {}\n").unwrap();
        assert!(!holds(&clone, &host.objected), "only the host has it");
        clone
    };

    let clone = user("registers");
    let before = users_state(&clone);
    let register = ["register", &host.objected, "--pull-request", NUMBER];
    let (code, out) = s.json_in(&clone, &register);
    assert_eq!(code, 0, "{out:#}");
    assert_eq!(out["case"]["commit"], host.objected.as_str());
    assert_eq!(out["case"]["pull_request"], 7);
    let file = clone.join("llmlint-tests/cases.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("pull_request: 7\n"), "{text}");
    std::fs::remove_dir_all(clone.join("llmlint-tests")).unwrap();
    assert_eq!(users_state(&clone), before, "register moved something");
    // Held now, so registering it again asks no host.
    unreachable(s, &clone);
    let (code, out) = s.json_in(&clone, &register);
    assert_eq!(code, 0, "{out:#}");

    // An abbreviated id is resolved once the pull request's history is here.
    let clone = user("registers-short");
    let register = ["register", &host.objected[..12], "--pull-request", NUMBER];
    let (code, out) = s.json_in(&clone, &register);
    assert_eq!(code, 0, "{out:#}");
    assert_eq!(out["case"]["commit"], host.objected.as_str());

    // Each command from a clone of its own, so each does its own fetching.
    for (command, status) in [("check", "ready"), ("run", "passed")] {
        let clone = user(command);
        host.write_case(&clone, EXPECT);
        let before = users_state(&clone);
        // The binary alone first: the clone holds no object of the pull request.
        s.clear_logs();
        let out = s
            .cmd_in(&clone, &[command, "--format", "json"])
            .output()
            .unwrap();
        let report = parse(&out);
        assert_eq!(code_of(&out), 0, "{report:#}");
        let prepared = case(&report, "objected");
        assert_eq!(prepared["status"], status, "{prepared:#}");
        assert_eq!(warning_keys(prepared), Vec::<String>::new());
        for file in ["AGENTS.md", "llmlint.yml"] {
            assert_eq!(
                placed_at(prepared, &format!("backend/api/{file}")),
                Some(format!("services/api/{file}")),
                "{prepared:#}"
            );
        }
        if command == "check" {
            assert!(s.judge_calls().is_empty(), "check asks no model");
        } else {
            let tree = &s.trees()[0]["files"];
            assert_eq!(tree["services/api/AGENTS.md"], "Service rules, today.\n");
            let prompts = s.prompts();
            let prompt = prompts[0]["system"].as_str().unwrap();
            assert!(
                prompt.contains("+fn handle() { log(\"failed\"); }"),
                "{prompt}"
            );
            assert!(
                !prompt.contains("log(\"failed\", id)"),
                "a later commit: {prompt}"
            );
        }
        assert_eq!(users_state(&clone), before, "{command} moved something");

        // Held now, so an unreachable host is never asked.
        unreachable(s, &clone);
        let (code, report) = s.json_in(&clone, &["check"]);
        assert_eq!(code, 0, "{report:#}");
        assert_eq!(case(&report, "objected")["status"], "ready");
        assert_eq!(users_state(&clone), before);
    }
}

#[test]
fn an_example_of_a_pull_requests_case_fetches_its_history() {
    let host = Squashed::new();
    let s = &host.s;
    let expect = format!(
        "    pull_request: {NUMBER}\n    expect:\n      - {{ rule: api_rule, result: fail }}\n"
    );
    let clone = host.clone("reads", &[]);
    host.write_case(&clone, &expect);
    let (code, document) = s.json_in(&clone, &["examples"]);
    assert_eq!(code, 0, "{document:#}");
    let example = &document["examples"][0];
    assert_eq!(example["pull_request"], 7);
    assert_eq!(example["commit"], host.objected.as_str());
    let patch = example["patch"].as_str().unwrap();
    assert!(
        patch.contains("+fn handle() { log(\"failed\"); }"),
        "{patch}"
    );

    // A host that cannot be reached leaves the case out, saying so.
    let clone = host.clone("cut-off", &[]);
    host.write_case(&clone, &expect);
    unreachable(s, &clone);
    let out = s.cmd_in(&clone, &["examples"]).output().unwrap();
    assert_eq!(code_of(&out), 1, "{out:?}");
    assert!(
        stderr(&out)
            .contains("left out case \"objected\": the history of pull request #7 is unavailable"),
        "{out:?}"
    );
}

fn code_of(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn a_history_that_cannot_be_had_is_refused_naming_the_reason_before_any_judge_call() {
    let host = Squashed::new();
    let s = &host.s;
    let refused = refusing_host();
    let says = [
        (
            "denied",
            NUMBER,
            "refused access; check the credentials git uses for `origin`",
        ),
        (
            "unreachable",
            NUMBER,
            "`origin`'s host could not be reached",
        ),
        (
            "absent",
            "99",
            "`origin`'s host has no pull request of that number",
        ),
        (
            "elsewhere",
            NUMBER,
            "on a host llmlint-test cannot fetch pull requests from",
        ),
        ("no-origin", NUMBER, "this clone has no `origin` remote"),
    ];
    for (reason, number, _) in says {
        let clone = host.clone(reason, &[]);
        match reason {
            "denied" => stand_in(&clone, &refused),
            "unreachable" => unreachable(s, &clone),
            "elsewhere" => {
                let url = "https://git.example.com/acme/widgets.git";
                git_in(&clone, &["config", "remote.origin.url", url]);
            }
            "no-origin" => {
                git_in(&clone, &["remote", "remove", "origin"]);
            }
            _ => {}
        }
        host.write_case(&clone, &EXPECT.replace(NUMBER, number));
        s.clear_logs();
        let named = format!("pull request #{number}");
        let only_this_reason = |message: &str| {
            assert!(message.contains(&named), "{reason}: {message}");
            for (other, _, words) in says {
                assert_eq!(
                    message.contains(words),
                    other == reason,
                    "{reason}: {message}"
                );
            }
            assert!(!message.contains("rewritten"), "{reason}: {message}");
            assert!(!message.contains("shallow"), "{reason}: {message}");
        };
        for command in ["check", "run"] {
            let (code, report) = s.json_in(&clone, &[command]);
            assert_eq!(code, 1, "{reason}: {report:#}");
            let (kind, message) = refusal(&report, "objected");
            assert_eq!(kind, "pull-request-unavailable", "{reason}: {message}");
            assert!(message.contains("case \"objected\""), "{reason}: {message}");
            only_this_reason(message);
        }
        assert!(s.judge_calls().is_empty(), "{reason}");

        let register = ["register", &host.objected, "--pull-request", number];
        let register = [&register[..], &["--file", "new.yaml"]].concat();
        let (code, out) = s.json_in(&clone, &register);
        assert_eq!(code, 1, "{reason}: {out:#}");
        assert_eq!(out["refusal"]["kind"], "pull-request-unavailable");
        only_this_reason(out["refusal"]["message"].as_str().unwrap());
        assert!(
            !clone.join("new.yaml").exists(),
            "{reason}: nothing is written"
        );
    }
}

#[test]
fn a_commit_its_rewritten_pull_request_no_longer_holds_is_refused_naming_it() {
    let host = Squashed::new();
    let s = &host.s;
    let clone = host.clone("clone", &[]);
    let subject = "    subject: 'feat: log failures'\n";
    let by_number = format!("{subject}    pull_request: 7\n");
    host.write_case(&clone, &by_number);
    assert_eq!(s.json_in(&clone, &["check"]).0, 0);

    // The author amends the commit and force-pushes.
    s.git(&["checkout", "-q", "--detach", &host.objected]);
    s.write("services/api/store.rs", "fn load() {}\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-q", "--amend", "--no-edit"]);
    let rewritten = s.sha("HEAD");
    s.git(&["checkout", "-q", "main"]);
    host.publish(&rewritten, "refs/pull/7/head");

    // The clone's own copy still holds the commit, so nothing is asked yet;
    // a case only the new history holds has it fetched for both.
    let amended = case_yaml(s, "amended", &rewritten, "    pull_request: 7\n");
    let objected = case_yaml(s, "objected", &host.objected, &by_number);
    host.write_cases(&clone, &format!("{objected}{amended}"));
    s.clear_logs();
    let (code, report) = s.json_in(&clone, &["check"]);
    assert_eq!(code, 1, "{report:#}");
    assert_eq!(case(&report, "amended")["status"], "ready", "{report:#}");
    let (kind, message) = refusal(&report, "objected");
    assert_eq!(kind, "not-in-history", "{message}");
    for part in [
        "pull request #7's history",
        &format!("head {}", &rewritten[..12]),
        "force-pushed or rewritten",
        "Re-register the case at a commit it holds now",
        &format!("pull request #7's history now is {rewritten} (parent "),
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    assert!(!message.contains("HEAD"), "{message}");

    // The same commit with no pull request is refused against HEAD, as ever.
    host.write_case(&clone, "");
    let (code, report) = s.json_in(&clone, &["run"]);
    assert_eq!(code, 1, "{report:#}");
    let (kind, message) = refusal(&report, "objected");
    assert_eq!(kind, "not-in-history", "{message}");
    let head = &git_in(&clone, &["rev-parse", "HEAD"])[..12];
    assert!(
        message.contains(&format!("the checkout's history (HEAD {head})")),
        "{message}"
    );

    // A clone made since never had the commit: it is gone from there.
    let fresh = host.clone("fresh", &[]);
    host.write_case(&fresh, &by_number);
    let (code, report) = s.json_in(&fresh, &["run"]);
    assert_eq!(code, 1, "{report:#}");
    let (kind, message) = refusal(&report, "objected");
    assert_eq!(kind, "commit-missing", "{message}");
    assert!(
        message.contains("nor in pull request #7's history") && message.contains(&rewritten),
        "{message}"
    );
    assert!(s.judge_calls().is_empty());
}

#[test]
fn a_failed_fetch_refuses_only_the_cases_whose_history_the_clone_lacks() {
    let host = Squashed::new();
    let s = &host.s;
    s.git(&["checkout", "-q", "-b", "second", "main"]);
    s.write("src/more.rs", "fn more() {}\n");
    let other = s.commit("feat: more");
    s.git(&["checkout", "-q", "main"]);
    host.publish(&other, "refs/pull/8/head");
    let held = case_yaml(s, "held", &host.objected, "    pull_request: 7\n");
    let lacking = case_yaml(s, "lacking", &other, "    pull_request: 8\n");

    let clone = host.clone("clone", &[]);
    host.write_cases(&clone, &held);
    assert_eq!(s.json_in(&clone, &["check"]).0, 0);
    host.write_cases(&clone, &format!("{held}{lacking}"));
    unreachable(s, &clone);
    let (code, report) = s.json_in(&clone, &["check"]);
    assert_eq!(code, 1, "{report:#}");
    assert_eq!(case(&report, "held")["status"], "ready", "{report:#}");
    assert_eq!(refusal(&report, "lacking").0, "pull-request-unavailable");

    // Both at once, from a clone holding neither.
    let fresh = host.clone("fresh", &[]);
    host.write_cases(&fresh, &format!("{held}{lacking}"));
    let (code, report) = s.json_in(&fresh, &["check"]);
    assert_eq!(code, 0, "{report:#}");
}

/// Two cases name one pull request, and the clone's copy, older than the
/// host's, holds only one of their commits: the fetch the other needs fails,
/// and the one held is judged from the copy.
#[test]
fn a_failed_fetch_leaves_a_case_the_older_copy_of_its_pull_request_holds() {
    let host = Squashed::new();
    let s = &host.s;
    s.verdicts(r#"{"r": true, "api_rule": false}"#);
    let clone = host.clone("clone", &[]);
    let held = case_yaml(s, "held", &host.objected, EXPECT);
    host.write_cases(&clone, &held);
    assert_eq!(s.json_in(&clone, &["check"]).0, 0);

    s.git(&["checkout", "-q", "--detach", &host.head]);
    s.write("services/api/store.rs", "fn load() {}\n");
    let pushed = s.commit("fix: drop save");
    s.git(&["checkout", "-q", "main"]);
    host.publish(&pushed, "refs/pull/7/head");
    let newer = case_yaml(s, "newer", &pushed, "    pull_request: 7\n");
    host.write_cases(&clone, &format!("{held}{newer}"));

    for (url, says) in [
        (
            file_url(&s.base().join("no-such-host.git")),
            "could not be reached",
        ),
        (refusing_host(), "refused access"),
    ] {
        stand_in(&clone, &url);
        s.clear_logs();
        let (code, report) = s.json_in(&clone, &["run"]);
        assert_eq!(code, 1, "{report:#}");
        assert_eq!(case(&report, "held")["status"], "passed", "{report:#}");
        let (kind, message) = refusal(&report, "newer");
        assert_eq!(kind, "pull-request-unavailable", "{message}");
        assert!(message.contains(says), "{message}");
        let judged = s.judge_calls().len();
        s.clear_logs();
        assert_eq!(s.json_in(&clone, &["run", "held"]).0, 0);
        assert_eq!(
            judged,
            s.judge_calls().len(),
            "only the held case is judged"
        );
    }

    stand_in(&clone, &file_url(&s.base().join("host.git")));
    let (code, report) = s.json_in(&clone, &["check"]);
    assert_eq!(code, 0, "{report:#}");
}

/// However many pull requests are missing, the host is asked for them once,
/// while no judge has been called, though a case that needs nothing is judged.
#[test]
fn every_missing_pull_request_is_asked_for_in_one_fetch_before_any_judge_call() {
    let host = Squashed::new();
    let s = &host.s;
    s.verdicts(r#"{"r": true, "api_rule": false}"#);
    let clone = host.clone("clone", &[]);
    let mut cases = case_yaml(s, "held", &host.objected, EXPECT);
    host.write_cases(&clone, &cases);
    assert_eq!(s.json_in(&clone, &["check"]).0, 0);
    let commit = s.sha("main");
    for number in ["8", "9"] {
        let named = format!("    pull_request: {number}\n");
        cases += &case_yaml(s, &format!("lacks-{number}"), &commit, &named);
    }
    host.write_cases(&clone, &cases);

    // How many judge calls had been made at each request.
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (seen, runs) = (Arc::clone(&asked), s.base().join("runs"));
    let url = refusing_host_seen_by(move || {
        let judged = std::fs::read_dir(&runs).map_or(0, Iterator::count);
        seen.lock().unwrap().push(judged);
    });
    stand_in(&clone, &url);
    let requests = |filters: &[&str], refused: &[&str]| {
        s.clear_logs();
        asked.lock().unwrap().clear();
        // The binary alone, so what is counted is one command's.
        let args = [&["run"], filters, &["--format", "json"]].concat();
        let out = s.cmd_in(&clone, &args).output().unwrap();
        let report = parse(&out);
        assert_eq!(case(&report, "held")["status"], "passed", "{report:#}");
        assert!(!s.judge_calls().is_empty());
        for name in refused {
            assert_eq!(refusal(&report, name).0, "pull-request-unavailable");
        }
        asked.lock().unwrap().clone()
    };
    let one = requests(&["held", "lacks-8"], &["lacks-8"]);
    let both = requests(&["held", "lacks-*"], &["lacks-8", "lacks-9"]);
    assert!(!one.is_empty(), "the host was asked");
    assert_eq!(one.len(), both.len(), "one fetch for both");
    assert!(both.iter().all(|judged| *judged == 0), "{both:?}");
}

/// Past its history, a pull request's case is any other: mapped and judged
/// alike, each kind of expectation answered.
#[test]
fn a_pull_requests_case_is_mapped_and_answers_every_kind_of_expectation() {
    let host = Squashed::new();
    let s = &host.s;
    s.verdicts(
        r#"{"r": true,
            "api_rule": {"holds": false, "rationale": "no request id", "violations": []},
            "e3": {"reason": "it says so", "met": true}}"#,
    );
    let clone = host.clone("clone", &[]);
    host.write_case(
        &clone,
        "    pull_request: 7\n    instructions:\n      map: { backend/api/AGENTS.md: services }\n    \
         expect:\n      - { rule: api_rule, result: fail }\n      \
         - { rule: r, relevant: true }\n      \
         - { rule: api_rule, rationale: \"names the request id\" }\n",
    );
    let (code, report) = s.json_in(&clone, &["run"]);
    assert_eq!(code, 0, "{report:#}");
    let judged = case(&report, "objected");
    for index in 0..3 {
        assert_eq!(
            judged["expectations"][index]["outcome"], "met",
            "{judged:#}"
        );
    }
    assert_eq!(s.rationale_judge_calls(), 1);
    assert_eq!(
        placed_at(judged, "backend/api/AGENTS.md").as_deref(),
        Some("services/AGENTS.md"),
        "{judged:#}"
    );
}

/// The refusals that are not about where a commit is reachable from are a pull
/// request's case's too.
#[test]
fn a_pull_requests_case_is_refused_for_what_any_case_is() {
    let host = Squashed::new();
    let s = &host.s;
    s.git(&["checkout", "-q", "--detach", &host.head]);
    s.git(&["checkout", "-q", "-b", "side"]);
    s.write("services/api/side.rs", "fn side() {}\n");
    s.commit("feat: side");
    s.git(&["checkout", "-q", "--detach", &host.head]);
    s.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let merge = s.sha("HEAD");
    s.git(&["checkout", "-q", "main"]);
    host.publish(&merge, "refs/pull/7/head");
    let clone = host.clone("clone", &[]);
    let config = std::fs::read_to_string(clone.join("llmlint.yml")).unwrap();
    std::fs::write(
        clone.join("llmlint.yml"),
        config.replace("version: 1\n", "version: 1\nrationales: false\n"),
    )
    .unwrap();

    let expect = |ask: &str| format!("    pull_request: 7\n    expect:\n      - {{ {ask} }}\n");
    let cases = [
        case_yaml(s, "merge-commit", &merge, "    pull_request: 7\n"),
        case_yaml(s, "base-mismatch", &host.objected, "    pull_request: 7\n")
            .replace(&s.sha(&format!("{}~1", host.objected)), &host.head),
        case_yaml(
            s,
            "unknown-rule",
            &host.objected,
            &expect("rule: gone, result: pass"),
        ),
        case_yaml(
            s,
            "rationales-off",
            &host.objected,
            &expect("rule: r, rationale: \"says why\""),
        ),
    ];
    host.write_cases(&clone, &cases.concat());
    let (code, report) = s.json_in(&clone, &["run"]);
    assert_eq!(code, 1, "{report:#}");
    for kind in [
        "merge-commit",
        "base-mismatch",
        "unknown-rule",
        "rationales-off",
    ] {
        assert_eq!(refusal(&report, kind).0, kind, "{report:#}");
    }
    assert!(s.judge_calls().is_empty());
    let (code, out) = s.json_in(&clone, &["register", &merge, "--pull-request", NUMBER]);
    assert_eq!(code, 1, "{out:#}");
    assert_eq!(out["refusal"]["kind"], "merge-commit", "{out:#}");
}

#[test]
fn a_case_file_naming_no_pull_request_number_is_refused_saying_so() {
    let host = Squashed::new();
    let clone = host.clone("clone", &[]);
    for (number, says) in [("0", "nonzero"), ("-7", "-7"), ("seven", "seven")] {
        host.write_case(&clone, &format!("    pull_request: {number}\n"));
        let out = host.s.cmd_in(&clone, &["check"]).output().unwrap();
        assert_eq!(code_of(&out), 2, "{out:?}");
        let message = stderr(&out);
        assert!(
            message.contains("cases.yaml") && message.contains(says),
            "{message}"
        );
    }
}

#[test]
fn register_refuses_a_commit_outside_the_pull_request_it_names() {
    let host = Squashed::new();
    let s = &host.s;
    let clone = host.clone("clone", &[]);
    let nowhere = "0123456789abcdef0123456789abcdef01234567";
    for (rev, kind) in [("HEAD", "not-in-history"), (nowhere, "not-a-commit")] {
        let (code, out) = s.json_in(&clone, &["register", rev, "--pull-request", NUMBER]);
        assert_eq!(code, 1, "{out:#}");
        assert_eq!(out["refusal"]["kind"], kind, "{out:#}");
        let message = out["refusal"]["message"].as_str().unwrap();
        let head = format!("pull request #7's history (head {})", &host.head[..12]);
        assert!(message.contains(&head), "{message}");
        assert!(!clone.join("llmlint-tests").exists(), "nothing registered");
    }
    let out = s
        .cmd_in(&clone, &["register", "HEAD", "--pull-request", "0"])
        .output()
        .unwrap();
    assert_eq!(code_of(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("is not a pull request number"),
        "{out:?}"
    );
}

/// A shallow clone fetches a pull request's whole history, but not the main
/// line's: a case is refused for that only where a file's place depends on it.
#[test]
fn in_a_shallow_clone_only_the_history_a_case_needs_is_asked_for() {
    let host = Squashed::new();
    let s = &host.s;
    let clone = host.clone("shallow", &["--depth", "1"]);
    let asks_for_history = |message: &str| {
        for command in ["git fetch --deepen", "git fetch --unshallow"] {
            assert!(message.contains(command), "{message}");
        }
        assert!(!message.contains("rewritten"), "{message}");
    };

    // Where `backend/api` stood then is in the history the clone lacks.
    let old = s.sha("main~1");
    let main_line = case_yaml(s, "main-line", &old, "");
    let nested = case_yaml(s, "nested", &host.objected, EXPECT);
    let ignored = "    pull_request: 7\n    instructions:\n      ignore: [\"backend/**\"]\n";
    let root_only = case_yaml(s, "root-only", &host.objected, ignored);
    let outside = case_yaml(s, "outside", &old, "    pull_request: 7\n");
    host.write_cases(&clone, &format!("{main_line}{nested}{root_only}{outside}"));
    s.clear_logs();
    let (code, report) = s.json_in(&clone, &["run", "main-line", "nested", "outside"]);
    assert_eq!(code, 1, "{report:#}");
    let (_, message) = refusal(&report, "outside");
    assert!(message.contains("nor in pull request #7's"), "{message}");
    for name in ["main-line", "nested", "outside"] {
        let (kind, message) = refusal(&report, name);
        assert_eq!(kind, "history-missing", "{message}");
        assert!(message.contains(&format!("case \"{name}\"")), "{message}");
        asks_for_history(message);
    }
    assert!(s.judge_calls().is_empty());
    let (code, report) = s.json_in(&clone, &["check", "root-only"]);
    assert_eq!(code, 0, "{report:#}");
    let register = ["register", &old, "--pull-request", NUMBER];
    let (code, out) = s.json_in(&clone, &register);
    assert_eq!(code, 1, "{out:#}");
    assert_eq!(out["refusal"]["kind"], "history-missing", "{out:#}");
    asks_for_history(out["refusal"]["message"].as_str().unwrap());

    // The advice, followed.
    git_in(&clone, &["fetch", "-q", "--unshallow"]);
    let (code, report) = s.json_in(&clone, &["check", "main-line", "nested", "root-only"]);
    assert_eq!(code, 0, "{report:#}");
    // With all of it here, a commit the pull request lacks is its own refusal.
    let (_, report) = s.json_in(&clone, &["check", "outside"]);
    assert_eq!(refusal(&report, "outside").0, "not-in-history");
}

/// A pull request merged without a squash is the main line itself, so fetching
/// it brings what a shallow clone cut off, and that is read past the cut.
#[test]
fn a_fetched_history_is_read_past_a_shallow_clones_boundary() {
    let host = Squashed::new();
    let s = &host.s;
    host.publish("main", "refs/pull/9/head");
    let clone = host.clone("shallow", &["--depth", "1"]);
    let renamed_since = s.sha("main~2");
    host.write_cases(
        &clone,
        &case_yaml(s, "squash", &renamed_since, "    pull_request: 9\n"),
    );
    let (code, report) = s.json_in(&clone, &["check"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(
        placed_at(case(&report, "squash"), "backend/api/AGENTS.md").as_deref(),
        Some("services/api/AGENTS.md"),
        "{report:#}"
    );
    assert_eq!(
        git_in(&clone, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
}
