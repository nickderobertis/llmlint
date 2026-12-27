//! From a case that did not answer as expected to the lint run, the diff and the
//! whole conversation behind it, over the released oneharness's own history. Only
//! the model provider is doubled, by that oneharness's deterministic responder.

// llmlint: ignore-file[e2e_not_mocked] llmlint-test, llmlint and the released oneharness run for real; the model provider, the paid boundary, is the one process doubled, by oneharness's own responder

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use llmlint_test::history::query::{CaseOfSuite, ConversationQuery, RunQuery};
use llmlint_test::history::History;
use serde_json::{json, Value};

use super::history::{ask, id, kept_in, read, shop};
use crate::support::*;

/// The install `just bootstrap` makes of the pinned oneharness.
fn released_oneharness() -> PathBuf {
    let version = include_str!("../../../oneharness-version").trim();
    let bin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.dev")
        .join(format!("oneharness-cli-{version}/bin/oneharness"));
    assert!(bin.is_file(), "no {}: run `just bootstrap`", bin.display());
    bin.canonicalize().unwrap()
}

/// A verdict on rule `small`, as the `claude-code` provider streams it: it reads a
/// file, then answers.
fn provider_answer(rationale: &str) -> String {
    let events = [
        json!({"type": "system", "subtype": "init", "session_id": "provider-session"}),
        json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "call-1", "name": "Read", "input": {"file_path": "src/a.rs"}}
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "call-1", "content": "fn a() {}"}
        ]}}),
        json!({"type": "result", "result": rationale, "session_id": "provider-session",
        "structured_output": {"small": {
            "name": "small", "rationale": rationale, "holds": false,
            "violations": [{"file": "src/a.rs", "line": 3, "message": "Split it."}],
        }}}),
    ];
    events.map(|event| event.to_string()).join("\n")
}

/// `document` without its links, which the llmlint on this machine may or may not
/// have an onevcs to build.
fn without_links(mut document: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(members) => {
                members.retain(|name, _| name != "url" && !name.ends_with("_url"));
                members.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut document);
    document
}

