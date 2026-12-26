//! History beside the released tools it promises something about: an older llmlint
//! sharing the directory, oneharness's own store of conversations, and onevcs's
//! links (see AGENTS.md beside this file).

// llmlint: ignore-file[e2e_not_mocked] the older llmlint is judged for by the stand-in oneharness, and the released oneharness by its own deterministic responder: the model provider is the one process doubled in each, and what is under test runs for real

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::cargo::cargo_bin;
use assert_cmd::Command;
use llmlint::history::{History, MIN_ONEVCS};
use llmlint::io::diff::git_command;
use llmlint::io::onevcs::Onevcs;
use serde_json::{json, Value};
use tempfile::TempDir;

/// The value of the justfile's `<name> := "x.y.z"` pin.
fn pin(name: &str) -> String {
    let justfile = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../justfile"));
    let prefix = format!("{name} := \"");
    justfile
        .lines()
        .find_map(|l| l.strip_prefix(&prefix)?.strip_suffix('"'))
        .unwrap_or_else(|| panic!("the justfile pins no `{name}`"))
        .to_string()
}

/// The install `just bootstrap` makes of `tool` at its pin.
fn released(tool: &str, pin_name: &str) -> PathBuf {
    let venv = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.dev")
        .join(format!("{tool}-cli-{}", pin(pin_name)));
    let places = [
        venv.join("bin").join(tool),
        venv.join("Scripts").join(format!("{tool}.exe")),
    ];
    let found = places.into_iter().find(|b| b.is_file());
    found
        .unwrap_or_else(|| panic!("no {tool} in {}: run `just bootstrap`", venv.display()))
        .canonicalize()
        .unwrap()
}

/// A repository with one commit its `origin` holds, a home of its own, and a
/// history.
struct Machine {
    root: TempDir,
}

const CONFIG: &str = "version: 1\nfiles:\n  include: [\"src/**\"]\nagents:\n  default:\n    \
                      batch_size: 1\nrules:\n  - name: errors_say\n    \
                      description: \"true when an error says what to do; false otherwise.\"\n";

