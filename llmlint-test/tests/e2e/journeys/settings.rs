//! The history settings through every layer, in their order of strength: `--set` or
//! the SDK, the environment, a project's file, the user-level file, the default.
//! What a question reads is every layer but the project's.

// llmlint: ignore-file[e2e_not_mocked] these run the built llmlint-test and llmlint over real repositories and real settings files; the one stand-in is the repository's mock-oneharness fixture for the oneharness subprocess, which AGENTS.md makes the only thing the e2e suites stand in, and history_transcripts.rs drives the released oneharness

use std::fs;
use std::path::Path;

use llmlint_test::history::History;
use llmlint_test::{Options, SuiteRequest};

use super::history::{ask, id, kept_in, refused, shop, two_cases};
use crate::support::*;

const USER_LEVEL: &str = "home/.llmlint-test.yaml";

/// Run `split` with what each given layer sets, by the binary and by the SDK, which
/// must do the same; return the directory it was kept in, `None` when it was not.
struct Layers<'a> {
    s: &'a Sandbox,
}

impl Layers<'_> {
    fn user_level(&self, yaml: &str) {
        fs::write(self.s.base().join(USER_LEVEL), yaml).unwrap();
    }

    fn project(&self, yaml: &str) {
        fs::write(self.s.root().join("llmlint-test.yaml"), yaml).unwrap();
    }

    /// The report of a run, once by the binary and once by the SDK.
    fn run(&self, env: &[(&str, &str)], set: &[&str]) -> [serde_json::Value; 2] {
        let sets = set.iter().flat_map(|one| ["--set", one]);
        let mut cli = self.s.cmd(&["run", "split", "--format", "json"]);
        let out = cli.args(sets).envs(env.iter().copied()).output().unwrap();
        assert_eq!(code(&out), 0, "{}", stderr(&out));
        let sdk = self.s.with_wired_env(env, || {
            let request = SuiteRequest {
                options: Options {
                    cwd: Some(self.s.root()),
                    set: set.iter().map(|one| one.to_string()).collect(),
                    ..Options::default()
                },
                cases: vec!["split".into()],
                ..SuiteRequest::default()
            };
            serde_json::to_value(llmlint_test::run(&request).unwrap()).unwrap()
        });
        [parse(&out), sdk]
    }

    /// Whether both runs were kept in `directory`.
    fn kept(&self, directory: &Path, env: &[(&str, &str)], set: &[&str]) {
        for report in self.run(env, set) {
            let record = format!("suites/records/{}.json.gz", id(&report));
            assert!(
                directory.join(&record).is_file(),
                "{record} in {}",
                directory.display()
            );
        }
    }
}

const DIR: &str = "LLMLINT_TEST_HISTORY__DIR";

