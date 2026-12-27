#![cfg(unix)]
//! release.yml's check of an installed llmlint-ui (`.github/scripts/smoke-ui.sh`) over a
//! program that is whole, and over ones that each lack one thing. The real program is
//! asked by llmlint-ui-packaging, which builds the wheel.

// llmlint: ignore-file[shell_test_tiers_stay_split] offline as publish.rs's journeys are: the program is a stand-in on 127.0.0.1 in a scratch directory, and the host tools used (bash, node, curl) are what the step itself runs or the gate requires, so a separate project would be selected by exactly the same edits

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

/// An installed llmlint-ui, being what the JSON beside it says.
const PROGRAM: &str = r#"#!/usr/bin/env node
const { createServer } = require('node:http');
const being = JSON.parse(require('node:fs').readFileSync(__filename + '.json', 'utf8'));
if (process.argv[2] === '--version') {
  if (being.version === null) process.exit(1);
  console.log(being.version);
} else if (being.ends) {
  console.error(being.ends);
  process.exit(3);
} else {
  createServer((asked, answer) => {
    const body = being.answers[asked.url];
    answer.writeHead(typeof body === 'string' ? 200 : 500);
    answer.end(body ?? undefined);
  }).listen(0, '127.0.0.1', function () {
    console.log('llmlint-ui: http://127.0.0.1:' + this.address().port + '/');
  });
}
"#;

/// The check of version 7.8.9 over a program in `folder`, whole but for `change`.
fn check(folder: &Path, change: &Value) -> Output {
    let mut being = json!({
        "version": "llmlint-ui 7.8.9",
        "answers": {
            "/": "<title>llmlint</title><script src=\"/assets/index-1.js\"></script>",
            "/assets/index-1.js": "draw()",
            "/api/runs": "{\"rows\":[]}",
            "/api/links": "{\"state\":\"ready\"}",
        },
    });
    for (name, value) in change.as_object().unwrap() {
        match name.starts_with('/') {
            true => being["answers"][name] = value.clone(),
            false => being[name] = value.clone(),
        }
    }
    let program = folder.join("llmlint-ui");
    fs::write(&program, PROGRAM).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(folder.join("llmlint-ui.json"), being.to_string()).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    Command::new("bash")
        .arg(root.join(".github/scripts/smoke-ui.sh"))
        .arg("7.8.9")
        .arg(&program)
        .env("TMPDIR", folder)
        .output()
        .unwrap()
}

#[test]
fn an_installed_program_passes_whole_and_any_other_is_told_what_it_lacks() {
    let folder = tempfile::tempdir().unwrap();
    let whole = check(folder.path(), &json!({}));
    let said = String::from_utf8_lossy(&whole.stdout);
    assert_eq!(
        said, "smoke test passed for llmlint-ui 7.8.9: links ready\n",
        "{whole:?}"
    );

    for (change, why) in [
        (json!({"version": null}), "--version failed"),
        (
            json!({"version": "llmlint-ui 7.8.8"}),
            "says 'llmlint-ui 7.8.8', not 'llmlint-ui 7.8.9'",
        ),
        (
            json!({"ends": "no such address"}),
            "it said 'no such address'",
        ),
        (json!({"/": null}), "its page was not served"),
        (json!({"/": "the API is at /api"}), "built without its page"),
        (json!({"/": "<title>llmlint</title>"}), "names no script"),
        (
            json!({"/assets/index-1.js": null}),
            "which it does not serve",
        ),
        (json!({"/assets/index-1.js": ""}), "index-1.js empty"),
        (json!({"/api/runs": null}), "its API did not answer"),
        (
            json!({"/api/runs": "{\"rows\":[{}]}"}),
            "other than no runs",
        ),
        (json!({"/api/runs": "\"rows\":[]"}), "other than no runs"),
        (json!({"/api/links": null}), "/api/links did not answer"),
        (json!({"/api/links": "{}"}), "gave no state there is: {}"),
        (
            json!({"/api/links": "{\"state\":\"broken\"}"}),
            "gave no state there is",
        ),
    ] {
        let out = check(folder.path(), &change);
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{change}: {out:?}");
        assert!(said.contains(why), "{change}: {said}");
        assert!(out.stdout.is_empty(), "{change}: {out:?}");
    }
    // The program, what it is, and nothing of the check's own.
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}