impl Machine {
    fn new() -> Self {
        let machine = Machine {
            root: TempDir::new().unwrap(),
        };
        for directory in ["home", "shop/src"] {
            fs::create_dir_all(machine.at(directory)).unwrap();
        }
        fs::write(machine.at("shop/llmlint.yml"), CONFIG).unwrap();
        fs::write(machine.at("shop/src/a.rs"), "fn a() {}\n").unwrap();
        machine.git(&["init", "-q", "-b", "main"]);
        machine.git(&["config", "user.email", "judge@example.com"]);
        machine.git(&["config", "user.name", "judge"]);
        let origin = "https://bot:s3cret@github.com/acme/shop.git";
        machine.git(&["remote", "add", "origin", origin]);
        machine.commit();
        machine.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        machine
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    fn git(&self, args: &[&str]) -> String {
        let out = git_command("git", &self.at("shop")).args(args).output();
        let out = out.unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn commit(&self) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", "change"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// `program` in the repository, with nothing of the host's own settings.
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars_os() {
            let key = name.to_string_lossy();
            if key.starts_with("LLMLINT_") || key.starts_with("ONEHARNESS_") {
                command.env_remove(&name);
            }
        }
        command
            .current_dir(self.at("shop"))
            .env("HOME", self.at("home"))
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_STATE_HOME")
            .env("LLMLINT_HISTORY_DIR", self.at("history"));
        command
    }

    fn llmlint(&self) -> Command {
        self.command(&cargo_bin("llmlint"))
    }

    fn ask(&self, mut command: Command, args: &[&str]) -> Value {
        let out = command.args(args).args(["--format", "json"]).output();
        let out = out.unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn runs(&self) -> Vec<Value> {
        let list = self.ask(self.llmlint(), &["history", "runs", "--limit", "500"]);
        list["rows"].as_array().unwrap().clone()
    }
}

fn history_id(mut lint: Command) -> String {
    let out = lint.args(["--format", "json"]).output().unwrap();
    let report: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let id = report["history_id"].as_str();
    id.unwrap_or_else(|| panic!("not recorded: {out:?}"))
        .to_string()
}

#[test]
fn an_older_llmlint_deletes_none_of_our_runs_and_keeps_its_own_with_us() {
    let machine = Machine::new();
    let mock = cargo_bin("llmlint-mock-oneharness");
    let ours = || {
        let mut lint = machine.llmlint();
        lint.env("LLMLINT_ONEHARNESS_BIN", &mock);
        history_id(lint)
    };
    let older = released("llmlint", "older-llmlint-cli-version");
    // It keeps the newest `keep` of what it finds in the directory.
    let theirs = |keep: &str| {
        let mut lint = machine.command(&older);
        lint.env("LLMLINT_ONEHARNESS_BIN", &mock);
        lint.env("LLMLINT_HISTORY_MAX_RUNS", keep);
        let out = lint.output().unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let their_list = || {
        let list = machine.ask(machine.command(&older), &["history", "--limit", "500"]);
        list.as_array().unwrap().len()
    };

    let mut kept: BTreeSet<String> = (0..101).map(|_| ours()).collect();
    theirs("100");
    kept.insert(ours());
    // Its second run deletes its first, which our last run had brought in. Its ids
    // are in order from one second to the next only, and it keeps the last in order.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    theirs("1");
    assert_eq!(their_list(), 1, "it sees only its own");

    let runs = machine.runs();
    let of = |recorded: &str| -> Vec<&Value> {
        runs.iter().filter(|r| r["recorded"] == recorded).collect()
    };
    let full: BTreeSet<String> = of("full")
        .iter()
        .map(|run| run["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(full, kept, "every one of ours is kept");
    let theirs = of("outcomes-only");
    assert_eq!(theirs.len(), 2, "{theirs:#?}");
    for run in theirs {
        assert_eq!(run["repository"], Value::Null);
        assert_eq!(run["diff"], Value::Null);
        assert_eq!(run["counts"]["pass"], 1);
        let id = run["id"].as_str().unwrap();
        let whole = machine.ask(machine.llmlint(), &["history", "run", id]);
        assert_eq!(whole["rule_set"], Value::Null);
        assert_eq!(whole["outcomes"][0]["rule_id"], "#errors_say");
        // The command it always had shows it as it always did.
        let record = machine.ask(machine.llmlint(), &["history", id]);
        assert_eq!(record["rules"][0]["name"], "errors_say");
    }
}

/// A verdict on the one rule, as the `claude-code` provider streams it: it reads a
/// file, then answers.
#[cfg(unix)]
fn provider_answer(file: &str, rationale: &str) -> String {
    let events = [
        json!({"type": "system", "subtype": "init", "session_id": "provider-session"}),
        json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "call-1", "name": "Read", "input": {"file_path": "src/a.rs"}}
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "call-1", "content": "fn a() {}"}
        ]}}),
        json!({"type": "result", "result": rationale, "session_id": "provider-session",
        "structured_output": {"errors_say": {
            "name": "errors_say", "rationale": rationale, "holds": false,
            "violations": [{"file": file, "line": 1, "message": "Say what to do."}],
        }}}),
    ];
    events.map(|e| e.to_string()).join("\n")
}

#[cfg(unix)]
const CLAUDE: &str = "harnesses = [\"claude-code\"]";

/// The released oneharness judging for llmlint, its `claude-code` a script that
/// runs the same release as its responder.
#[cfg(unix)]
struct Judge<'a> {
    machine: &'a Machine,
    oneharness: PathBuf,
}

#[cfg(unix)]
impl<'a> Judge<'a> {
    fn new(machine: &'a Machine, routing: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let oneharness = released("oneharness", "oneharness-cli-report-version");
        let provider = machine.at("provider.sh");
        // Set for the provider alone: in llmlint's environment it would replace the
        // oneharness under test.
        let script = format!(
            "#!/bin/sh\nONEHARNESS_INTERNAL_MOCK_HARNESS=claude-code exec '{}' \"$@\"\n",
            oneharness.display()
        );
        fs::write(&provider, script).unwrap();
        fs::set_permissions(&provider, fs::Permissions::from_mode(0o755)).unwrap();
        let config = format!(
            "{routing}\n[harness.claude-code]\nbin = \"{}\"\n",
            provider.display()
        );
        fs::write(machine.at("harness.toml"), config).unwrap();
        Judge {
            machine,
            oneharness,
        }
    }

