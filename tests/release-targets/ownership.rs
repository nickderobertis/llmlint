//! The line between the two tools: llmlint holds nothing about testing rules.
//!
//! `llmlint-test-names.toml` lists what belongs to llmlint-test. [`findings`]
//! looks for each entry in its own place in everything llmlint gives a user:
//! the built binary's help and documents, its settings schema, the crate it
//! packs and what that depends on, its SDKs as written and as packed, and its README. The one test over
//! the real tree finds nothing; the others plant a name of each kind in what was
//! really read, and require the finding to say which and where.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use fancy_regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};

/// `llmlint-test-names.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Names {
    commands: BTreeSet<String>,
    flags: BTreeSet<String>,
    settings: BTreeSet<String>,
    documents: BTreeSet<String>,
    fields: BTreeSet<String>,
    types: BTreeSet<String>,
    functions: BTreeSet<String>,
    packages: BTreeSet<String>,
    readme: Vec<String>,
}

/// What llmlint gives a user, as read from the tree and the built binary.
#[derive(Clone)]
struct Llmlint {
    /// Each command's `--help`, by the command as typed.
    help: BTreeMap<String, String>,
    settings: Value,
    bundle: Value,
    /// Every file the crate packs, by path.
    packed: BTreeMap<String, String>,
    dependencies: BTreeSet<String>,
    /// Every file under `sdks/`, and every one its npm package and its wheel hold as
    /// they are built to be published, by path.
    sdks: BTreeMap<String, String>,
    readme: String,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    String::from_utf8_lossy(&bytes).into_owned()
}

fn names() -> Names {
    toml::from_str(include_str!("llmlint-test-names.toml")).unwrap()
}

fn run(program: &Path, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .current_dir(repo_root())
        .output()
        .unwrap_or_else(|e| panic!("running {} {args:?}: {e}", program.display()));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{} {args:?}: {stderr}",
        program.display()
    );
    String::from_utf8(out.stdout).unwrap()
}

/// The llmlint this project's `test` target builds first, beside this test in
/// the target directory.
fn built_llmlint() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let debug = test.parent().and_then(Path::parent).unwrap();
    let binary = debug.join(format!("llmlint{}", std::env::consts::EXE_SUFFIX));
    assert!(
        binary.is_file(),
        "{} is not built; run `cargo build -p llmlint`",
        binary.display()
    );
    binary
}

/// The names in a help text's `Commands:` section.
fn listed_commands(help: &str) -> Vec<&str> {
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        // A command's line is indented by two; its description's go deeper.
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

fn read_help(binary: &Path, command: &[&str], help: &mut BTreeMap<String, String>) {
    let mut args = command.to_vec();
    args.push("--help");
    let text = run(binary, &args);
    for listed in listed_commands(&text) {
        if listed != "help" {
            read_help(binary, &[command, &[listed]].concat(), help);
        }
    }
    help.insert([&["llmlint"], command].concat().join(" "), text);
}

/// Every file under `directory`, by its path from the root, but for what
/// installing or building an SDK leaves there.
fn files(directory: &Path, found: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if ["node_modules", "dist", "target", "__pycache__", ".venv"].contains(&name.as_str()) {
            continue;
        }
        if path.is_dir() {
            files(&path, found);
        } else {
            let shown = path.strip_prefix(repo_root()).unwrap().to_string_lossy();
            found.insert(shown.replace('\\', "/"), read(&path));
        }
    }
}

const NPM_SDK: &str = "sdks/typescript/dist";
const PYPI_SDK: &str = "dist/python/llmlint-sdk";

/// Every file of both SDKs as this project's `test` target builds them first.
fn packed_sdks(found: &mut BTreeMap<String, String>) {
    let missing =
        "is not built; run `bash scripts/nx run-many -t build -p sdk-typescript,sdk-python`";
    let npm = repo_root().join(NPM_SDK);
    assert!(npm.is_dir(), "{NPM_SDK} {missing}");
    files(&npm, found);
    let wheels = repo_root().join(PYPI_SDK);
    let list = fs::read_dir(&wheels).unwrap_or_else(|_| panic!("{PYPI_SDK} {missing}"));
    let wheel = list
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|e| e == "whl"))
        .unwrap_or_else(|| panic!("{PYPI_SDK} {missing}"));
    // A wheel is a zip.
    let read = "import json, sys, zipfile; z = zipfile.ZipFile(sys.argv[1]); \
                print(json.dumps({n: z.read(n).decode() for n in z.namelist()}))";
    let python = ["python3", "python"]
        .into_iter()
        .find(|name| Command::new(name).arg("--version").output().is_ok())
        .expect("Python 3, which `just bootstrap` needs, is on PATH");
    let read = run(Path::new(python), &["-c", read, wheel.to_str().unwrap()]);
    let read: BTreeMap<String, String> = serde_json::from_str(&read).unwrap();
    found.extend(
        read.into_iter()
            .map(|(path, text)| (format!("{PYPI_SDK}/{path}"), text)),
    );
}

