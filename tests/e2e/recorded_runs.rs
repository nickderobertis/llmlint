//! What a recorded run holds, how it is found again, and which history it is in.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); every journey runs the real llmlint over real repositories and a real history directory

use llmlint::history::documents::Outcome;
use serde_json::json;

use super::history_support::*;
use super::*;

/// A repository with a plugin beside it: `docs_match`, whose `judges` the
/// repository overrides, and `never_judged`; and rules of its own.
const CONFIG: &str = r#"version: 1
plugins: ["../shared-rules/shared.yml"]
files:
  include: ["src/**"]
rules:
  - name: money_is_exact
    description: "true when money is exact; false otherwise."
  - name: docs_only
    description: "true when documented; false otherwise."
    files:
      include: ["docs/**"]
  - name: docs_match
    override: true
    judges: 3
"#;

const PLUGIN: &str = r#"version: 2.1.0
rules:
  - name: docs_match
    description: >-
      true when the docs match;
      false otherwise.
  - name: never_judged
    description: "true when ok; false otherwise."
    relevance: false
"#;

fn two_repositories(machine: &Machine) -> Checkout<'_> {
    machine.repository(
        "shared-rules",
        "https://github.com/acme/shared-rules",
        &[("shared.yml", PLUGIN)],
    );
    machine.repository(
        "shop",
        "https://github.com/acme/shop",
        &[("llmlint.yml", CONFIG), ("src/a.rs", "fn a() {}\n")],
    )
}