    fn llmlint(&self) -> Command {
        let mut command = self.machine.llmlint();
        command.env("LLMLINT_ONEHARNESS_BIN", &self.oneharness);
        command
    }

    /// Lint once, attempt `n` answered by `answers[n]`.
    fn lint(&self, answers: &[String], history: &[(&str, PathBuf)]) -> String {
        let attempts = self.machine.at("attempts");
        fs::write(&attempts, "0").unwrap();
        let mut lint = self.llmlint();
        lint.env("LLMLINT_ONEHARNESS_CONFIG", self.machine.at("harness.toml"))
            .env("MOCK_ATTEMPT_FILE", attempts);
        for (i, answer) in answers.iter().enumerate() {
            lint.env(format!("MOCK_STDOUT_{}", i + 1), answer);
        }
        for (name, value) in history {
            lint.env(name, value);
        }
        history_id(lint)
    }

    fn conversations(&self, run: &str) -> Vec<Value> {
        let run = self.machine.ask(self.llmlint(), &["history", "run", run]);
        let judged = run["outcomes"][0]["conversations"].as_array().unwrap();
        let all = run["conversations"].as_array().unwrap();
        assert_eq!(judged.len(), all.len(), "each judged the one rule: {run:#}");
        all.clone()
    }

    /// The transcript the command line and the library give, which must be one.
    fn transcript(&self, run: &str, index: u32) -> Value {
        let asked = ["history", "conversation", run, &index.to_string()];
        let printed = self.machine.ask(self.llmlint(), &asked);
        let library = History::open(self.machine.at("history"))
            .unwrap()
            .with_conversations(llmlint::io::transcripts::Oneharness::new(
                self.oneharness.to_str(),
            ))
            .conversation(&run.parse().unwrap(), index)
            .unwrap();
        assert_eq!(printed, json!(library));
        printed
    }

