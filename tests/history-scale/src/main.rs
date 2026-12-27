//! `llmlint-history-scale generate DIR` writes the seeded history, and
//! `llmlint-history-scale measure` records what history costs as telemetry, for
//! `budgets/history.mjs` to report. Neither judges a figure.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::Instant;

use llmlint::io::diff::git_command;
use llmlint_history_scale::{generate, Seeded, Shape, BUSIEST_RULE};
use serde::Serialize;
use serde_json::{json, Value};

type Outcome<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SEED: u64 = 20_261_225;

const USAGE: &str = "usage: llmlint-history-scale generate DIR [RUNS [REPOSITORIES]]\n       \
                     llmlint-history-scale measure LLMLINT ONEHARNESS TELEMETRY";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["generate", directory] => {
            generate(Path::new(directory), Shape::BUDGET, SEED).map_err(Into::into)
        }
        ["generate", directory, runs] => sized(directory, runs, None),
        ["generate", directory, runs, repositories] => sized(directory, runs, Some(repositories)),
        ["measure", llmlint, oneharness, telemetry] => measure(
            Path::new(llmlint),
            Path::new(oneharness),
            Path::new(telemetry),
        ),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("llmlint-history-scale: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A history of `runs` runs, over as many repositories as asked.
fn sized(directory: &str, runs: &str, repositories: Option<&str>) -> Outcome<()> {
    let number = |text: &str, of: &str| match text.parse() {
        Ok(number) if number > 0 => Ok(number),
        _ => Err(format!("{text:?} is no number of {of}")),
    };
    let mut shape = Shape::of_runs(number(runs, "runs")?);
    if let Some(repositories) = repositories {
        shape.repositories = number(repositories, "repositories")?;
    }
    generate(Path::new(directory), shape, SEED).map_err(Into::into)
}

/// What `budgets/history.mjs` reads.
#[derive(Serialize)]
struct Telemetry {
    schema_version: u32,
    disk: Disk,
    queries: Queries,
}

/// The disk real runs left, in kilobytes (1000 bytes) for each run.
#[derive(Serialize)]
struct Disk {
    runs: usize,
    kb_per_run: f64,
    parts: BTreeMap<&'static str, f64>,
}

/// The seconds each question took, from starting the command to its exit.
#[derive(Serialize)]
struct Queries {
    slowest: f64,
    questions: BTreeMap<&'static str, f64>,
}

fn measure(llmlint: &Path, oneharness: &Path, telemetry: &Path) -> Outcome<()> {
    let (llmlint, oneharness) = (llmlint.canonicalize()?, oneharness.canonicalize()?);
    // The disk first: nothing else then runs beside the timed questions.
    let measured = Telemetry {
        schema_version: 1,
        disk: disk(&llmlint, &oneharness)?,
        queries: queries(&llmlint)?,
    };
    if let Some(directory) = telemetry.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::write(telemetry, serde_json::to_string_pretty(&measured)? + "\n")?;
    Ok(())
}

const DISK_RUNS: usize = 200;
const DISK_REPOSITORIES: usize = 4;
const PLUGINS: usize = 3;
const RULES_PER_PLUGIN: usize = 20;
/// The size of each run's diff.
const DIFF_BYTES: usize = 114_000;

/// Run llmlint as a person does, over a distinct diff of real source text each
/// time, and weigh the history it leaves.
fn disk(llmlint: &Path, oneharness: &Path) -> Outcome<Disk> {
    let root = tempfile::tempdir()?;
    let history = root.path().join("history");
    let source = source_lines()?;
    thread::scope(|scope| {
        let machines: Vec<_> = (0..DISK_REPOSITORIES)
            .map(|repository| {
                let (root, history, source) = (root.path(), &history, &source);
                scope.spawn(move || {
                    judge_repository(repository, root, history, source, llmlint, oneharness)
                })
            })
            .collect();
        machines
            .into_iter()
            .try_for_each(|machine| machine.join().expect("a repository's runs panicked"))
    })?;

    let store = history.join("store");
    let recorded = fs::read_dir(store.join("runs"))?.count();
    if recorded != DISK_RUNS {
        return Err(format!("{recorded} of {DISK_RUNS} runs were recorded").into());
    }
    let size = |names: &[&str]| -> Outcome<f64> {
        let mut bytes = 0;
        for name in names {
            bytes += tree_size(&store.join(name))?;
        }
        Ok(kilobytes_each(bytes))
    };
    let parts = BTreeMap::from([
        ("records", size(&["runs", "facts"])?),
        ("rule_texts", size(&["texts"])?),
        ("patches", size(&["patches"])?),
        ("index", size(&["index"])?),
    ]);
    Ok(Disk {
        runs: DISK_RUNS,
        kb_per_run: kilobytes_each(tree_size(&history)?),
        parts,
    })
}

fn kilobytes_each(bytes: u64) -> f64 {
    bytes as f64 / 1000.0 / DISK_RUNS as f64
}

fn tree_size(directory: &Path) -> Outcome<u64> {
    let mut total = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        total += match entry.file_type()?.is_dir() {
            true => tree_size(&entry.path())?,
            false => entry.metadata()?.len(),
        };
    }
    Ok(total)
}

