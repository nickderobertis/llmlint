//! What a template's booleans and nones say in the prompt the judge is given: `true`,
//! `false` and `none`, though minijinja itself writes `True`, `False` and `None`.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); the prompt a judge receives can only be read at that seam, and the journeys drive the real llmlint binary over real projects

use super::*;

const RULES: &str = "\
rules:
  - { name: one, description: \"true when ok; false otherwise.\", rationale: true }
  - { name: two, description: \"true when b is ok; false otherwise.\", rationale: false, files: { include: [\"src/b.rs\"] } }
";

/// A run over two files by two rules, and the file its judge's prompt goes to.
fn lint(template: Option<&str>) -> (Project, Command, PathBuf) {
    let p = Project::new();
    let template = template.map_or(String::new(), |template| {
        format!("prompt_template: {}\n", serde_json::json!(template))
    });
    p.write(
        "llmlint.yml",
        &format!("version: 1\nfiles:\n  include: [\"src/**\"]\n{template}{RULES}"),
    );
    p.write("src/a.rs", "fn a() {}\n");
    p.write("src/b.rs", "fn b() {}\n");
    let dump = p.path().join("system.txt");
    let verdicts = p.write_verdicts(r#"{"one": true, "two": true}"#);
    let mut command = p.lint();
    command
        .args(["--max-parallel", "1"])
        .env("LLMLINT_MOCK_VERDICTS", verdicts)
        .env("LLMLINT_MOCK_DUMP", &dump);
    (p, command, dump)
}

#[test]
fn a_custom_template_writes_its_words_in_lowercase() {
    let written = [
        (
            "{{ rationales }} {{ relevance }} {{ none }}",
            "true false none",
        ),
        (
            "{{ [rationales, [false], none, 'x', 1.0] }}",
            r#"[true, [false], none, "x", 1.0]"#,
        ),
        (
            "{{ {'on': rationales, 'off': {'deep': [false]}, 'no': none} }}",
            r#"{"no": none, "off": {"deep": [false]}, "on": true}"#,
        ),
        (
            "{{ 'on=' ~ rationales|string }} {{ none|string }} {{ [false]|string }} {{ {'a': none}|string }}",
            r#"on=true none [false] {"a": none}"#,
        ),
        (
            "{{ [rationales, none, [false], 'x']|join(', ') }} {{ [1, 2]|join(relevance) }}",
            "true, none, [false], x 1false2",
        ),
        (
            "{{ [rationales, none, 'x']|join }}",
            "truenonex",
        ),
        // Of unknown length, it is named rather than listed, and is all there afterwards.
        (
            "{% set some = [rationales]|chain(range(2)) %}{{ some }} {{ some|join(' ') }}",
            "<iterator> true 0 1",
        ),
        (
            "{% autoescape 'html' %}{{ relevance }} {{ ['<b>', none] }} {{ '<b>' }} {{ '<b>'|safe }} {{ [rationales, '<i>', '<i>'|safe]|join('<br>'|safe) }}{% endautoescape %}",
            "false [&quot;&lt;b&gt;&quot;, none] &lt;b&gt; <b> true<br>&lt;i&gt;<br><i>",
        ),
        (
            "{{ rationales|tojson }} {{ [relevance, none]|tojson }} {{ {'a': none}|tojson }}",
            r#"true [false,null] {"a":null}"#,
        ),
        (
            "{% autoescape 'json' %}{{ [rationales, none] }}{% endautoescape %}",
            "[true,null]",
        ),
        (
            "{% for rule in rules %}{{ rule.rationale }} {{ loop }}; {% endfor %}",
            "true <loop 0/2>; false <loop 1/2>; ",
        ),
        (
            "{{ rules[1] }}",
            r#"{"description": "true when b is ok; false otherwise.", "files": ["src/b.rs"], "name": "two", "rationale": false, "require_line_attribution": false, "scope_files": ["src/b.rs"], "scope_mode": "include"}"#,
        ),
    ];
    let (templates, expected): (Vec<_>, Vec<_>) = written.into_iter().unzip();
    let (_p, mut command, dump) = lint(Some(&templates.join("\n")));
    command.assert().success();
    let prompt = fs::read_to_string(dump).unwrap();
    assert_eq!(prompt.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn what_join_cannot_join_is_refused_before_any_judge() {
    let (_p, mut command, dump) = lint(Some("{{ rationales|join(', ') }}"));
    command
        .assert()
        .code(2)
        .stdout(predicate::str::contains("cannot join value of type bool"));
    assert!(!dump.exists());
}

#[test]
fn the_built_in_template_tells_each_rule_its_files_and_its_scope() {
    let (_p, mut command, dump) = lint(None);
    command.assert().success();
    let prompt = fs::read_to_string(dump).unwrap();
    for told in [
        "- src/a.rs\n- src/b.rs\n",
        "### one\n\ntrue when ok; false otherwise.\nScope: all target files\n",
        "### two\n\ntrue when b is ok; false otherwise.\nScope: src/b.rs\n",
    ] {
        assert!(prompt.contains(told), "{told:?} is not in:\n{prompt}");
    }
}