impl Llmlint {
    fn real() -> Self {
        let binary = built_llmlint();
        let mut help = BTreeMap::new();
        read_help(&binary, &[], &mut help);

        let cargo = PathBuf::from(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        let list = [
            "package",
            "--list",
            "-p",
            "llmlint",
            "--allow-dirty",
            "--offline",
        ];
        let packed = run(&cargo, &list)
            .lines()
            .map(|path| path.replace('\\', "/"))
            // Cargo writes these two into the package itself.
            .filter(|path| path != "Cargo.toml.orig" && path != ".cargo_vcs_info.json")
            .map(|path| (path.clone(), read(&repo_root().join(&path))))
            .collect();

        let metadata = [
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ];
        let metadata: Value = serde_json::from_str(&run(&cargo, &metadata)).unwrap();
        let dependencies = metadata["packages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|package| package["name"] == "llmlint")
            .expect("cargo metadata lists llmlint")["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|dependency| dependency["name"].as_str().unwrap().to_string())
            .collect();

        let mut sdks = BTreeMap::new();
        files(&repo_root().join("sdks"), &mut sdks);
        packed_sdks(&mut sdks);
        Llmlint {
            help,
            settings: llmlint::domain::config_schema::build(),
            bundle: serde_json::from_str(&run(&binary, &["schema"])).unwrap(),
            packed,
            dependencies,
            sdks,
            readme: read(&repo_root().join("README.md")),
        }
    }
}

/// Every setting's path in a config schema (`history.max_runs`).
fn setting_paths(root: &Value, at: &Value, path: &str, seen: &[&str], out: &mut BTreeSet<String>) {
    if let Some(reference) = at.get("$ref").and_then(Value::as_str) {
        if !seen.contains(&reference) {
            let shape = root.pointer(reference.trim_start_matches('#')).unwrap();
            setting_paths(root, shape, path, &[seen, &[reference]].concat(), out);
        }
    }
    for (key, value) in at.as_object().into_iter().flatten() {
        match key.as_str() {
            "properties" => {
                for (name, setting) in value.as_object().unwrap() {
                    let path = format!("{path}.{name}").trim_start_matches('.').to_string();
                    setting_paths(root, setting, &path, seen, out);
                    out.insert(path);
                }
            }
            "anyOf" | "oneOf" | "allOf" => {
                for branch in value.as_array().unwrap() {
                    setting_paths(root, branch, path, seen, out);
                }
            }
            "items" | "additionalProperties" => setting_paths(root, value, path, seen, out),
            _ => {}
        }
    }
}

/// Every member any object in a schema declares, the names of a bundle's
/// documents aside.
fn members(schema: &Value, out: &mut BTreeSet<String>) {
    match schema {
        Value::Object(keywords) => {
            if let Some(properties) = keywords.get("properties").and_then(Value::as_object) {
                out.extend(properties.keys().cloned());
            }
            keywords.values().for_each(|value| members(value, out));
        }
        Value::Array(items) => items.iter().for_each(|item| members(item, out)),
        _ => {}
    }
}

/// Every first group of `pattern` in `text`, with its line.
fn matches(pattern: &str, text: &str) -> Vec<(String, usize)> {
    // The same few patterns are asked of every file, over and over.
    static COMPILED: Mutex<BTreeMap<String, Arc<Regex>>> = Mutex::new(BTreeMap::new());
    let regex = {
        let mut compiled = COMPILED.lock().unwrap();
        let new = || Arc::new(Regex::new(pattern).unwrap());
        Arc::clone(compiled.entry(pattern.to_string()).or_insert_with(new))
    };
    regex
        .captures_iter(text)
        .map(|found| {
            let name = found.unwrap().get(1).unwrap();
            let line = text[..name.start()].matches('\n').count() + 1;
            (name.as_str().to_string(), line)
        })
        .collect()
}

/// The modifiers any of the SDKs' languages may put before a declaration.
const MODIFIERS: &str = r"(?:(?:export|default|declare|public|private|static|async|abstract|override|readonly|const|let|get|unsafe|pub(?:\([^)\n]*\))?)[ \t]+)*";

fn declared_types(text: &str) -> Vec<(String, usize)> {
    let kinds = "interface|type|class|enum|struct|trait|union|namespace";
    matches(
        &format!(r"(?m)^[ \t]*{MODIFIERS}(?:{kinds})[ \t]+(\w+)"),
        text,
    )
}

fn declared_functions(text: &str) -> Vec<(String, usize)> {
    [
        // `function name`, `def name`, `fn name`.
        r"(?:function[ \t]*\*?|def|fn)[ \t]+(\w+)",
        // A method, or an interface's.
        r"(\w+)\??(?:<[^>\n]*>)?\(",
        // A function under a name: `const name = (…) =>`, `name: (…) =>`.
        r"(\w+)\??[ \t]*[:=][ \t]*(?:async[ \t]*)?(?:function\b|(?:<[^>\n]*>)?\([^\n]*=>)",
    ]
    .iter()
    .flat_map(|declaration| matches(&format!(r"(?m)^[ \t]*{MODIFIERS}{declaration}"), text))
    .collect()
}

/// Members of the types an SDK declares, a quoted name among them.
fn declared_members(text: &str) -> Vec<(String, usize)> {
    matches(
        r#"(?m)(?:^|[{;,(])[ \t]*(?:(?:readonly|public|private|pub)[ \t]+)*"?([A-Za-z_][\w-]*)"?\??:(?!:)"#,
        text,
    )
}

/// Members of the structs and enums a Rust source declares, and of nothing else:
/// `case:` before a function's argument is a local name. rustfmt ends each body
/// with a brace at the indentation it began on.
fn rust_members(text: &str) -> Vec<(String, usize)> {
    let opening =
        Regex::new(r"^(\s*)(?:pub(?:\([^)]*\))? )?(?:struct|enum|union) [^;]*\{$").unwrap();
    let mut close: Option<String> = None;
    let mut body = String::new();
    for line in text.lines() {
        if close.as_deref() == Some(line) {
            close = None;
        } else if close.is_some() {
            body.push_str(line);
        } else if let Some(found) = opening.captures(line).unwrap() {
            close = Some(format!("{}}}", &found[1]));
        }
        // Lines outside a body stay as empty ones, so a finding's line is right.
        body.push('\n');
    }
    declared_members(&body)
}

/// A function's name as the list writes one: in snake_case, without its verb.
fn asks_for(function: &str) -> String {
    let mut words = String::new();
    for c in function.chars() {
        if c.is_uppercase() && !words.is_empty() && !words.ends_with('_') {
            words.push('_');
        }
        words.extend(c.to_lowercase());
    }
    let verbs = [
        "get", "list", "read", "fetch", "load", "query", "find", "show", "ask", "iter",
    ];
    match words.split_once('_') {
        Some((verb, rest)) if verbs.contains(&verb) => rest.to_string(),
        _ => words,
    }
}

/// `text`'s words that could be a name, trimmed of what prose puts around one.
fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || "-_.@/".contains(c)))
        .map(|token| token.trim_matches('.'))
        .filter(|token| !token.is_empty())
}

