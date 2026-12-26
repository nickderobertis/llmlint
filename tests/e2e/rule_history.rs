//! One rule's history across repositories: which evaluations are one rule's, what
//! change and wording each judged, and what a person is shown of it.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness doubles the oneharness subprocess, the suite's one external boundary (AGENTS.md); every journey runs the real llmlint over real repositories, and fetches rule sets over real HTTP from a host on this machine

use serde_json::json;

use super::history_support::*;
use super::*;

const SHARED: &str = "/acme/shared-rules/raw/v1/rules/shared.yml";

fn shared_rules(errors_say: &str) -> String {
    format!(
        "version: 1.2\nrules:\n  - name: docs_match\n    description: \"{RULE}\"\n  \
         - name: errors_say\n    description: \"{errors_say}\"\n"
    )
}

fn consumer(plugin: &str, own: &str) -> String {
    format!(
        "version: 1\nplugins: [\"{plugin}\"]\nfiles:\n  include: [\"src/**\"]\nrules: [{own}]\n"
    )
}

/// The one evaluation of `rule` in `repository`.
fn evaluation<'a>(rule: &'a Value, repository: &str) -> &'a Value {
    let of: Vec<&Value> = rule["evaluations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["repository"] == repository)
        .collect();
    assert_eq!(of.len(), 1, "{repository}: {rule:#}");
    of[0]
}

