//! What the history journeys share: one machine with several repositories and one
//! history, and a code host serving rule sets by path.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); the llmlint these helpers run, the repositories, the code host and the history are real

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use llmlint::domain::config::{MaxRuns, Relevance};
use llmlint::domain::labels;
use llmlint::domain::report::Report;
use llmlint::history::documents::{Outcome, PatchRetention};
use llmlint::history::identity::wording_digest;
use llmlint::history::recording::{JudgedDiff, Recording};
use llmlint::history::History;
use serde_json::json;

use super::*;

/// A program no machine has, by a path that is absolute on the platform this runs on.
pub const NO_PROGRAM: &str = if cfg!(windows) {
    r"C:\srv\example\program"
} else {
    "/srv/example/program"
};

/// One machine: its repositories side by side, all recording into one history.
pub struct Machine {
    pub p: Project,
}

/// Everything a run says of itself for `verdicts`, and where.
pub struct Checkout<'a> {
    machine: &'a Machine,
    pub path: PathBuf,
}

impl Machine {
    pub fn new() -> Self {
        let machine = Machine { p: Project::new() };
        fs::create_dir_all(machine.home()).unwrap();
        machine
    }

    /// The history every command here records into and asks.
    pub fn history(&self) -> PathBuf {
        self.p.history_dir()
    }

    /// The home directory every command here has, whose config is the user-level one.
    pub fn home(&self) -> PathBuf {
        self.p.path().join("home")
    }

    /// A new repository `name` whose `origin` is `address`, holding `files` in one
    /// commit that `origin` has.
    pub fn repository(&self, name: &str, address: &str, files: &[(&str, &str)]) -> Checkout<'_> {
        for (path, text) in files {
            self.p.write(&format!("{name}/{path}"), text);
        }
        // As llmlint, started in it, spells it: macOS keeps temp files behind a link.
        let path = self.p.path().join(name);
        let path = if cfg!(unix) {
            path.canonicalize().unwrap()
        } else {
            path
        };
        git(&path, &["init", "-q", "-b", "main"]);
        git(&path, &["config", "user.email", "judge@example.com"]);
        git(&path, &["config", "user.name", "judge"]);
        git(&path, &["remote", "add", "origin", address]);
        let checkout = Checkout {
            machine: self,
            path,
        };
        checkout.commit();
        checkout.push();
        checkout
    }

    /// llmlint in `directory`, wired to the mock and to this machine's history.
    pub fn llmlint(&self, directory: &Path) -> Command {
        let mut command = self.p.bare();
        command
            .current_dir(directory)
            .env("LLMLINT_ONEHARNESS_BIN", mock_path())
            // Windows calls it by the second.
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            // Rule sets come from a host on this machine.
            .env("NO_PROXY", "*")
            .env("no_proxy", "*")
            .env("HTTP_PROXY", "")
            .env("http_proxy", "")
            .env("LLMLINT_CACHE_DIR", self.p.path().join(".cache"))
            .env("LLMLINT_PLUGIN_REFRESH", "1");
        command
    }

    /// The document `llmlint <args> --format json` prints.
    pub fn ask(&self, args: &[&str]) -> Value {
        let out = self
            .llmlint(self.p.path())
            .args(args)
            .args(["--format", "json"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// What `llmlint <args>` prints for a person.
    pub fn text(&self, args: &[&str]) -> String {
        let out = self.llmlint(self.p.path()).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// What `llmlint <args>` says as it refuses, with exit 2.
    pub fn refusal(&self, args: &[&str]) -> String {
        let out = self.llmlint(self.p.path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        String::from_utf8(out.stderr).unwrap()
    }

    /// The ids of the runs `llmlint history runs <args>` lists.
    pub fn runs(&self, args: &[&str]) -> Vec<String> {
        let list = self.ask(&[&["history", "runs"], args].concat());
        ids(&list["rows"])
    }
}

/// The `id` of each of `rows`.
pub fn ids(rows: &Value) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect()
}

impl Checkout<'_> {
    pub fn commit(&self) -> String {
        git(&self.path, &["add", "."]);
        git(&self.path, &["commit", "-q", "-m", "change"]);
        git_out(&self.path, &["rev-parse", "HEAD"])
    }

    /// Let the fetched `origin` hold what is checked out.
    pub fn push(&self) {
        git(
            &self.path,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
    }

    pub fn write(&self, path: &str, text: &str) {
        fs::write(self.path.join(path), text).unwrap();
    }

    /// llmlint here, answering `verdicts` (a mock verdict map).
    pub fn command(&self, args: &[&str], verdicts: Value) -> Command {
        let file = self.path.join(".git/verdicts.json");
        fs::write(&file, verdicts.to_string()).unwrap();
        let mut command = self.machine.llmlint(&self.path);
        command.env("LLMLINT_MOCK_VERDICTS", file).args(args);
        command
    }

    /// Record one run here, and return its id.
    pub fn lint(&self, args: &[&str], verdicts: Value) -> String {
        recorded(self.command(args, verdicts))
    }
}

/// Run a `lint` and return the id its JSON report gives.
pub fn recorded(mut command: Command) -> String {
    let out = command.args(["--format", "json"]).output().unwrap();
    let report: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    report["history_id"]
        .as_str()
        .unwrap_or_else(|| panic!("not recorded: {}", String::from_utf8_lossy(&out.stderr)))
        .to_string()
}

/// A code host on this machine: `GET <path>` answers with the text put there.
pub struct CodeHost {
    pub authority: String,
    files: Arc<Mutex<HashMap<String, String>>>,
}

impl CodeHost {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let authority = listener.local_addr().unwrap().to_string();
        let files: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let served = Arc::clone(&files);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default();
                let found = served.lock().unwrap().get(path).cloned();
                let (status, body) = match found {
                    Some(body) => ("200 OK", body),
                    None => ("404 Not Found", String::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        CodeHost { authority, files }
    }

    pub fn put(&self, path: &str, text: &str) {
        let mut files = self.files.lock().unwrap();
        files.insert(path.to_string(), text.to_string());
    }

    /// The address of `path` on it.
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.authority)
    }
}

/// Every file under `directory`, with its size.
pub fn tree(directory: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            found.extend(tree(&entry.path()));
        } else {
            found.push((entry.path(), entry.metadata().unwrap().len()));
        }
    }
    found.sort();
    found
}