/// llmlint's own source, line by line.
fn source_lines() -> Outcome<Vec<String>> {
    fn read(directory: &Path, files: &mut Vec<PathBuf>) -> Outcome<()> {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                read(&path, files)?;
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src"),
        &mut files,
    )?;
    files.sort();
    let mut lines = Vec::new();
    for file in files {
        // An ignore directive in it would name rules these repositories lack.
        let text = fs::read_to_string(file)?.replace("llmlint:", "llmlint ");
        lines.extend(text.lines().map(String::from));
    }
    Ok(lines)
}

fn judge_repository(
    repository: usize,
    root: &Path,
    history: &Path,
    source: &[String],
    llmlint: &Path,
    oneharness: &Path,
) -> Outcome<()> {
    let mut seeded = Seeded::new(SEED + repository as u64);
    let checkout = root.join(format!("project-{repository}"));
    fs::create_dir_all(checkout.join("src"))?;
    let mut names = Vec::new();
    let mut plugins = String::new();
    for plugin in 0..PLUGINS {
        // One text in every repository, as a shared rule set has.
        let mut shared = Seeded::new(plugin as u64);
        let mut rules = String::from("version: 1.2.0\nrules:\n");
        for rule in 0..RULES_PER_PLUGIN {
            let name = format!("rule_{plugin}_{rule}");
            let description = shared.words(80);
            writeln!(rules, "  - name: {name}")?;
            writeln!(
                rules,
                "    description: \"true when {description}; false otherwise.\""
            )?;
            names.push(name);
        }
        fs::write(checkout.join(format!("plugin-{plugin}.yml")), rules)?;
        writeln!(plugins, "  - plugin-{plugin}.yml")?;
    }
    let config = format!("version: 1\nfiles:\n  include: [\"src/**\"]\nplugins:\n{plugins}");
    fs::write(checkout.join("llmlint.yml"), config)?;
    fs::write(checkout.join("src/lib.rs"), "// Before.\n")?;
    let origin = format!("https://github.com/example/project-{repository}");
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "judge@example.com"],
        vec!["config", "user.name", "judge"],
        vec!["remote", "add", "origin", &origin],
        vec!["add", "."],
        vec!["commit", "-q", "-m", "before"],
    ] {
        run(git_command("git", &checkout).args(args))?;
    }

    let verdicts = checkout.join(".git/verdicts.json");
    for nth in (repository..DISK_RUNS).step_by(DISK_REPOSITORIES) {
        fs::write(checkout.join("src/lib.rs"), change(nth, source))?;
        let judged: serde_json::Map<String, Value> = names
            .iter()
            .map(|name| (name.clone(), verdict(&mut seeded)))
            .collect();
        fs::write(&verdicts, Value::from(judged).to_string())?;
        let mut lint = clean(llmlint);
        lint.current_dir(&checkout)
            .args(["--diff", "--history-dir"])
            .arg(history)
            .env("LLMLINT_ONEHARNESS_BIN", oneharness)
            .env("LLMLINT_MOCK_VERDICTS", &verdicts);
        let out = lint.output()?;
        // Some rules fail, so a run that worked exits 1.
        if out.status.code() != Some(1) {
            return Err(format!("run {nth}: {}", String::from_utf8_lossy(&out.stderr)).into());
        }
    }
    Ok(())
}