#[test]
fn each_history_setting_is_the_same_through_every_layer_in_its_order_of_strength() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let layers = Layers { s: &s };
    let at = |name: &str| s.base().join(name);
    let set = |name: &str| format!("history.dir={}", at(name).display());

    // Where: each layer over the ones below it.
    layers.kept(&kept_in(&s), &[], &[]);
    layers.user_level("history: { dir: by-user }\n");
    layers.kept(&at("home/by-user"), &[], &[]);
    layers.project("history: { dir: by-project }\n");
    layers.kept(&s.root().join("by-project"), &[], &[]);
    let by_env = at("by-env");
    let env = [(DIR, by_env.to_str().unwrap())];
    layers.kept(&by_env, &env, &[]);
    layers.kept(&at("by-set"), &env, &[&set("by-set")]);
    layers.kept(&at("home/in-home"), &env, &["history.dir=~/in-home"]);
    layers.kept(&s.root().join("near"), &env, &["history.dir=near"]);

    // Whether, how many, and with what text: the same from each layer alone.
    let own = at("own");
    let own_dir = set("own");
    let written = [
        ("enabled", "false"),
        ("max_suites", "1"),
        ("diffs", "false"),
    ];
    for (name, value) in written {
        let yaml = format!("history: {{ {name}: {value} }}\n");
        let env_name = format!("LLMLINT_TEST_HISTORY__{}", name.to_uppercase());
        let assignment = format!("history.{name}={value}");
        for layer in ["user-level", "project", "environment", "set"] {
            let _ = fs::remove_dir_all(&own);
            layers.user_level(if layer == "user-level" { &yaml } else { "" });
            layers.project(if layer == "project" { &yaml } else { "" });
            let env = [(env_name.as_str(), value)];
            let env = if layer == "environment" {
                &env[..]
            } else {
                &[]
            };
            let mut sets = vec![own_dir.as_str()];
            sets.extend((layer == "set").then_some(assignment.as_str()));
            let reports = layers.run(env, &sets);
            let ids: Vec<_> = reports.iter().map(|r| r.get("history_id")).collect();
            if name == "enabled" {
                assert_eq!(ids, [None, None], "{layer}");
                assert!(!own.exists(), "{layer}");
                continue;
            }
            let read = |args: &[&str]| ask(&s, &[args, &["--set", &own_dir]].concat());
            let kept = read(&["suites"]);
            let expected = if name == "max_suites" { 1 } else { 2 };
            assert_eq!(kept["total"], expected, "{name} by {layer}");
            let newest = kept["rows"][0]["id"].as_str().unwrap();
            assert_eq!(newest, id(&reports[1]), "{name} by {layer}");
            let patch = &read(&["diff", newest, "split"])["diff"]["patch"];
            assert_eq!(patch.is_null(), name == "diffs", "{name} by {layer}");
        }
    }
}

#[test]
fn a_question_reads_the_user_level_file_wherever_it_is_asked_and_never_a_projects() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let layers = Layers { s: &s };
    layers.user_level("history: { dir: ~/mine }\n");
    layers.kept(&s.base().join("home/mine"), &[], &[]);
    layers.project("history: { dir: by-project }\nnot: valid\n");
    let usage = ask(&s, &["usage"]);
    assert_eq!(
        usage["directory"],
        s.base().join("home/mine").to_str().unwrap()
    );
    assert_eq!(usage["suites"], 2);
    let sdk = s.with_wired_env(&[], || {
        let set = format!("history.dir={}", s.base().join("other").display());
        [History::open(&[]), History::open(&[set])].map(|h| h.unwrap().directory().to_path_buf())
    });
    assert_eq!(sdk, [s.base().join("home/mine"), s.base().join("other")]);

    layers.user_level("history: { max_suites: 0 }\n");
    let error = refused(&s, &["usage"]);
    assert!(
        error.contains(".llmlint-test.yaml") && error.contains("max_suites"),
        "{error}"
    );
}

/// Every setting there was before the history ones, in one file.
#[test]
fn a_settings_file_from_before_there_was_a_history_gives_what_it_gave() {
    let (s, first, second) = shop("shop");
    two_cases(&s, &first, &second);
    let layers = Layers { s: &s };
    layers.project(
        "schema_version: 1\ncases: [\"llmlint-tests/**/*.yaml\"]\nllmlint: { args: \
         [--no-history, --rationales], rules: expected }\njudge: { harness: claude-code, \
         timeout_secs: 60 }\nmax_parallel: 2\ninstructions: { names: [AGENTS.md], map: {}, \
         ignore: [] }\nacknowledge: []\n",
    );
    let (code, old) = s.json(&["run"]);
    assert_eq!((code, &old["summary"]["passed"]), (1, &1.into()));
    layers.project("max_parallel: 2\n");
    let (_, plain) = s.json(&["run"]);
    assert_eq!(without_timings(old), without_timings(plain));

    for (flag, setting) in [
        ("--history", "history.enabled"),
        ("--history-dir=x", "history.dir"),
        ("--history-max-runs=3", "history.max_suites"),
        ("--no-history-diffs", "history.diffs"),
    ] {
        layers.project(&format!("llmlint: {{ args: [\"{flag}\"] }}\n"));
        let out = s.cmd(&["check"]).output().unwrap();
        assert_eq!(crate::support::code(&out), 2, "{out:?}");
        let error = stderr(&out);
        assert!(
            error.contains(flag) && error.contains(&format!("`{setting}`")),
            "{error}"
        );
    }
}