/// Each name of `names` found in its own place in `llmlint`, and where.
fn findings(names: &Names, llmlint: &Llmlint) -> Vec<String> {
    let mut found = Vec::new();
    let mut hold = |kind: &str, listed: &BTreeSet<String>, name: &str, place: &str| {
        if listed.contains(name) {
            found.push(format!("{kind} `{name}` in {place}"));
        }
    };

    for (command, help) in &llmlint.help {
        for listed in listed_commands(help) {
            hold(
                "command",
                &names.commands,
                listed,
                &format!("`{command} --help`"),
            );
        }
        for token in tokens(help).filter(|token| token.starts_with("--")) {
            hold("flag", &names.flags, token, &format!("`{command} --help`"));
        }
    }

    let mut settings = BTreeSet::new();
    setting_paths(&llmlint.settings, &llmlint.settings, "", &[], &mut settings);
    for setting in &settings {
        hold("setting", &names.settings, setting, "the settings schema");
    }

    let documents = llmlint.bundle["properties"].as_object().unwrap();
    for document in documents.keys() {
        hold("document", &names.documents, document, "`llmlint schema`");
    }
    let shapes = &llmlint.bundle["$defs"];
    for shape in shapes.as_object().unwrap().keys() {
        hold("type", &names.types, shape, "`llmlint schema`");
    }
    let mut fields = BTreeSet::new();
    members(shapes, &mut fields);
    for field in &fields {
        hold("field", &names.fields, field, "`llmlint schema`");
    }

    for dependency in &llmlint.dependencies {
        hold(
            "package",
            &names.packages,
            dependency,
            "llmlint's dependencies",
        );
    }
    for (path, text) in &llmlint.packed {
        for component in path.split('/') {
            hold(
                "package",
                &names.packages,
                component,
                &format!("the packed crate: {path}"),
            );
        }
        if !path.ends_with(".rs") {
            continue;
        }
        for (name, line) in declared_types(text) {
            hold("type", &names.types, &name, &format!("{path}:{line}"));
        }
        for (name, line) in rust_members(text) {
            hold("field", &names.fields, &name, &format!("{path}:{line}"));
        }
        for (name, line) in matches(r"(?m)^[ \t]*pub (?:async )?fn (\w+)", text) {
            hold(
                "function",
                &names.functions,
                &asks_for(&name),
                &format!("{path}:{line}"),
            );
        }
    }

    for (path, text) in &llmlint.sdks {
        let at = |line: usize| format!("{path}:{line}");
        for (quoted, line) in matches(r#"["'`]([^"'`\s]+)["'`]"#, text) {
            hold("package", &names.packages, &quoted, &at(line));
        }
        // What an SDK's own suites declare is no part of what it offers.
        if path.split('/').any(|component| component == "tests") {
            continue;
        }
        for (name, line) in declared_types(text) {
            hold("type", &names.types, &name, &at(line));
        }
        for (name, line) in declared_functions(text) {
            hold("function", &names.functions, &asks_for(&name), &at(line));
        }
        for (name, line) in declared_members(text) {
            hold("field", &names.fields, &name, &at(line));
            hold("document", &names.documents, &name, &at(line));
        }
    }

    // The README as words with their lines, so a passage matches however it wraps.
    let mut words: Vec<(&str, usize)> = llmlint
        .readme
        .lines()
        .enumerate()
        .flat_map(|(line, text)| text.split_whitespace().map(move |word| (word, line + 1)))
        .collect();
    for allowed in &names.readme {
        let passage: Vec<&str> = allowed.split_whitespace().collect();
        let at = words.windows(passage.len()).position(|window| {
            window
                .iter()
                .map(|(word, _)| *word)
                .eq(passage.iter().copied())
        });
        match at {
            Some(at) => drop(words.drain(at..at + passage.len())),
            None => found.push(format!("allowed passage no longer in README.md: {allowed}")),
        }
    }
    let mut hold = |kind: &str, listed: &BTreeSet<String>, name: &str, line: usize| {
        if listed.contains(name) {
            found.push(format!("{kind} `{name}` in README.md:{line}"));
        }
    };
    let mut before = "";
    for (word, line) in words {
        for token in tokens(word) {
            if before == "llmlint" {
                hold("command", &names.commands, token, line);
            }
            hold("flag", &names.flags, token, line);
            hold("setting", &names.settings, token, line);
            hold("document", &names.documents, token, line);
            hold("type", &names.types, token, line);
            // `llmlint-test/README.md` and `llmlint-test@1` are mentions too.
            for package in &names.packages {
                let rest = token.strip_prefix(package.as_str());
                if rest.is_some_and(|rest| !rest.starts_with(['-', '_']) || rest.is_empty()) {
                    hold("package", &names.packages, package, line);
                }
            }
            before = token;
        }
    }
    found
}

