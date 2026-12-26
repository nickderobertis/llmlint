//! A rule's own `files` narrows the filters it inherits field by field (issue
//! #291): a rule or `override` setting only `exclude` keeps the include it would
//! inherit (its config's, or the plugin rule's), one setting only `include` keeps
//! the inherited exclude, and a config's (or the session's) `files.exclude` still
//! wins over any include. Each journey drives the real binary's `lint` against
//! the mock harness, reading the target files of every judge prompt it recorded,
//! and holds `llmlint rules --files` to the same set.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); it only records the prompts the real `lint` sends so the files each rule judged can be read back, and every journey drives the real freshly built llmlint binary over real files

use std::collections::BTreeSet;

use llmlint::domain::rule_listing::RulesDocument;

use super::*;

/// The files `lint`, run from `dir` with only `rule` selected, sent the harness:
/// every `- <path>` line of each recorded prompt's "Target files" section.
/// `named` are positional `FILES`; empty runs file discovery.
fn judged(p: &Project, dir: &Path, rule: &str, named: &[&str]) -> BTreeSet<String> {
    let log = TempDir::new().unwrap();
    let out = p
        .lint()
        .current_dir(dir)
        .args(["--rule", rule, "--max-parallel", "1"])
        .args(named)
        .env("LLMLINT_MOCK_PROMPTLOG", log.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "lint --rule {rule} {named:?} failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut files = BTreeSet::new();
    for entry in fs::read_dir(log.path()).unwrap() {
        let record: Value =
            serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap();
        let system = record["system"].as_str().unwrap();
        let targets = system
            .split("## Target files")
            .nth(1)
            .and_then(|s| s.split("## Rules to evaluate").next())
            .expect("a prompt lists its target files");
        files.extend(
            targets
                .lines()
                .filter_map(|l| l.strip_prefix("- "))
                .map(|f| f.trim().to_string()),
        );
    }
    files
}

/// The paths `llmlint rules --files <paths>`, run from `dir`, lists `rule` for.
fn listed(p: &Project, dir: &Path, rule: &str, paths: &[&str]) -> BTreeSet<String> {
    let out = p
        .bare()
        .current_dir(dir)
        .args(["rules", "--format", "json", "--files"])
        .args(paths)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rules --files {paths:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let doc: RulesDocument = serde_json::from_slice(&out.stdout).unwrap();
    doc.rules
        .into_iter()
        .find(|r| r.name.0 == rule)
        .map(|r| r.paths.into_iter().collect())
        .unwrap_or_default()
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn write_all(p: &Project, paths: &[&str]) {
    for f in paths {
        p.write(f, "fn x() {}\n");
    }
}

/// Hold `lint` (discovering files, then naming `paths`) and `rules --files
/// <paths>` to `expected` for `rule`, run from `dir`. `paths` is every file of
/// the fixture, so discovery and naming must agree.
fn assert_rule_judges(p: &Project, dir: &Path, rule: &str, paths: &[&str], expected: &[&str]) {
    let expected = set(expected);
    assert_eq!(
        judged(p, dir, rule, &[]),
        expected,
        "{rule}: discovered files"
    );
    assert_eq!(
        judged(p, dir, rule, paths),
        expected,
        "{rule}: named files {paths:?}"
    );
    assert_eq!(
        listed(p, dir, rule, paths),
        expected,
        "{rule}: rules --files {paths:?}"
    );
}

const APP_FILES: [&str; 5] = [
    "llmlint.yml",
    "app/a.rs",
    "app/skip.rs",
    "app/gen.rs",
    "other/b.rs",
];

#[test]
fn an_exclude_only_rule_keeps_its_configs_include() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"app/**\"]\n  exclude: [\"**/gen.rs\"]\nrules:\n  \
             - {{ name: narrowed, description: \"{RULE}\", \
                  files: {{ exclude: [\"**/skip.rs\"] }} }}\n"
        ),
    );
    write_all(&p, &APP_FILES[1..]);
    assert_rule_judges(&p, p.path(), "narrowed", &APP_FILES, &["app/a.rs"]);
    // Named alone, a file inside the include and one outside it, neither excluded.
    let pair = ["app/a.rs", "other/b.rs"];
    assert_eq!(judged(&p, p.path(), "narrowed", &pair), set(&["app/a.rs"]));
    assert_eq!(listed(&p, p.path(), "narrowed", &pair), set(&["app/a.rs"]));
}