/// One made-up run for [`seed`].
pub struct Seed<'a> {
    /// How long ago it ended.
    pub age: Duration,
    pub repository: &'a str,
    /// The text of its one rule, `errors_say` of `acme/shared-rules`.
    pub wording: &'a str,
    pub outcome: Outcome,
    pub labels: &'a [&'a str],
}

pub const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Keep a run that ended when a journey needs it to have, through the library's own
/// recorder, which a real `lint` ends in too. Returns its id.
pub fn seed(directory: &Path, seed: &Seed) -> String {
    let source = json!({
        "id": "github.com/acme/shared-rules/rules/shared.yml", "kind": "plugin",
        "repository": "github.com/acme/shared-rules", "path": "rules/shared.yml",
        "ref": "v1", "version": "1.2", "pin": "1", "url": null,
    });
    let relevance = Relevance::Always(true);
    let rule_id = "github.com/acme/shared-rules/rules/shared.yml#errors_say";
    let rule_set = json!({
        "schema_version": 1, "repository": seed.repository, "sources": [source],
        "agents": [{"name": "default", "framing": ""}],
        "rules": [{
            "id": rule_id, "name": "errors_say", "description": seed.wording,
            "agent": "default", "judges": 1, "files": {"include": ["src/**"], "exclude": []},
            "relevance": relevance, "rationale": true, "require_line_attribution": false,
            "source": source, "line": 5, "url": null, "overrides": [],
            "digest": wording_digest(seed.wording, &relevance),
        }],
    });
    let outcome = json!({
        "rule_id": rule_id, "outcome": seed.outcome, "rationale": "Made up.",
        "votes": {"total": 1, "hold": 1}, "judges": [], "violations": [],
        "skip_reason": null, "conversations": [],
    });
    let age = seed.age.as_secs();
    let recording = Recording {
        at: SystemTime::now() - seed.age,
        command: "lint".to_string().try_into().unwrap(),
        directory: "/srv/example/shop".into(),
        exit_code: 0,
        config_files: Vec::new(),
        labels: labels::parse_flags(
            &seed
                .labels
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>(),
        )
        .unwrap()
        .into_iter()
        .collect(),
        harness_labels: Default::default(),
        report: Report::new(Vec::new(), Vec::new()),
        rule_set: serde_json::from_value(rule_set).unwrap(),
        position: None,
        diff: Some(JudgedDiff {
            base: Some("a".repeat(40).try_into().unwrap()),
            head: Some("b".repeat(40).try_into().unwrap()),
            files: vec![(
                format!("src/{age}.rs").try_into().unwrap(),
                format!("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -0,0 +1 @@\n+// {age}\n"),
            )],
        }),
        outcomes: vec![serde_json::from_value(outcome).unwrap()],
        conversations: Vec::new(),
    };
    History::open(directory)
        .unwrap()
        .record(&recording, PatchRetention::Kept, MaxRuns::Unlimited)
        .unwrap()
        .into()
}