#[test]
fn the_whole_way_from_a_case_to_the_conversation_behind_it_is_llmlints_own() {
    let (s, _, second) = shop("shop");
    s.cases(&case_yaml(
        &s,
        "lenient",
        &second,
        "    expect:\n      - { rule: small, result: pass }\n",
    ));
    let oneharness = released_oneharness();
    let provider = s.base().join("provider.sh");
    let script = format!(
        "#!/bin/sh\nONEHARNESS_INTERNAL_MOCK_HARNESS=claude-code exec '{}' \"$@\"\n",
        oneharness.display()
    );
    fs::write(&provider, script).unwrap();
    fs::set_permissions(&provider, fs::Permissions::from_mode(0o755)).unwrap();
    let harness = s.base().join("harness.toml");
    let config = format!(
        "harnesses = [\"claude-code\"]\n[harness.claude-code]\nbin = \"{}\"\n",
        provider.display()
    );
    fs::write(&harness, config).unwrap();
    let real = |command: &mut Command| {
        command
            .env("LLMLINT_ONEHARNESS_BIN", &oneharness)
            .env("LLMLINT_ONEHARNESS_CONFIG", &harness);
    };
    let run = |recorded: &str| -> Value {
        let mut command = s.cmd(&["run", "--format", "json"]);
        real(&mut command);
        let out = command
            .env("ONEHARNESS_HISTORY", recorded)
            .env("MOCK_STDOUT", provider_answer("add_c does two things."))
            .output()
            .unwrap();
        assert_eq!(code(&out), 1, "{}", stderr(&out));
        parse(&out)
    };
    let suite = id(&run("1"));

    let failing = ask(&s, &["cases", "--as-expected", "no"]);
    assert_eq!(failing["rows"][0]["name"], "lenient");
    let latest = &failing["rows"][0]["recent"][0]["suite"];
    assert_eq!(latest, suite.as_str());
    let kept = ask(&s, &["suite", &suite]);
    let lint_run = kept["cases"][0]["lint_run"].as_str().unwrap();
    let env = [("LLMLINT_ONEHARNESS_BIN", oneharness.to_str().unwrap())];
    let ours = |args: &[&str]| -> Value {
        let mut command = s.cmd(&["history"]);
        real(&mut command);
        let out = command
            .args(args)
            .args(["--format", "json"])
            .output()
            .unwrap();
        assert_eq!(code(&out), 0, "{}", stderr(&out));
        parse(&out)
    };
    let theirs = |args: &[&str], format: &str| -> String {
        let mut command = Command::new(built("llmlint"));
        s.wire(&mut command);
        real(&mut command);
        let lint = kept_in(&s).join("lint");
        command.arg("history").args(args).arg("--dir").arg(lint);
        let out = command
            .args(["--format", format])
            .current_dir(s.base())
            .output()
            .unwrap();
        assert_eq!(code(&out), 0, "{}", stderr(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    let document =
        |args: &[&str]| -> Value { serde_json::from_str(&theirs(args, "json")).unwrap() };

    // llmlint's documents, with what the real checkout says in the snapshot's place.
    let mut rules = Command::new(built("llmlint"));
    s.wire(&mut rules);
    let rules = rules
        .args(["rules", "--all", "--format", "json"])
        .current_dir(s.root());
    let rules = parse(&rules.output().unwrap());
    let base = s.sha("HEAD~1");
    let mut expected = document(&["run", lint_run]);
    assert_eq!(
        expected["repository"],
        Value::Null,
        "the snapshot has no origin"
    );
    assert_ne!(expected["diff"]["base"], base.as_str());
    expected["repository"] = rules["repository"].clone();
    expected["diff"]["base"] = json!(base);
    let small = "github.com/acme/shop/llmlint.yml#small";
    expected["outcomes"][0]["rule_id"] = json!(small);
    expected["conversations"][0]["rules"] = json!([small]);
    expected["rule_set"] = {
        let mut set = expected["rule_set"].clone();
        for member in ["repository", "sources"] {
            set[member] = rules[member].clone();
        }
        for (judged, real) in set["rules"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(rules["rules"].as_array().unwrap())
        {
            assert_eq!(judged["name"], real["name"]);
            for member in ["id", "source", "line", "overrides"] {
                judged[member] = real[member].clone();
            }
        }
        set
    };
    let given = ours(&["run", &suite, "lenient"]);
    assert_eq!(
        without_links(given["run"].clone()),
        without_links(expected.clone())
    );
    let page = "https://github.com/acme/shop";
    assert_eq!(
        given["run"]["diff"]["base_url"],
        format!("{page}/commit/{base}")
    );
    let line = given["run"]["rule_set"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["id"] == small)
        .unwrap();
    let head = s.sha("HEAD");
    assert_eq!(
        line["url"],
        format!("{page}/blob/{head}/llmlint.yml?plain=1#L6")
    );

    let changed = given["run"]["rule_set"]["rules"].as_array().unwrap();
    let changed = changed.iter().find(|rule| rule["name"] == "errors_say");
    let change = &changed.unwrap()["overrides"][0];
    let config = format!("{page}/blob/{head}/llmlint.yml");
    assert_eq!(change["url"], format!("{config}?plain=1#L7"));
    assert_eq!(change["source"]["url"], config);

    let mut diff = document(&["diff", lint_run]);
    diff["diff"]["base"] = json!(base);
    let given = ours(&["diff", &suite, "lenient"]);
    assert_eq!(without_links(given["diff"].clone()), without_links(diff));
    assert!(given["diff"]["patch"]
        .as_str()
        .unwrap()
        .contains("+fn add_c() {}"));
    assert!(read(&s, &["diff", &suite, "lenient"]).contains("+fn add_c() {}"));

    let mut conversation = document(&["conversation", lint_run, "0"]);
    conversation["conversation"]["rules"] = json!([small]);
    let given = ours(&["conversation", &suite, "lenient", "0"]);
    assert_eq!(given["conversation"], conversation);
    let records = &given["conversation"]["records"];
    assert_eq!(records[0]["text"], "add_c does two things.");
    assert!(records[0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["name"] == "Read"));
    let mut text = s.cmd(&["history", "conversation", &suite, "lenient", "0"]);
    real(&mut text);
    let text = String::from_utf8(text.output().unwrap().stdout).unwrap();
    let transcript = theirs(&["conversation", lint_run, "0"], "human");
    assert!(
        text.ends_with(&transcript) && !transcript.trim().is_empty(),
        "{text}"
    );

    let listed = read(&s, &["suite", &suite]);
    assert!(listed.contains("conversation 0 recorded"), "{listed}");

    // Found by the session that judged it too, by its name or a record's id.
    let judged = given["conversation"]["conversation"].clone();
    let by_run = ours(&["run", &suite, "lenient"]);
    for session in [&judged["session"], &judged["history_ids"][0]] {
        let session = session.as_str().unwrap();
        assert_eq!(ours(&["run", "--session", session]), by_run);
    }

    // The SDK gives each of them too.
    let of = CaseOfSuite {
        suite: suite.clone().try_into().unwrap(),
        case: "lenient".try_into().unwrap(),
    };
    let sdk = s.with_wired_env(&env, || {
        let history = History::open(&[]).unwrap();
        let session = judged["session"].as_str().unwrap().to_string();
        let session = session.try_into().unwrap();
        let conversation = ConversationQuery {
            of: of.clone(),
            index: 0,
        };
        assert_eq!(
            history.conversation_text(&conversation).unwrap(),
            Some(transcript.clone())
        );
        [
            history.run(&RunQuery::Case(of.clone())).unwrap(),
            history.run(&RunQuery::Session { session }).unwrap(),
            history.diff(&of).unwrap(),
            history.conversation(&conversation).unwrap(),
        ]
        .map(|answer| json!(answer))
    });
    let cli = [
        by_run.clone(),
        by_run,
        ours(&["diff", &suite, "lenient"]),
        given,
    ];
    assert_eq!(sdk, cli);

    // One oneharness kept no history of says so.
    let unrecorded = id(&run("0"));
    let state = &ask(&s, &["suite", &unrecorded])["cases"][0]["conversations"][0]["state"];
    assert_eq!(state, "not-recorded");
    let given = ours(&["conversation", &unrecorded, "lenient", "0"]);
    assert_eq!(given["conversation"]["unavailable"], "not-recorded");
    let text = read(&s, &["conversation", &unrecorded, "lenient", "0"]);
    assert!(text.contains("was not recorded"), "{text}");

    // One whose file is torn is there and cannot be read, and one a person cleared
    // from oneharness's own history is gone.
    let sessions = judged["history_dir"].as_str().unwrap();
    // Both canonical: a temporary directory may be reached through a link, as macOS's is.
    let [cleared, sandbox] =
        [Path::new(sessions), s.base()].map(|p| dunce::canonicalize(p).unwrap());
    assert!(cleared.starts_with(sandbox), "{sessions}");
    let says = |unavailable: &str, words: &str| {
        let conversation = ["conversation", &suite, "lenient", "0"];
        let given = ours(&conversation);
        assert_eq!(given["conversation"]["unavailable"], unavailable);
        let mut text = s.cmd(&["history"]);
        real(text.args(conversation));
        let text = String::from_utf8(text.output().unwrap().stdout).unwrap();
        assert!(text.contains(words), "{text}");
    };
    let session = format!("{}.jsonl", judged["session"].as_str().unwrap());
    let kept = fs::read_dir(sessions)
        .unwrap()
        .map(|project| project.unwrap().path().join(&session))
        .find(|file| file.is_file())
        .unwrap();
    fs::write(kept, "torn").unwrap();
    says("unreadable", "oneharness cannot read it");
    fs::remove_dir_all(sessions).unwrap();
    says("missing", "is gone from the history");
}