#[test]
fn an_exclude_only_rule_in_a_nested_config_keeps_its_folders_include() {
    // The nested config's include names a subdirectory of its own folder; its
    // exclude-only rule judges only under that subdirectory, from the root and
    // from inside the folder.
    let p = Project::new();
    p.write("llmlint.yml", "version: 1\n");
    p.write(
        "pkg/llmlint.yml",
        &format!(
            "files:\n  include: [\"app/**\"]\n  exclude: [\"**/gen.rs\"]\nrules:\n  \
             - {{ name: nested_narrowed, description: \"{RULE}\", \
                  files: {{ exclude: [\"**/skip.rs\"] }} }}\n"
        ),
    );
    let files = [
        "pkg/app/a.rs",
        "pkg/app/skip.rs",
        "pkg/app/gen.rs",
        "pkg/other/b.rs",
    ];
    write_all(&p, &files);
    assert_rule_judges(&p, p.path(), "nested_narrowed", &files, &["pkg/app/a.rs"]);

    let pkg = p.path().join("pkg");
    let inner = ["app/a.rs", "app/skip.rs", "app/gen.rs", "other/b.rs"];
    assert_rule_judges(&p, &pkg, "nested_narrowed", &inner, &["app/a.rs"]);

    let pair = ["pkg/app/a.rs", "pkg/other/b.rs"];
    let inside = set(&["pkg/app/a.rs"]);
    assert_eq!(judged(&p, p.path(), "nested_narrowed", &pair), inside);
    assert_eq!(listed(&p, p.path(), "nested_narrowed", &pair), inside);
}

#[test]
fn an_exclude_only_rule_without_a_config_include_judges_every_file_it_leaves() {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  exclude: [\"**/gen.rs\"]\nrules:\n  \
             - {{ name: everywhere_but, description: \"{RULE}\", \
                  files: {{ exclude: [\"**/skip.rs\"] }} }}\n"
        ),
    );
    write_all(&p, &APP_FILES[1..]);
    assert_rule_judges(
        &p,
        p.path(),
        "everywhere_but",
        &APP_FILES,
        &["llmlint.yml", "app/a.rs", "other/b.rs"],
    );
}

/// A root config extending a local plugin whose rule `shared` includes `src/**`
/// and excludes `src/gen/**`, overriding its `files` with `files_yaml`.
fn plugin_fixture(files_yaml: &str) -> (Project, [&'static str; 7]) {
    let p = Project::new();
    p.write(
        "team.yml",
        &format!(
            "rules:\n  - {{ name: shared, description: \"{RULE}\", \
             files: {{ include: [\"src/**\"], exclude: [\"src/gen/**\"] }} }}\n"
        ),
    );
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nplugins:\n  - ./team.yml\nrules:\n  \
             - {{ name: shared, override: true, files: {files_yaml} }}\n"
        ),
    );
    let files = [
        "llmlint.yml",
        "team.yml",
        "src/a.rs",
        "src/skip.rs",
        "src/gen/g.rs",
        "lib/l.rs",
        "lib/skip.rs",
    ];
    write_all(&p, &files[2..]);
    (p, files)
}

#[test]
fn an_exclude_only_override_keeps_the_plugin_rules_include() {
    // The override's exclude replaces the plugin's, so `src/gen/g.rs` is judged.
    let (p, files) = plugin_fixture("{ exclude: [\"**/skip.rs\"] }");
    assert_rule_judges(
        &p,
        p.path(),
        "shared",
        &files,
        &["src/a.rs", "src/gen/g.rs"],
    );
}

#[test]
fn an_include_only_override_keeps_the_plugin_rules_exclude() {
    let (p, files) = plugin_fixture("{ include: [\"**/*.rs\"] }");
    assert_rule_judges(
        &p,
        p.path(),
        "shared",
        &files,
        &["src/a.rs", "src/skip.rs", "lib/l.rs", "lib/skip.rs"],
    );
}

#[test]
fn an_override_setting_both_judges_exactly_its_own_pair() {
    let (p, files) = plugin_fixture("{ include: [\"lib/**\"], exclude: [\"**/skip.rs\"] }");
    assert_rule_judges(&p, p.path(), "shared", &files, &["lib/l.rs"]);
}

#[test]
fn each_half_of_files_comes_from_the_nearest_override_that_sets_it() {
    // Two override layers over one plugin rule: the middle plugin sets both
    // halves, the root only `exclude`, so the root's exclude and the middle's
    // include resolve together.
    let (p, files) = plugin_fixture("{ exclude: [\"**/skip.rs\"] }");
    p.write(
        "mid.yml",
        "plugins:\n  - ./team.yml\nrules:\n  \
         - { name: shared, override: true, \
             files: { include: [\"lib/**\", \"src/**\"], exclude: [\"lib/**\"] } }\n",
    );
    p.write(
        "llmlint.yml",
        "version: 1\nplugins:\n  - ./mid.yml\nrules:\n  \
         - { name: shared, override: true, files: { exclude: [\"**/skip.rs\"] } }\n",
    );
    let mut paths = files.to_vec();
    paths.push("mid.yml");
    assert_rule_judges(
        &p,
        p.path(),
        "shared",
        &paths,
        &["src/a.rs", "src/gen/g.rs", "lib/l.rs"],
    );
}