/// The `nth` change: a stretch of `source` whose diff is about [`DIFF_BYTES`].
fn change(nth: usize, source: &[String]) -> String {
    let first = nth * source.len() / DISK_RUNS;
    let mut text = String::new();
    // Each added line stands behind a `+` in the diff.
    let mut diff = 0;
    for line in source.iter().cycle().skip(first) {
        if diff + line.len() + 2 > DIFF_BYTES {
            break;
        }
        diff += line.len() + 2;
        text.push_str(line);
        text.push('\n');
    }
    text
}

fn verdict(seeded: &mut Seeded) -> Value {
    let rationale = seeded.words(50);
    if seeded.below(10) > 0 {
        return json!({"holds": true, "rationale": rationale});
    }
    json!({"holds": false, "rationale": rationale, "violations": [{
        "file": "src/lib.rs", "line": 1 + seeded.below(2000), "message": seeded.words(15),
    }]})
}

/// `program`, without the settings of whoever runs this.
fn clean(program: &Path) -> Command {
    let mut command = Command::new(program);
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy();
        if key.starts_with("LLMLINT_") || key.starts_with("ONEHARNESS_") {
            command.env_remove(&name);
        }
    }
    command
}

fn run(command: &mut Command) -> Outcome<Vec<u8>> {
    let out = command.output()?;
    if !out.status.success() {
        return Err(format!("{command:?}: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(out.stdout)
}

/// How often each question is asked; its figure is the middle one.
const ASKED: usize = 5;

/// Ask each question of the seeded history, each time from a fresh process.
fn queries(llmlint: &Path) -> Outcome<Queries> {
    let root = tempfile::tempdir()?;
    let shape = Shape::BUDGET;
    generate(&root.path().join("history"), shape, SEED)?;
    let ask = |question: &[&str]| -> Outcome<(f64, Value)> {
        let mut command = clean(llmlint);
        command
            .current_dir(root.path())
            .arg("history")
            .args(question);
        command.args(["--dir", "history", "--format", "json"]);
        let started = Instant::now();
        let answer = run(&mut command)?;
        let seconds = started.elapsed().as_secs_f64();
        Ok((seconds, serde_json::from_slice(&answer)?))
    };

    let mut questions = BTreeMap::new();
    for (name, question, total) in [
        ("runs", vec!["runs"], Some(shape.runs)),
        ("run", vec!["run", "latest"], None),
        ("rules", vec!["rules"], Some(shape.rules)),
        ("rule", vec!["rule", BUSIEST_RULE], Some(shape.busiest)),
        ("overview", vec!["overview"], None),
    ] {
        let mut took = Vec::with_capacity(ASKED);
        for _ in 0..ASKED {
            let (seconds, answer) = ask(&question)?;
            if total.is_some_and(|total| answer["total"] != total) {
                return Err(format!("{name}: total is {}, not {total:?}", answer["total"]).into());
            }
            took.push(seconds);
        }
        took.sort_by(f64::total_cmp);
        questions.insert(name, took[ASKED / 2]);
    }
    Ok(Queries {
        slowest: questions.values().copied().fold(0.0, f64::max),
        questions,
    })
}