/// `(name, source, line)` of each rule of a `rule-set`.
fn declared(rule_set: &Value) -> Vec<(String, String, u64)> {
    let rules = rule_set["rules"].as_array().unwrap().iter();
    let text = |value: &Value| value.as_str().unwrap().to_string();
    rules
        .map(|r| {
            (
                text(&r["name"]),
                text(&r["source"]["id"]),
                r["line"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn expected_rules() -> Vec<(String, String, u64)> {
    let shop = "github.com/acme/shop/llmlint.yml";
    let shared = "github.com/acme/shared-rules/shared.yml";
    [
        ("money_is_exact", shop, 6),
        ("docs_only", shop, 8),
        ("docs_match", shared, 3),
        ("never_judged", shared, 7),
    ]
    .map(|(name, source, line)| (name.to_string(), source.to_string(), line))
    .to_vec()
}

#[test]
fn a_run_lists_every_rule_in_force_with_its_file_and_line() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let all = shop.lint(
        &[],
        json!({
            "money_is_exact": true,
            "docs_match": [true, {"holds": false, "violations": [
                {"file": "src/a.rs", "line": 1, "message": "One judge's own."}
            ]}, true],
        }),
    );
    let run = machine.ask(&["history", "run", &all]);
    assert_eq!(declared(&run["rule_set"]), expected_rules(), "{run:#}");
    let docs_match = &run["rule_set"]["rules"][2];
    assert_eq!(docs_match["source"]["version"], "2.1.0");
    assert_eq!(docs_match["source"]["kind"], "plugin");
    assert_eq!(docs_match["judges"], 3);
    assert_eq!(docs_match["overrides"][0]["field"], "judges");
    assert_eq!(
        docs_match["overrides"][0]["source"]["id"],
        "github.com/acme/shop/llmlint.yml"
    );
    assert_eq!(docs_match["overrides"][0]["line"], 14);

    let outcome = |name: &str| {
        let outcomes = run["outcomes"].as_array().unwrap();
        let of = |o: &&Value| {
            o["rule_id"]
                .as_str()
                .unwrap()
                .ends_with(&format!("#{name}"))
        };
        outcomes.iter().find(of).unwrap().clone()
    };
    assert_eq!(outcome("docs_only")["outcome"], "skipped");
    assert_eq!(outcome("docs_only")["skip_reason"], "no-files");
    assert_eq!(outcome("never_judged")["outcome"], "not_relevant");
    assert_eq!(outcome("never_judged")["skip_reason"], "never-relevant");
    let voted = outcome("docs_match");
    assert_eq!(voted["outcome"], "pass");
    assert_eq!(voted["votes"]["total"], 3);
    let judges = voted["judges"].as_array().unwrap();
    assert_eq!(judges.len(), 3);
    assert_eq!(voted["violations"], json!([]), "the rule held");
    for judge in judges {
        let own = match judge["outcome"].as_str().unwrap() {
            "fail" => json!([{
                "file": "src/a.rs", "line": 1, "end_line": null, "message": "One judge's own.",
            }]),
            _ => json!([]),
        };
        assert_eq!(judge["violations"], own);
    }
    assert_eq!(voted["conversations"], json!([0, 1, 2]));

    // One rule selected: the others were in force all the same.
    let one = shop.lint(
        &["--rule", "money_is_exact"],
        json!({"money_is_exact": true}),
    );
    let run = machine.ask(&["history", "run", &one]);
    assert_eq!(declared(&run["rule_set"]), expected_rules());
    assert_eq!(run["outcomes"].as_array().unwrap().len(), 1);

    let text = machine.text(&["history", "run", &one]);
    assert!(
        text.contains("not selected  docs_match  shared.yml:3"),
        "{text}"
    );
    assert!(
        text.contains("judges changed by github.com/acme/shop/llmlint.yml:14"),
        "{text}"
    );
}

#[test]
fn a_rule_no_judge_answered_for_is_recorded_as_errored() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let mut command = shop.command(&["--rule", "money_is_exact"], json!({}));
    command.env("LLMLINT_MOCK_NO_STRUCTURED", "1");
    let id = recorded(command);
    let run = machine.ask(&["history", "run", &id]);
    assert_eq!(run["exit_code"], 2);
    assert_eq!(run["outcomes"][0]["outcome"], "errored");
    assert_eq!(run["counts"]["errored"], 1);
    assert_eq!(run["errors"].as_array().unwrap().len(), 1, "{run:#}");
}

#[test]
fn every_rule_in_force_is_answered_before_and_long_after_a_run() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let ask_rules = |format: &str| {
        let mut command = machine.llmlint(&shop.path);
        let out = command
            .args(["rules", "--all", "--format", format])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let rule_set: Value = serde_json::from_str(&ask_rules("json")).unwrap();
    assert_eq!(declared(&rule_set), expected_rules());
    assert_eq!(rule_set["repository"], "github.com/acme/shop");
    assert_eq!(
        rule_set["rules"][2]["description"],
        "true when the docs match; false otherwise."
    );
    let text = ask_rules("human");
    assert!(text.contains("docs_match  shared.yml:3"), "{text}");
    assert!(!machine.history().exists(), "asking needs no history");

    let old = Seed {
        age: 120 * DAY,
        repository: "github.com/acme/retired",
        wording: RULE,
        outcome: Outcome::Fail,
        labels: &[],
    };
    seed(&machine.history(), &old);
    shop.lint(
        &["--rule", "money_is_exact"],
        json!({"money_is_exact": true}),
    );
    let rules = machine.ask(&["history", "rules"]);
    let row = |name: &str| {
        let rows = rules["rows"].as_array().unwrap();
        rows.iter()
            .find(|r| r["definition"]["name"] == name)
            .unwrap_or_else(|| panic!("no {name}: {rules:#}"))
    };
    assert_eq!(rules["total"], 5);
    assert_eq!(
        row("errors_say")["counts"]["fail"],
        0,
        "outside the 90 days"
    );
    assert!(row("errors_say")["last_failed"].is_string());
    assert_eq!(row("money_is_exact")["counts"]["pass"], 1);
    assert_eq!(
        row("docs_match")["last_evaluated"],
        Value::Null,
        "in force, never judged"
    );

    let overview = machine.ask(&["history", "overview"]);
    let of = |id: &str| {
        let rows = overview["repositories"].as_array().unwrap();
        rows.iter().find(|r| r["repository"] == id).unwrap()
    };
    assert_eq!(of("github.com/acme/retired")["runs"], 0);
    assert_eq!(of("github.com/acme/shop")["runs"], 1);
    assert_eq!(overview["totals"]["runs"], 1);
}

#[test]
fn a_run_is_found_by_the_labels_and_the_session_it_was_judged_under() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let store = machine.p.path().join("sessions");
    let run = |harness_labels: Option<&str>, own: &[&str]| {
        let mut args = vec!["--rule", "money_is_exact"];
        args.extend(own);
        let mut command = shop.command(&args, json!({"money_is_exact": true}));
        command.env("LLMLINT_MOCK_HISTORY", &store);
        if let Some(labels) = harness_labels {
            command.env("ONEHARNESS_HISTORY_LABELS", labels);
        }
        recorded(command)
    };
    // What oneharness would refuse is no label, and leaves its neighbours alone.
    let ours = run(
        Some("pipeline=p1,bad,=x,two words=3,node=build"),
        &["--label", "turn=1"],
    );
    let theirs = run(Some("pipeline=p2,node=build"), &[]);
    let nobodys = run(None, &[]);

    assert_eq!(machine.runs(&["--label", "pipeline=p1"]), [ours.as_str()]);
    assert_eq!(
        machine.runs(&["--label", "pipeline=p1", "--label", "turn=1"]),
        [ours.as_str()]
    );
    assert_eq!(
        machine.runs(&["--label", "node=build"]),
        [theirs.as_str(), &ours]
    );
    assert!(machine.runs(&["--label", "pipeline=p3"]).is_empty());

    let document = machine.ask(&["history", "run", &ours]);
    assert_eq!(document["labels"], json!({"turn": "1"}));
    assert_eq!(
        document["harness_labels"],
        json!({"node": "build", "pipeline": "p1"})
    );
    let conversation = &document["conversations"][0];
    assert_eq!(conversation["state"], "recorded");
    let session = conversation["session"].as_str().unwrap();
    let record = conversation["history_ids"][0].as_str().unwrap();
    for by in [session, record] {
        assert_eq!(machine.runs(&["--session", by]), [ours.as_str()], "{by}");
    }
    // One whose records cannot be read is still known by where it is.
    let mut sealed = shop.command(&["--rule", "money_is_exact"], json!({}));
    sealed
        .env("LLMLINT_MOCK_HISTORY", &store)
        .env("LLMLINT_MOCK_HISTORY_SEALED", "1");
    let sealed = machine.ask(&["history", "run", &recorded(sealed)]);
    let conversation = &sealed["conversations"][0];
    assert_eq!(conversation["state"], "recorded");
    assert_eq!(conversation["history_ids"], json!([]));
    assert_eq!(conversation["project"], shop.path.to_str().unwrap());
    let file = format!("{}.jsonl", conversation["session"].as_str().unwrap());
    let kept_in = Path::new(conversation["history_dir"].as_str().unwrap());
    let mut projects = fs::read_dir(kept_in).unwrap();
    assert!(
        projects.any(|project| project.unwrap().path().join(&file).is_file()),
        "{conversation:#}"
    );

    let other = machine.ask(&["history", "run", &nobodys]);
    assert_ne!(other["conversations"][0]["session"], session);
}

#[test]
fn an_id_belongs_to_one_run_on_any_machine() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let elsewhere = machine.p.path().join("elsewhere");
    let elsewhere = elsewhere.to_str().unwrap();
    let verdicts = || json!({"money_is_exact": true});
    // Two histories, asked for at one moment; again until one second holds both.
    let (here, there) = (0..20)
        .map(|_| {
            thread::scope(|s| {
                let here = s.spawn(|| shop.lint(&["--rule", "money_is_exact"], verdicts()));
                let args = ["--rule", "money_is_exact", "--history-dir", elsewhere];
                let there = shop.lint(&args, verdicts());
                (here.join().unwrap(), there)
            })
        })
        .find(|(here, there)| here[..16] == there[..16])
        .expect("two runs end in one second");
    let random = |id: &str| id.rsplit('-').next().unwrap().to_string();
    assert_ne!(random(&here), random(&there));
    for id in [&here, &there] {
        let end = random(id);
        assert!(end.len() * 4 >= 80, "{id}");
        assert!(end.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
    }

    let local = json!([{
        "name": "local", "state": "ok", "reason": null, "retry_after_seconds": null,
        "missing_env": [], "last_reached": null, "more": false,
    }]);
    for question in [
        vec!["history", "overview"],
        vec!["history", "runs"],
        vec!["history", "rules"],
        vec!["history", "rule", "money_is_exact"],
    ] {
        assert_eq!(machine.ask(&question)["discovery"], local, "{question:?}");
    }
    let list = machine.ask(&["history", "runs"]);
    for row in list["rows"].as_array().unwrap() {
        assert_eq!(row["discovered_by"], "local");
    }
    let run = machine.ask(&["history", "run", &here]);
    assert_eq!(run["discovered_by"], "local");
}

#[test]
fn a_directory_is_a_history_of_its_own() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    shop.write("src/a.rs", "fn a() {}\nfn b() {}\n");
    let sessions = machine.p.path().join("sessions");
    let own = machine.p.path().join("own");
    let own = own.to_str().unwrap();
    let lint = |args: &[&str], rule: &str| {
        let args = [&["--diff", "--rule", rule], args].concat();
        let mut command = shop.command(&args, json!({}));
        command.env("LLMLINT_MOCK_HISTORY", &sessions);
        recorded(command)
    };
    let default_run = lint(&[], "money_is_exact");
    let own_run = lint(&["--history-dir", own], "docs_match");

    let in_own = |args: &[&str]| machine.ask(&[args, &["--dir", own]].concat());
    assert_eq!(
        ids(&in_own(&["history", "runs"])["rows"]),
        [own_run.as_str()]
    );
    assert_eq!(machine.runs(&[]), [default_run.as_str()]);
    assert_eq!(in_own(&["history", "overview"])["totals"]["runs"], 1);
    assert_eq!(
        in_own(&["history", "run", &own_run])["id"],
        own_run.as_str()
    );
    assert_eq!(in_own(&["history", "rule", "docs_match"])["total"], 1);
    assert_eq!(in_own(&["history", "usage"])["runs"], 1);
    let evaluated = |rules: Value| -> Vec<String> {
        let rows = rules["rows"].as_array().unwrap().iter();
        rows.filter(|r| !r["last_evaluated"].is_null())
            .map(|r| r["definition"]["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(evaluated(in_own(&["history", "rules"])), ["docs_match"]);
    assert_eq!(
        evaluated(machine.ask(&["history", "rules"])),
        ["money_is_exact"]
    );
    let patch = in_own(&["history", "diff", &own_run])["patch"].clone();
    assert!(patch.as_str().unwrap().contains("+fn b() {}"));
    let conversation = in_own(&["history", "conversation", &own_run, "0"]);
    assert_eq!(
        conversation["records"].as_array().unwrap().len(),
        1,
        "{conversation:#}"
    );
    for question in ["run", "diff"] {
        let elsewhere = machine.refusal(&["history", question, &own_run]);
        assert!(elsewhere.contains("no run with id"), "{elsewhere}");
    }
}

#[test]
fn a_history_a_newer_llmlint_changed_is_refused_and_left_alone() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let verdicts = json!({"money_is_exact": true});
    let id = shop.lint(&["--rule", "money_is_exact"], verdicts.clone());
    // What a later llmlint's first act on a directory it changes would be.
    let form = machine.history().join("store/form.json");
    let mut newer: Value = serde_json::from_str(&fs::read_to_string(&form).unwrap()).unwrap();
    newer["form"] = json!(newer["form"].as_u64().unwrap() + 1);
    newer["llmlint"] = json!("98.7.6");
    // One that says nothing readable is refused too, and stays as it was.
    fs::write(&form, "{ torn").unwrap();
    let said = machine.refusal(&["history", "runs"]);
    assert!(said.contains("does not say which llmlint wrote"), "{said}");
    machine.refusal(&["history", "prune", "--run", &id, "--yes"]);
    assert_eq!(fs::read_to_string(&form).unwrap(), "{ torn");
    fs::write(&form, newer.to_string()).unwrap();
    let contents = || -> Vec<(PathBuf, Vec<u8>)> {
        let files = tree(&machine.history()).into_iter();
        files
            .map(|(path, _)| (path.clone(), fs::read(path).unwrap()))
            .collect()
    };
    let before = contents();

    for question in [
        vec!["history"],
        vec!["history", &id],
        vec!["history", "runs"],
        vec!["history", "run", &id],
        vec!["history", "usage"],
        vec!["history", "prune", "--keep", "0", "--yes"],
    ] {
        let said = machine.refusal(&question);
        assert!(said.contains("98.7.6"), "{question:?}: {said}");
    }
    // A run is judged and reported as ever, and says why it was not kept.
    let mut lint = shop.command(&["--rule", "money_is_exact"], verdicts);
    let out = lint.args(["--format", "json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report.get("history_id").is_none(), "{report:#}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("98.7.6"));
    assert_eq!(contents(), before);
}

#[test]
fn a_conversation_names_the_model_that_answered() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let model = |observed: Option<&str>| {
        let args = ["--rule", "money_is_exact", "--model", "asked-model"];
        let mut command = shop.command(&args, json!({"money_is_exact": true}));
        if let Some(observed) = observed {
            command.env("LLMLINT_MOCK_OBSERVED_MODEL", observed);
        }
        let run = machine.ask(&["history", "run", &recorded(command)]);
        run["conversations"][0]["model"].clone()
    };
    assert_eq!(model(Some("answering-model")), "answering-model");
    assert_eq!(model(None), "asked-model");
}

#[test]
fn a_change_names_the_commits_it_is_between() {
    let machine = Machine::new();
    let shop = two_repositories(&machine);
    let first = git_out(&shop.path, &["rev-parse", "HEAD"]);
    git(&shop.path, &["checkout", "-q", "-b", "work"]);
    shop.write("src/a.rs", "fn b() {}\n");
    let second = shop.commit();
    shop.write("src/a.rs", "fn c() {}\n");
    let third = shop.commit();
    git(&shop.path, &["checkout", "-q", "main"]);
    shop.write("other.txt", "main moved on\n");
    let moved = shop.commit();
    git(&shop.path, &["checkout", "-q", "work"]);

    let between = |base: &str| {
        let args = ["--diff", "--diff-base", base, "--rule", "money_is_exact"];
        let id = shop.lint(&args, json!({"money_is_exact": true}));
        let run = machine.ask(&["history", "run", &id]);
        (run["diff"]["base"].clone(), run["diff"]["head"].clone())
    };
    let commits = |base: &str, head: &str| (json!(base), json!(head));
    assert_eq!(
        between(&format!("{first}..{second}")),
        commits(&first, &second)
    );
    assert_eq!(between(&format!("{second}..")), commits(&second, &third));
    // From where the two parted, not from where main is now.
    assert_eq!(between("main...work"), commits(&first, &third));
    assert_eq!(between("main..."), commits(&first, &third));
    assert_eq!(between("main"), commits(&first, &third));
    assert_ne!(moved, first);
    // An uncommitted line in a judged file: the working tree is what was judged.
    shop.write("src/a.rs", "fn c() {}\nfn d() {}\n");
    assert_eq!(between("main"), (json!(first), Value::Null));
}

#[test]
fn a_rules_files_are_recorded_as_they_select() {
    let machine = Machine::new();
    let shop = machine.repository(
        "shop",
        "https://github.com/acme/shop",
        &[
            (
                "llmlint.yml",
                "version: 1\nfiles:\n  include: [\"src/**\"]\n  exclude: [\"**/generated/**\"]\nrules:\n  \
                 - { name: inherits, description: \"true when ok; false otherwise.\" }\n",
            ),
            (
                "api/llmlint.yml",
                "version: 1\nfiles:\n  include: [\"*.rs\"]\nrules:\n  \
                 - name: scoped\n    description: \"true when ok; false otherwise.\"\n    \
                 files:\n      include: [\"routes/**\"]\n      exclude: [\"routes/old/**\"]\n",
            ),
            ("src/a.rs", "fn a() {}\n"),
            ("api/routes/a.rs", "fn a() {}\n"),
        ],
    );
    let id = shop.lint(
        &["--exclude", "vendor/**"],
        json!({"inherits": true, "scoped": true}),
    );
    let run = machine.ask(&["history", "run", &id]);
    let rules = run["rule_set"]["rules"].as_array().unwrap();
    let files = |name: &str| {
        let rule = rules.iter().find(|rule| rule["name"] == name).unwrap();
        rule["files"].clone()
    };
    assert_eq!(
        files("inherits"),
        json!({"include": ["src/**"], "exclude": ["**/generated/**", "vendor/**"]})
    );
    assert_eq!(
        files("scoped"),
        json!({
            "include": ["api/routes/**"],
            "exclude": ["api/routes/old/**", "**/generated/**", "vendor/**"],
        })
    );
}