#[test]
fn a_shared_rule_has_one_history_and_a_namesake_has_its_own() {
    let host = CodeHost::start();
    host.put(SHARED, &shared_rules(RULE));
    let machine = Machine::new();
    let plugin = consumer(&host.url(SHARED), "");
    let own = format!(
        "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
         - {{ name: errors_say, description: \"Its own rule. {RULE}\" }}\n"
    );
    let files = |config| [("llmlint.yml", config), ("src/a.rs", "fn a() {}\n")];
    let shop = machine.repository("shop", "git@github.com:acme/shop.git", &files(&plugin));
    let billing = machine.repository(
        "billing",
        "https://github.com/acme/billing",
        &files(&plugin),
    );
    let docs = machine.repository("docs", "https://github.com/acme/docs.git", &files(&own));

    // Uncommitted work in one, a committed branch in the next.
    let shop_base = git_out(&shop.path, &["rev-parse", "HEAD"]);
    shop.write("src/a.rs", "fn a() {}\nfn uncommitted() {}\n");
    let shop_patch = raw_diff(&shop.path, "HEAD");
    let failing = json!({
        "docs_match": true,
        "errors_say": {
            "holds": false,
            "rationale": "The message gives no next step.",
            "violations": [{"file": "src/a.rs", "line": 2, "message": "Say what to do."}],
        },
    });
    let shop_run = shop.lint(&["--diff"], failing);

    let billing_base = git_out(&billing.path, &["rev-parse", "HEAD"]);
    git(&billing.path, &["checkout", "-q", "-b", "work"]);
    billing.write("src/a.rs", "fn b() {}\n");
    let billing_head = billing.commit();
    let billing_patch = raw_diff(&billing.path, &billing_base);
    let billing_run = billing.lint(
        &["--diff", "--diff-base", "main"],
        json!({"docs_match": true, "errors_say": true}),
    );
    let docs_run = docs.lint(&[], json!({"errors_say": true}));

    let shared_id = format!(
        "{}/acme/shared-rules/rules/shared.yml#errors_say",
        host.authority
    );
    let rule = machine.ask(&["history", "rule", &shared_id]);
    assert_eq!(rule["total"], 2, "{rule:#}");
    assert_eq!(rule["counts"]["pass"], 1);
    assert_eq!(rule["counts"]["fail"], 1);

    let failed = evaluation(&rule, "github.com/acme/shop");
    assert_eq!(failed["run"], shop_run.as_str());
    assert_eq!(failed["outcome"], "fail");
    assert_eq!(failed["rationale"], "The message gives no next step.");
    assert_eq!(
        failed["violations"],
        json!([{"file": "src/a.rs", "line": 2, "end_line": null, "message": "Say what to do."}])
    );
    assert_eq!(failed["diff"]["base"], shop_base.as_str());
    assert_eq!(
        failed["diff"]["head"],
        Value::Null,
        "the working tree was judged"
    );
    assert_eq!(
        failed["diff"]["files"],
        json!([{"path": "src/a.rs", "added": 1, "removed": 0}])
    );
    let passed = evaluation(&rule, "github.com/acme/billing");
    assert_eq!(passed["outcome"], "pass");
    assert_eq!(passed["diff"]["base"], billing_base.as_str());
    assert_eq!(passed["diff"]["head"], billing_head.as_str());
    assert_eq!(
        passed["diff"]["files"],
        json!([{"path": "src/a.rs", "added": 1, "removed": 1}])
    );
    for (run, patch) in [(shop_run, shop_patch), (billing_run, billing_patch)] {
        let diff = machine.ask(&["history", "diff", &run]);
        assert_eq!(diff["patch"], patch.as_str());
        assert_eq!(diff["unavailable"], Value::Null);
    }

    // From a row a person reads, to its run, to the conversation behind it.
    let text = machine.text(&["history", "rule", &shared_id]);
    let row = text.lines().find(|l| l.contains("  failed  ")).unwrap();
    let from_row = failed["run"].as_str().unwrap();
    assert!(row.contains(from_row), "{text}");
    let run = machine.text(&["history", "run", from_row]);
    assert!(run.contains("The message gives no next step."), "{run}");
    assert!(run.contains("conversation 0"), "{run}");

    let namesake = machine.ask(&[
        "history",
        "rule",
        "github.com/acme/docs/llmlint.yml#errors_say",
    ]);
    assert_eq!(namesake["total"], 1);
    let judged = evaluation(&namesake, "github.com/acme/docs");
    assert_eq!(judged["run"], docs_run.as_str());
    assert_eq!(judged["diff"], Value::Null, "whole files were judged");

    // A name two rules have is answered with the ids to choose from.
    let choose = machine.refusal(&["history", "rule", "errors_say"]);
    assert!(choose.contains(&shared_id), "{choose}");
    assert!(
        choose.contains("github.com/acme/docs/llmlint.yml#errors_say"),
        "{choose}"
    );
    // One rule has the other name, and no rule a third.
    let by_name = machine.ask(&["history", "rule", "docs_match"]);
    assert_eq!(by_name["definition"]["name"], "docs_match");
    assert!(machine
        .refusal(&["history", "rule", "nothing"])
        .contains("nothing"));

    let rules = machine.ask(&["history", "rules"]);
    assert_eq!(rules["total"], 3, "{rules:#}");
}

/// The diff of the working tree as llmlint asks git for it, unaltered.
fn raw_diff(directory: &Path, base: &str) -> String {
    let out = git_command("git", directory)
        .args(["diff", "--no-color", "--no-renames", base, "--", "src/a.rs"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn every_address_a_host_serves_a_file_at_is_the_file_in_its_checkout() {
    let host = CodeHost::start();
    let machine = Machine::new();
    let source_and_ref = |directory: &Path| {
        let mut command = machine.llmlint(directory);
        let out = command
            .args(["rules", "--all", "--format", "json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let set: Value = serde_json::from_slice(&out.stdout).unwrap();
        let source = &set["rules"][0]["source"];
        (source["id"].clone(), source["ref"].clone())
    };
    let forms = [
        ("acme/rules", "raw/v1", "v1"),
        ("acme/rules", "raw/refs/heads/main", "main"),
        ("acme/rules", "raw/refs/tags/v1", "v1"),
        ("acme/rules", "raw/branch/main", "main"),
        ("acme/rules", "raw/tag/v1", "v1"),
        ("acme/rules", "raw/commit/0123abc", "0123abc"),
        ("acme/team/rules", "-/raw/v1", "v1"),
    ];
    for (n, (repository, at, revision)) in forms.iter().enumerate() {
        let address = format!("/{repository}/{at}/rules/shared.yml");
        host.put(&address, &shared_rules(RULE));
        let checkout = machine.repository(
            &format!("checkout-{n}"),
            &host.url(&format!("/{repository}.git")),
            &[
                ("rules/shared.yml", &shared_rules(RULE)),
                ("llmlint.yml", &consumer("rules/shared.yml", "")),
            ],
        );
        let user = machine.repository(
            &format!("user-{n}"),
            "https://github.com/acme/user",
            &[("llmlint.yml", &consumer(&host.url(&address), ""))],
        );
        let (by_address, named) = source_and_ref(&user.path);
        assert_eq!(by_address, source_and_ref(&checkout.path).0, "{address}");
        assert_eq!(named, *revision, "{address}");
    }
}

#[test]
fn every_evaluation_names_the_wording_it_was_judged_by() {
    let host = CodeHost::start();
    let next = "/acme/shared-rules/raw/v2/rules/shared.yml";
    let newer = "An error says what to do next: true when it does; false otherwise.";
    host.put(SHARED, &shared_rules(RULE));
    host.put(next, &shared_rules(newer));
    let machine = Machine::new();
    let source = [("src/a.rs", "fn a() {}\n")];
    let old_user = machine.repository("old", "https://github.com/acme/old", &source);
    old_user.write("llmlint.yml", &consumer(&host.url(SHARED), ""));
    let new_user = machine.repository("new", "https://github.com/acme/new", &source);
    new_user.write("llmlint.yml", &consumer(&host.url(next), ""));
    // The rule set's own repository reads the same file from its checkout, by a
    // remote that spells the host with a credential.
    let own = machine.repository(
        "shared-rules",
        &format!("http://bot:s3cret@{}/acme/shared-rules.git", host.authority),
        &[
            ("rules/shared.yml", &shared_rules(newer)),
            ("llmlint.yml", &consumer("rules/shared.yml", "")),
            ("src/a.rs", "fn a() {}\n"),
        ],
    );

    let pass = json!({"docs_match": true, "errors_say": true});
    let mut expected = Vec::new();
    for (checkout, wording) in [
        (&old_user, RULE),
        (&new_user, newer),
        (&old_user, RULE),
        (&own, newer),
        (&old_user, RULE),
    ] {
        expected.push((checkout.lint(&[], pass.clone()), wording));
    }

    let rule = machine.ask(&["history", "rule", "errors_say"]);
    let versions = rule["versions"].as_array().unwrap();
    let texts: Vec<&str> = versions
        .iter()
        .map(|v| v["description"].as_str().unwrap())
        .collect();
    assert_eq!(texts, [newer, RULE], "newest wording first: {rule:#}");
    let digest = |text: &str| {
        let version = versions.iter().find(|v| v["description"] == text);
        version.unwrap()["digest"].clone()
    };
    for (run, wording) in &expected {
        let evaluations = rule["evaluations"].as_array().unwrap();
        let judged = evaluations.iter().find(|e| e["run"] == run.as_str());
        assert_eq!(
            judged.unwrap()["definition_digest"],
            digest(wording),
            "{run}"
        );
    }

    // For a person, each row names its wording as the list below names it.
    let text = machine.text(&["history", "rule", "errors_say"]);
    let named = |wording: &str| {
        let line = text
            .lines()
            .find(|l| l.starts_with("  ") && l.ends_with(wording));
        let line = line.unwrap_or_else(|| panic!("no wording {wording:?} in:\n{text}"));
        line.trim_end_matches(wording).trim().to_string()
    };
    assert_ne!(named(RULE), named(newer));
    let rows: Vec<&str> = text.lines().filter(|l| l.contains("  passed  ")).collect();
    assert_eq!(rows.len(), expected.len(), "{text}");
    for (row, (_, wording)) in rows.iter().zip(expected.iter().rev()) {
        let cells = row.split("  passed  ").nth(1).unwrap().trim_start();
        assert!(
            cells.starts_with(&format!("{}  ", named(wording))),
            "{row}\n{text}"
        );
    }
    assert!(named(RULE).starts_with("20"), "named by its date: {text}");
}

#[test]
fn a_busy_rule_says_how_much_of_it_is_shown() {
    let machine = Machine::new();
    let shop = machine.repository(
        "shop",
        "https://github.com/acme/shop",
        &[
            (
                "llmlint.yml",
                &format!(
                    "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
                     - name: errors_say\n    description: \"{RULE}\"\n    relevance: \"It has an error.\"\n"
                ),
            ),
            ("src/a.rs", "fn a() {}\n"),
        ],
    );
    let of = |verdict: Value| shop.lint(&[], json!({"errors_say": verdict}));
    for _ in 0..5 {
        of(json!(true));
    }
    of(json!(false));
    of(json!({"relevant": false}));
    of(json!(false));

    let show = |columns: &str| {
        let mut command = machine.llmlint(&shop.path);
        command.env("COLUMNS", columns);
        let out = command.args(["history", "rule", "errors_say"]).output();
        String::from_utf8(out.unwrap().stdout).unwrap()
    };
    let narrow = show("6");
    assert!(narrow.contains("\n...FoF\n"), "{narrow}");
    assert!(narrow.contains("(latest 6 of 8 shown)"), "{narrow}");
    // Without one set, the terminal's own.
    #[cfg(target_os = "linux")]
    {
        let ask = machine.llmlint(&shop.path);
        let mut terminal = Command::new("script");
        terminal.current_dir(&shop.path).env_remove("COLUMNS");
        for (name, value) in ask.get_envs() {
            match value {
                Some(value) => terminal.env(name, value),
                None => terminal.env_remove(name),
            };
        }
        let asked = format!(
            "stty rows 24 cols 7; '{}' history rule errors_say",
            ask.get_program().display()
        );
        let out = terminal
            .args(["-qc", &asked, "/dev/null"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("(latest 7 of 8 shown)"), "{text}");
    }
    // A width that is none is passed over.
    for no_width in ["0", "wide", ""] {
        assert!(show(no_width).contains("(all 8 shown)"), "{no_width:?}");
    }
    let wide = show("80");
    assert!(wide.contains("\n.....FoF\n"), "{wide}");
    assert!(wide.contains("(all 8 shown)"), "{wide}");
    // Failed is out of those passed and failed: 7 of the 8 evaluations.
    assert!(
        wide.contains("2 of 7 failed. 8 evaluations in the last 90 days"),
        "{wide}"
    );
    assert!(
        wide.contains("5 passed, 2 failed, 1 not relevant"),
        "{wide}"
    );
}