#[test]
fn llmlint_holds_nothing_of_llmlint_tests() {
    let found = findings(&names(), &Llmlint::real());
    assert!(
        found.is_empty(),
        "llmlint holds nothing about testing rules (AGENTS.md); these belong to llmlint-test \
         (tests/release-targets/llmlint-test-names.toml):\n{}",
        found.join("\n")
    );
}

/// The check reads what it says it reads: a surface that came back empty would
/// find nothing in anything.
#[test]
fn every_surface_is_read() {
    let real = Llmlint::real();
    for command in [
        "llmlint",
        "llmlint lint",
        "llmlint history",
        "llmlint plugins clear",
    ] {
        assert!(real.help.contains_key(command), "{:?}", real.help.keys());
    }
    let mut settings = BTreeSet::new();
    setting_paths(&real.settings, &real.settings, "", &[], &mut settings);
    assert!(settings.contains("history.max_runs"), "{settings:?}");
    let mut fields = BTreeSet::new();
    members(&real.bundle["$defs"], &mut fields);
    assert!(fields.contains("definition_digest"), "{fields:?}");
    assert!(
        real.dependencies.contains("clap"),
        "{:?}",
        real.dependencies
    );
    let source = &real.packed["src/history/documents.rs"];
    let named = |found: Vec<(String, usize)>, name: &str| found.iter().any(|(n, _)| n == name);
    assert!(named(declared_types(source), "RunRow"));
    assert!(named(rust_members(source), "discovered_by"));
    let sdk = &real.sdks["sdks/typescript/src/generated/documents.ts"];
    assert!(named(declared_types(sdk), "RunRow"));
    assert!(named(declared_members(sdk), "discovered_by"));
    assert!(named(declared_members(sdk), "history-run"));
    // Each SDK's functions, as they are written and as they are packed.
    for (path, function) in [
        ("sdks/typescript/src/client.ts", "historyRuns"),
        ("sdks/typescript/dist/index.mjs", "historyRuns"),
        ("sdks/typescript/dist/index.d.mts", "historyRuns"),
        ("sdks/python/llmlint_sdk/client.py", "history_runs"),
        (
            "dist/python/llmlint-sdk/llmlint_sdk/client.py",
            "history_runs",
        ),
    ] {
        let text = real.sdks.get(path);
        let text = text.unwrap_or_else(|| panic!("no {path} in {:?}", real.sdks.keys()));
        assert!(named(declared_functions(text), function), "{path}");
    }
}