    /// What oneharness itself prints for a conversation.
    fn shown(&self, conversation: &Value, format: &str) -> String {
        let text = |key: &str| conversation[key].as_str().unwrap().to_string();
        let mut show = self.machine.command(&self.oneharness);
        let out = show
            .args(["history", "show", &text("session")])
            .args(["--project", &text("project")])
            .args(["--history-dir", &text("history_dir"), "--format", format])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
}

/// The file oneharness keeps a conversation in.
#[cfg(unix)]
fn session_file(conversation: &Value) -> PathBuf {
    let store = Path::new(conversation["history_dir"].as_str().unwrap());
    let name = format!("{}.jsonl", conversation["session"].as_str().unwrap());
    fs::read_dir(store)
        .unwrap()
        .map(|project| project.unwrap().path().join(&name))
        .find(|file| file.is_file())
        .unwrap()
}

#[cfg(unix)]
#[test]
fn the_conversation_behind_a_verdict_is_what_oneharness_prints() {
    let machine = Machine::new();
    let judge = Judge::new(&machine, CLAUDE);
    let on = ("ONEHARNESS_HISTORY", PathBuf::from("1"));
    // A verdict about a file outside the rule's is asked again, in a session of its
    // own, here in a store that is not the default.
    let elsewhere = machine.at("elsewhere");
    let run = judge.lint(
        &[
            provider_answer("docs/b.md", "It is in the docs."),
            provider_answer("src/a.rs", "The message gives no next step."),
        ],
        &[on.clone(), ("ONEHARNESS_HISTORY_DIR", elsewhere.clone())],
    );
    let conversations = judge.conversations(&run);
    assert_eq!(conversations.len(), 2, "{conversations:#?}");
    assert_ne!(conversations[0]["session"], conversations[1]["session"]);
    for (index, (conversation, said)) in conversations
        .iter()
        .zip(["It is in the docs.", "The message gives no next step."])
        .enumerate()
    {
        assert_eq!(conversation["state"], "recorded");
        // As oneharness spells it: macOS keeps temp files behind a link.
        let store = elsewhere.canonicalize().unwrap();
        assert_eq!(conversation["history_dir"], store.to_str().unwrap());
        let transcript = judge.transcript(&run, index as u32);
        let shown: Value = serde_json::from_str(&judge.shown(conversation, "json")).unwrap();
        assert_eq!(transcript["records"], shown);
        assert_eq!(transcript["unavailable"], Value::Null);
        let record = &shown[0];
        assert_eq!(conversation["history_ids"], json!([record["history_id"]]));
        assert!(!record["prompt"].as_str().unwrap().is_empty());
        assert_eq!(record["text"], said);
        let events = record["events"].as_array().unwrap();
        assert!(events.iter().any(|e| e["name"] == "Read"), "{record:#}");
    }
    let asked = ["history", "conversation", &run, "1"];
    let text = judge.llmlint().args(asked).output().unwrap().stdout;
    assert_eq!(
        String::from_utf8(text).unwrap(),
        judge.shown(&conversations[1], "text")
    );

    // llmlint: ignore-block[tests_mirror_real_usage] the released oneharness stamps its index with the clock and takes no other moment, so moving the index back is the only way to have a session older than the days it looks over; what is under test still asks through `history show`
    // One indexed long before the days oneharness looks back over.
    let index = elsewhere.join(".index.d");
    for segment in fs::read_dir(&index).unwrap() {
        let segment = segment.unwrap().path();
        let name = segment.file_name().unwrap().to_str().unwrap().to_string();
        let today = &name["runs-".len().."runs-".len() + 10];
        let aged = fs::read_to_string(&segment)
            .unwrap()
            .replace(today, "2020-01-02");
        fs::write(index.join(name.replace(today, "2020-01-02")), aged).unwrap();
        fs::remove_file(segment).unwrap();
    }
    // llmlint: ignore-end[tests_mirror_real_usage]
    let aged = judge.transcript(&run, 1);
    assert_eq!(
        aged["records"][0]["text"],
        "The message gives no next step."
    );

    // Damaged, then deleted: each is an answer that says which.
    let file = session_file(&conversations[1]);
    fs::write(&file, "{ torn").unwrap();
    let state = |why: &str| {
        let answer = judge.transcript(&run, 1);
        assert_eq!(answer["unavailable"], why);
        assert_eq!(answer["records"], Value::Null);
        let out = judge.llmlint().args(asked).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains(why),
            "{out:?}"
        );
    };
    state("unreadable");
    fs::remove_file(&file).unwrap();
    state("missing");
}

#[cfg(unix)]
#[test]
fn a_verdict_failed_over_names_the_session_that_gave_it() {
    let machine = Machine::new();
    let routing = "run_mode = \"fallback\"\nharnesses = [\"codex\", \"claude-code\"]\n\
                   [harness.codex]\nbin = \"/nonexistent/codex\"";
    let judge = Judge::new(&machine, routing);
    let run = judge.lint(
        &[provider_answer("src/a.rs", "No next step.")],
        &[("ONEHARNESS_HISTORY", PathBuf::from("1"))],
    );
    let conversations = judge.conversations(&run);
    assert_eq!(conversations.len(), 1);
    assert_eq!(conversations[0]["harness"], "claude-code");
    let records = judge.transcript(&run, 0)["records"].clone();
    let answered = records.as_array().unwrap().last().unwrap().clone();
    assert_eq!(answered["text"], "No next step.");
    // It is found again by that session.
    let session = conversations[0]["session"].as_str().unwrap();
    let found = machine.ask(
        machine.llmlint(),
        &["history", "runs", "--session", session],
    );
    assert_eq!(found["rows"][0]["id"], run.as_str());
}

