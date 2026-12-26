//! `llmlint::discovery` as another program uses it: `discovery_library/notes.rs`
//! links that module alone, for documents llmlint knows nothing of.

// llmlint: ignore-file[e2e_not_mocked] the notes plugin is a real program behind the real contract; nothing of llmlint is stood in for

use llmlint::discovery::{Discovered, DiscoveryPlugin, Invalid, PluginName, Sources};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::history_support::*;
use super::*;

/// A plugin of the notes program's own, one note to an answer: it keeps notes in a
/// folder, and is told how to fail by a file there.
const NOTES_PLUGIN: &str = r#"
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
const folder = process.argv[2];
let request = "";
for await (const chunk of process.stdin) request += chunk;
request = JSON.parse(request);
appendFileSync(join(folder, "asked"), `${JSON.stringify(request)}\n`);
const told = existsSync(join(folder, "told")) ? readFileSync(join(folder, "told"), "utf8") : "";
if (told === "hang") await new Promise(() => setInterval(() => {}, 1000));
const titles = readFileSync(join(folder, "titles"), "utf8").split("\n");
const at = Number(request.cursor ?? 0);
const answer =
  told && told !== "untitled"
    ? { error: { kind: told, retry_after_seconds: 60 } }
    : request.request === "discover"
      ? {
          notes: told ? [{ title: "" }] : titles.slice(at, at + 1).map((title) => ({ title })),
          cursor: String(Math.min(at + 1, titles.length)),
          more: at + 1 < titles.length,
        }
      : { whole: `all of ${request.title}` };
console.log(JSON.stringify({ schema_version: 1, ...answer }));
"#;

struct Notes {
    machine: Machine,
}

impl Notes {
    fn new() -> Self {
        let machine = Machine::new();
        machine.p.write("notes.mjs", NOTES_PLUGIN);
        machine.p.write("folder/titles", "one\ntwo");
        Notes { machine }
    }

    fn at(&self, path: &str) -> String {
        self.machine.p.path().join(path).display().to_string()
    }

    fn entry(&self) -> Value {
        let command = ["bun".into(), self.at("notes.mjs"), self.at("folder")];
        json!({"name": "elsewhere", "command": command})
    }

    /// What the notes program says to `verb`, keeping its index in `index`.
    fn run(&self, index: &str, verb: &str) -> Value {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_llmlint-e2e-notes"));
        command.args([&self.at(index), &self.entry().to_string(), verb]);
        let out = command.output().unwrap();
        assert!(out.status.success(), "{verb}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn cursors(&self) -> Vec<Value> {
        let asked = fs::read_to_string(self.at("folder/asked")).unwrap();
        asked
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["cursor"].clone())
            .collect()
    }
}

#[test]
fn another_program_discovers_documents_of_its_own() {
    let notes = Notes::new();
    let shown = notes.run("index", "show");
    assert_eq!(shown["states"][0]["reason"], "not-yet-reached");
    assert_eq!(shown["indexed"], json!([]));

    let refreshed = notes.run("index", "refresh");
    assert_eq!(refreshed[0]["state"], "ok");
    assert_eq!(notes.cursors(), [Value::Null, json!("1")]);
    let one = json!(["elsewhere", {"notes": [{"title": "one"}]}]);
    let two = json!(["elsewhere", {"notes": [{"title": "two"}]}]);
    let shown = notes.run("index", "show");
    assert_eq!(shown["indexed"], json!([one, two]));
    assert!(shown["bytes"][0][1].as_u64().unwrap() > 0);

    // The next refresh, of that one alone, goes on from the last cursor.
    notes.machine.p.write("folder/titles", "one\ntwo\nthree");
    notes.run("index", "refresh:elsewhere");
    assert_eq!(notes.cursors()[2..], [json!("2")]);
    let three = json!(["elsewhere", {"notes": [{"title": "three"}]}]);
    let whole = json!([one, two, three]);
    assert_eq!(notes.run("index", "show")["indexed"], whole);

    // The kinds of failure and the limits are the same as llmlint's.
    for (told, reason) in [
        ("rate-limited", "rate-limited"),
        ("auth", "auth"),
        // Refused by the program's own check.
        ("untitled", "invalid-answer"),
        ("hang", "timed-out"),
    ] {
        notes.machine.p.write("folder/told", told);
        let failed = notes.run("index", "refresh");
        assert_eq!(failed[0]["reason"], reason);
        assert!(failed[0]["last_reached"].is_string());
        assert_eq!(notes.run("index", "show")["indexed"], whole, "{told}");
    }
    assert_eq!(
        notes.run("index", "read:elsewhere"),
        json!({"unread": "timed-out"})
    );
    fs::remove_file(notes.at("folder/told")).unwrap();
    let read = notes.run("index", "read:elsewhere");
    assert_eq!(read["answer"]["whole"], "all of one");
    let read = notes.run("index", "read-as-list:elsewhere");
    assert_eq!(read, json!({"unread": "invalid-answer"}));
    let asked = notes.cursors().len();
    let read = notes.run("index", "read-no-object:elsewhere");
    assert_eq!(read, json!({"unread": "not-started"}));
    assert_eq!(notes.cursors().len(), asked);
    let read = notes.run("index", "read:nobody");
    assert_eq!(read, json!({"unread": "not-started"}));

    // llmlint, asking a plugin of the same name, keeps to an index of its own.
    let history = notes.machine.history();
    let entry = notes.entry().to_string();
    let asked = ["history", "refresh", "--discovery", &entry];
    let refresh = notes.machine.ask(&asked);
    assert_eq!(refresh["discovery"][1]["reason"], "invalid-answer");
    let before = tree(&history);
    let shown = notes.run("index", "show");
    assert_eq!(shown["states"][0]["reason"], "timed-out");
    assert_eq!(shown["indexed"], whole);
    assert_eq!(notes.run("index", "forget:elsewhere"), true);
    assert_eq!(notes.run("index", "show")["indexed"], json!([]));
    assert_eq!(tree(&history), before);
}

/// Documents nobody gives, for an index that is never opened.
#[derive(Debug, Serialize, Deserialize)]
struct Nothing {}

impl Discovered for Nothing {
    fn check(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// An entry built in Rust passes no reader that would refuse it.
#[test]
fn an_entry_built_in_code_is_held_to_what_a_written_one_is() {
    let folder = tempfile::tempdir().unwrap();
    let index = folder.path().join("index");
    let good = DiscoveryPlugin {
        name: PluginName::try_from("elsewhere".to_string()).unwrap(),
        command: vec!["/srv/example/program".to_string()],
        env: Vec::new(),
    };
    let secret = "s3cret-value";
    let but = |command: &[&str], env: &[String]| DiscoveryPlugin {
        command: command.iter().map(|part| part.to_string()).collect(),
        env: env.to_vec(),
        ..good.clone()
    };
    for (plugins, said) in [
        (vec![but(&[], &[])], "names no program"),
        (vec![but(&["./program"], &[])], "absolute path"),
        (vec![but(&["/srv/a", "b\0c"], &[])], "NUL character"),
        (
            vec![but(&["/srv/a"], &[format!("A_TOKEN={secret}")])],
            "never a value",
        ),
        (vec![good.clone(), good.clone()], "two plugins are named"),
    ] {
        let refused = Sources::<Nothing>::open(&index, plugins).unwrap_err();
        let refused = refused.to_string();
        assert!(
            refused.contains(said) && !refused.contains(secret),
            "{refused}"
        );
        assert!(!index.exists());
    }
    assert!(Sources::<Nothing>::open(&index, vec![good]).is_ok());
}