#[test]
fn the_list_names_every_document_llmlint_test_declares() {
    let bundle = repo_root().join("llmlint-test/schemas/documents/bundle.json");
    let bundle: Value = serde_json::from_str(&read(&bundle)).unwrap();
    let declared: BTreeSet<String> = bundle["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(names().documents, declared);
}

#[test]
fn each_kind_of_name_planted_is_found_where_it_stands() {
    let names = names();
    let real = Llmlint::real();
    let planted = |plant: &dyn Fn(&mut Llmlint), expected: &[&str]| {
        let mut llmlint = real.clone();
        plant(&mut llmlint);
        assert_eq!(findings(&names, &llmlint), expected);
    };
    planted(
        &|l| {
            let help = l.help.get_mut("llmlint history").unwrap();
            let listed = "\nCommands:\n";
            assert!(help.contains(listed), "{help}");
            *help = help.replacen(
                listed,
                &format!("{listed}  suites  List the suite runs\n"),
                1,
            );
        },
        &["command `suites` in `llmlint history --help`"],
    );
    planted(
        &|l| {
            let help = l.help.get_mut("llmlint lint").unwrap();
            help.push_str("      --test-case <NAME>\n          The case this run is for\n");
        },
        &["flag `--test-case` in `llmlint lint --help`"],
    );
    planted(
        &|l| l.settings["$defs"]["HistoryCfg"]["properties"]["max_suites"] = json!({}),
        &["setting `history.max_suites` in the settings schema"],
    );
    planted(
        &|l| l.bundle["properties"]["test-suite"] = json!({"$ref": "#/$defs/RunRow"}),
        &["document `test-suite` in `llmlint schema`"],
    );
    planted(
        &|l| {
            l.bundle["$defs"]["RunRow"]["properties"]["test_case"] = json!({"type": "string"});
            l.bundle["$defs"]["CaseRun"] = json!({"type": "object"});
        },
        &[
            "type `CaseRun` in `llmlint schema`",
            "field `test_case` in `llmlint schema`",
        ],
    );
    planted(
        &|l| {
            let source =
                "pub struct Place {\n    pub cited: u64,\n}\n\npub fn load_examples() {}\n";
            l.packed.insert("src/place.rs".into(), source.into());
            l.packed
                .insert("llmlint-test/src/lib.rs".into(), String::new());
            l.dependencies.insert("llmlint-test".into());
        },
        &[
            "package `llmlint-test` in llmlint's dependencies",
            "package `llmlint-test` in the packed crate: llmlint-test/src/lib.rs",
            "type `Place` in src/place.rs:1",
            "field `cited` in src/place.rs:2",
            "function `examples` in src/place.rs:5",
        ],
    );
    planted(
        &|l| {
            let client = "import type { Suite } from \"@llmlint/test-sdk\";\n\
                          export async function getTestCase(name: string) {}\n\
                          export const ruleExamples = async (id: string) => {};\n\
                          class Client {\n  suites(cursor?: string): Page {}\n}\n\
                          export interface SuiteRow {\n  cases: number;\n}\n";
            l.sdks
                .insert("sdks/typescript/src/client.ts".into(), client.into());
            let client = "class Client:\n    def list_test_suites(self) -> list: ...\n";
            l.sdks.insert("sdks/python/client.py".into(), client.into());
        },
        &[
            "function `test_suites` in sdks/python/client.py:2",
            "package `@llmlint/test-sdk` in sdks/typescript/src/client.ts:1",
            "type `SuiteRow` in sdks/typescript/src/client.ts:7",
            "function `test_case` in sdks/typescript/src/client.ts:2",
            "function `suites` in sdks/typescript/src/client.ts:5",
            "function `rule_examples` in sdks/typescript/src/client.ts:3",
            "field `cases` in sdks/typescript/src/client.ts:8",
        ],
    );
    // In what each SDK packs, a function beside its own.
    for (path, function) in [
        (
            "sdks/typescript/dist/index.mjs",
            "const testCases = (options) => ask(CASES, options);\n",
        ),
        (
            "sdks/typescript/dist/index.d.mts",
            "declare const testCases: (options?: Settings) => Promise<object>;\n",
        ),
        (
            "dist/python/llmlint-sdk/llmlint_sdk/client.py",
            "async def test_cases(**options: Unpack[Settings]) -> Document:\n    ...\n",
        ),
    ] {
        let line = real.sdks[path].lines().count() + 1;
        planted(
            &|l| {
                let text = l.sdks.get_mut(path).unwrap();
                *text = format!("{}\n{function}", text.trim_end_matches('\n'));
            },
            &[&format!("function `test_cases` in {path}:{line}")],
        );
    }
    let line = real.readme.lines().count() + 1;
    planted(
        &|l| {
            l.readme
                .push_str("See llmlint-test, `llmlint suites` and `history.max_suites`.\n")
        },
        &[
            &format!("package `llmlint-test` in README.md:{line}"),
            &format!("command `suites` in README.md:{line}"),
            &format!("setting `history.max_suites` in README.md:{line}"),
        ],
    );
    planted(
        &|l| {
            l.readme = l
                .readme
                .replace("pins a rule's verdicts", "holds a rule's verdicts")
        },
        &[
            "allowed passage no longer in README.md: [llmlint-test](llmlint-test/README.md) pins \
             a rule's verdicts to real history.",
            &format!(
                "package `llmlint-test` in README.md:{}",
                line_of(&real.readme, "pins a rule's verdicts")
            ),
            &format!(
                "package `llmlint-test` in README.md:{}",
                line_of(&real.readme, "pins a rule's verdicts")
            ),
        ],
    );
}

fn line_of(text: &str, words: &str) -> usize {
    text.lines().position(|line| line.contains(words)).unwrap() + 1
}

#[test]
fn the_word_test_in_a_rule_a_path_or_prose_is_no_finding() {
    let mut llmlint = Llmlint::real();
    let help = llmlint.help.get_mut("llmlint lint").unwrap();
    help.push_str("      --test-files <GLOB>\n          In any case, the test suites to lint\n");
    llmlint.settings["$defs"]["HistoryCfg"]["properties"]["test_runs"] = json!({});
    llmlint.bundle["$defs"]["RunRow"]["properties"]["tests"] = json!({"type": "integer"});
    llmlint.packed.insert(
        "src/test_cases.rs".into(),
        "/// The `tests_assert_real_behavior` rule.\nfn judge(\n    case: &str,\n    expected: u64,\n) {}\n"
            .into(),
    );
    llmlint.sdks.insert(
        "sdks/typescript/tests/suite.test.ts".into(),
        "const cases = (name: string) => name;\ntest(\"every case of the suite\", () => {\n  switch (kind) {\n    case \"test\":\n  }\n});\n\
         export const rule = \"tests_mirror_real_usage\";\n"
            .into(),
    );
    llmlint.readme.push_str(
        "In this case the rule `tests_mirror_real_usage` judges the test suites under tests/cases/.\n",
    );
    assert_eq!(findings(&names(), &llmlint), Vec::<String>::new());
}