#[cfg(unix)]
#[test]
fn with_oneharnesss_history_off_a_run_is_recorded_without_its_conversation() {
    let machine = Machine::new();
    let judge = Judge::new(&machine, CLAUDE);
    let asked = ("LLMLINT_ONEHARNESS_MODEL", PathBuf::from("asked-model"));
    let run = judge.lint(&[provider_answer("src/a.rs", "No next step.")], &[asked]);
    let conversations = judge.conversations(&run);
    assert_eq!(conversations.len(), 1);
    assert_eq!(conversations[0]["harness"], "claude-code", "it did judge");
    assert_eq!(conversations[0]["model"], "asked-model");
    assert_eq!(conversations[0]["state"], "not-recorded");
    assert_eq!(conversations[0]["session"], Value::Null);
    let answer = judge.transcript(&run, 0);
    assert_eq!(answer["unavailable"], "not-recorded");
    assert_eq!(answer["records"], Value::Null);
    let kept: Vec<_> = fs::read_dir(machine.at("home")).unwrap().collect();
    assert!(kept.is_empty(), "oneharness's store is untouched: {kept:?}");
}

#[test]
fn answers_link_to_the_rule_the_commits_and_the_comparison() {
    assert_eq!(pin("onevcs-cli-version"), MIN_ONEVCS);
    let onevcs = released("onevcs", "onevcs-cli-version");
    let machine = Machine::new();
    let mut path = vec![onevcs.parent().unwrap().to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(path).unwrap();
    let llmlint = || {
        let mut command = machine.llmlint();
        command.env("PATH", &path).env(
            "LLMLINT_ONEHARNESS_BIN",
            cargo_bin("llmlint-mock-oneharness"),
        );
        command
    };
    let held = machine.git(&["rev-parse", "HEAD"]);
    fs::write(machine.at("shop/src/a.rs"), "fn b() {}\n").unwrap();
    let head = machine.commit();
    let mut lint = llmlint();
    lint.args(["--diff", "--diff-base", "HEAD~1"]);
    let run = history_id(lint);

    let site = "https://github.com/acme/shop";
    let library = History::open(machine.at("history"))
        .unwrap()
        .with_links(Onevcs::at(&onevcs));
    let document = machine.ask(llmlint(), &["history", "run", &run]);
    let answer = library.run(&run.parse().unwrap()).unwrap();
    assert_eq!(answer.links_unavailable, None);
    assert_eq!(document, json!(answer.document));
    let diff = &document["diff"];
    assert_eq!(diff["base_url"], format!("{site}/commit/{held}"));
    assert_eq!(diff["head_url"], format!("{site}/commit/{head}"));
    let compare = diff["compare_url"].as_str().unwrap();
    assert!(
        compare.starts_with(&format!("{site}/compare/{held}")),
        "{compare}"
    );
    assert!(compare.ends_with(&head), "{compare}");
    // The rule's file is linked at the commit origin holds, not the one it lacks.
    let line = |url: &Value| {
        let url = url.as_str().unwrap().to_string();
        assert!(
            url.starts_with(&format!("{site}/blob/{held}/llmlint.yml")),
            "{url}"
        );
        assert!(url.ends_with("#L8"), "{url}");
        url
    };
    let url = line(&document["rule_set"]["rules"][0]["url"]);

    let rule = machine.ask(llmlint(), &["history", "rule", "errors_say"]);
    line(&rule["definition"]["url"]);
    assert_eq!(rule["evaluations"][0]["diff"]["compare_url"], compare);
    let rules = machine.ask(llmlint(), &["history", "rules"]);
    line(&rules["rows"][0]["definition"]["url"]);
    let declared = machine.ask(llmlint(), &["rules", "--all"]);
    line(&declared["rules"][0]["url"]);
    let runs = machine.ask(llmlint(), &["history", "runs"]);
    assert_eq!(runs["rows"][0]["diff"]["compare_url"], compare);
    let change = machine.ask(llmlint(), &["history", "diff", &run]);
    assert_eq!(change["diff"]["compare_url"], compare);

    let text = llmlint().args(["history", "rule", "errors_say"]).output();
    let text = String::from_utf8(text.unwrap().stdout).unwrap();
    assert!(text.contains(&url), "{text}");
    assert!(!text.contains("No links"), "{text}");
    assert!(!text.contains("s3cret"), "{text}");
}