#[test]
fn an_override_with_an_empty_files_block_keeps_what_it_inherits() {
    // `files: {}` sets neither half: the plugin rule keeps its own pair, and a
    // plugin rule with no `files` keeps judging within its config's include
    // rather than every file.
    let p = Project::new();
    p.write(
        "team.yml",
        &format!(
            "rules:\n  - {{ name: shared, description: \"{RULE}\", \
             files: {{ include: [\"src/**\"], exclude: [\"src/gen/**\"] }} }}\n  \
             - {{ name: unscoped, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "llmlint.yml",
        "version: 1\nfiles:\n  include: [\"src/**\"]\nplugins:\n  - ./team.yml\nrules:\n  \
         - { name: shared, override: true, files: {} }\n  \
         - { name: unscoped, override: true, files: {} }\n",
    );
    let files = [
        "llmlint.yml",
        "team.yml",
        "src/a.rs",
        "src/gen/g.rs",
        "lib/l.rs",
    ];
    write_all(&p, &files[2..]);
    assert_rule_judges(&p, p.path(), "shared", &files, &["src/a.rs"]);
    assert_rule_judges(
        &p,
        p.path(),
        "unscoped",
        &files,
        &["src/a.rs", "src/gen/g.rs"],
    );
}

#[test]
fn a_set_or_inherited_include_cannot_bring_back_a_config_excluded_path() {
    // Issue #128 holds under field-by-field inheritance: neither a rule's own
    // include nor the plugin include an exclude-only override inherits brings
    // back a path the top-level `files.exclude` denies, discovered or named.
    let p = Project::new();
    p.write(
        "team.yml",
        &format!(
            "rules:\n  - {{ name: inherited, description: \"{RULE}\", \
             files: {{ include: [\"src/**\"] }} }}\n"
        ),
    );
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  exclude: [\"src/fixtures/**\"]\nplugins:\n  - ./team.yml\n\
             rules:\n  \
             - {{ name: inherited, override: true, files: {{ exclude: [\"**/skip.rs\"] }} }}\n  \
             - {{ name: own_include, description: \"{RULE}\", \
                  files: {{ include: [\"src/**\"] }} }}\n  \
             - {{ name: override_include, description: \"{RULE}\", \
                  files: {{ include: [\"lib/**\"] }} }}\n  \
             - {{ name: override_include, override: true, \
                  files: {{ include: [\"src/**\"] }} }}\n"
        ),
    );
    let files = [
        "llmlint.yml",
        "team.yml",
        "src/a.rs",
        "src/skip.rs",
        "src/fixtures/f.rs",
    ];
    write_all(&p, &files[2..]);
    assert_rule_judges(&p, p.path(), "inherited", &files, &["src/a.rs"]);
    assert_rule_judges(
        &p,
        p.path(),
        "own_include",
        &files,
        &["src/a.rs", "src/skip.rs"],
    );
    assert_rule_judges(
        &p,
        p.path(),
        "override_include",
        &files,
        &["src/a.rs", "src/skip.rs"],
    );
}

/// `file_globs.json` says what a glob covers. Whatever else matches a rule's globs, such as
/// `@llmlint/ui`, is held to the same file, so it cannot drift from the real binary.
#[test]
fn the_published_glob_examples_are_what_a_rule_covers() {
    let examples: Vec<Value> = serde_json::from_str(include_str!("file_globs.json")).unwrap();
    assert!(!examples.is_empty());
    for example in &examples {
        let glob = example["glob"].as_str().unwrap();
        let paths = |name: &str| -> Vec<&str> {
            example[name]
                .as_array()
                .unwrap()
                .iter()
                .map(|path| path.as_str().unwrap())
                .collect()
        };
        let (covers, leaves) = (paths("covers"), paths("leaves"));
        let p = Project::new();
        p.write(
            "llmlint.yml",
            &format!(
                "rules:\n  - name: covered\n    description: d\n    files:\n      include: [{glob:?}]\n"
            ),
        );
        let named: Vec<&str> = covers.iter().chain(&leaves).copied().collect();
        assert_eq!(
            listed(&p, p.path(), "covered", &named),
            covers.iter().map(|path| path.to_string()).collect(),
            "{glob}"
        );
    }
}
