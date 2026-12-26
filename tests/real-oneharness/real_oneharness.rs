//! The real-oneharness tier: proof that the `--config` layers llmlint forwards
//! mean what llmlint intends once the **released** oneharness reads them.
//!
//! The hermetic e2e suite can only double oneharness, so it proves the argv
//! (which files, in which order) but not that a later file's settings win. Here
//! the real `llmlint` binary runs against the mock oneharness — which records
//! the argv it was handed — and that recorded `--config` list is then given,
//! verbatim and from the same working directory, to the real `oneharness config
//! --format json`, oneharness's own resolver of the layered configuration. Each
//! test asserts the resolved `mode` is the one the highest layer set, attributed
//! to that file. No model is called and nothing is billed.
//!
//! The tests are `#[ignore]`-d because they need the released binary; run them
//! with `just test-oneharness`, which installs `oneharness-cli` at the justfile's
//! `oneharness-cli-version` pin and passes its path as
//! `LLMLINT_REAL_ONEHARNESS`. The pin is the multi-file floor
//! ([`LAYERED_CONFIG_MIN_VERSION`]) — held there by
//! [`the_tier_pins_the_multi_file_floor`], which runs everywhere — so the tier
//! proves the oldest oneharness llmlint lets layer several files actually does.
//! The report journeys (`fingerprint` and `fingerprint --judgment`, and the
//! domain entries and `answer_settings` the mock reproduces) run instead
//! against the `oneharness-cli-report-version` pin,
//! passed as `LLMLINT_REAL_ONEHARNESS_REPORT`: the release whose `config` report
//! shape the hermetic double assumes. So do the placeholder-rationale journeys,
//! which double only the provider process: that release's own deterministic
//! responder stands in for `claude-code`, so the schema llmlint builds is
//! validated, refused and re-asked by the released oneharness itself.

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::cargo::cargo_bin;
use assert_cmd::Command;
use llmlint::io::oneharness::LAYERED_CONFIG_MIN_VERSION;
use serde_json::Value;
use tempfile::TempDir;

const RULE: &str = "Code has no TODO comments.";

/// Environment prefixes that steer llmlint or oneharness. Both binaries read
/// their own, so every command here starts without any inherited one — an
/// exported `ONEHARNESS_MODE` would otherwise outrank every file under test.
const STEERING_PREFIXES: [&str; 2] = ["LLMLINT_", "ONEHARNESS_"];

fn clear_steering_env(cmd: &mut Command) {
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy();
        if STEERING_PREFIXES.iter().any(|p| key.starts_with(p)) {
            cmd.env_remove(&name);
        }
    }
}

/// Point the user-level configuration directory at an empty one inside `p`,
/// so a real oneharness never layers the host's own `~/.config/oneharness`
/// under the files a report journey lays out.
fn isolate_home(cmd: &mut Command, p: &Project) {
    let home = p.path().join(".home");
    fs::create_dir_all(&home).unwrap();
    cmd.env("HOME", &home).env_remove("XDG_CONFIG_HOME");
}

fn floor() -> String {
    let (major, minor, patch) = LAYERED_CONFIG_MIN_VERSION;
    format!("{major}.{minor}.{patch}")
}

/// The released oneharness `just test-oneharness` installed. A tier asked to
/// run without it is a hard failure, never a skip.
fn real_oneharness() -> PathBuf {
    let bin = std::env::var_os("LLMLINT_REAL_ONEHARNESS").unwrap_or_else(|| {
        panic!("LLMLINT_REAL_ONEHARNESS is unset; run this tier via `just test-oneharness`")
    });
    let bin = PathBuf::from(bin);
    let out = std::process::Command::new(&bin)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| panic!("running {} --version: {e}", bin.display()));
    let version = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        version.trim(),
        format!("oneharness {}", floor()),
        "the tier must run the multi-file floor release"
    );
    bin
}

/// The value of the justfile's `<name> := "x.y.z"` pin.
fn justfile_pin(name: &str) -> String {
    let justfile = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../justfile"));
    let prefix = format!("{name} := \"");
    justfile
        .lines()
        .find_map(|l| l.strip_prefix(&prefix)?.strip_suffix('"'))
        .unwrap_or_else(|| panic!("the justfile pins no `{name}`"))
        .to_string()
}

/// The released oneharness at the `oneharness-cli-report-version` pin, whose
/// `config` report the mock reproduces. Like [`real_oneharness`], a hard
/// failure when absent.
fn report_oneharness() -> PathBuf {
    let bin = std::env::var_os("LLMLINT_REAL_ONEHARNESS_REPORT").unwrap_or_else(|| {
        panic!("LLMLINT_REAL_ONEHARNESS_REPORT is unset; run this tier via `just test-oneharness`")
    });
    let bin = PathBuf::from(bin);
    let out = std::process::Command::new(&bin)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| panic!("running {} --version: {e}", bin.display()));
    let version = String::from_utf8_lossy(&out.stdout);
    let pin = justfile_pin("oneharness-cli-report-version");
    assert_eq!(
        version.trim(),
        format!("oneharness {pin}"),
        "the report journeys must run the report-version release"
    );
    eprintln!("report journeys run {}", version.trim());
    bin
}

struct Project {
    dir: TempDir,
}

impl Project {
    fn new() -> Self {
        Project {
            dir: TempDir::new().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, rel: &str, contents: &str) {
        let p = self.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contents).unwrap();
    }

    /// A oneharness config file at `rel` that sets only `mode`.
    fn mode_file(&self, rel: &str, mode: &str) {
        self.write(rel, &format!("mode = \"{mode}\"\n"));
    }

    /// Run `llmlint lint` from `cwd` (relative to the project) against the mock
    /// oneharness, then return the `--config` values it forwarded, in order.
    /// `extra` adds flags; `env` adds environment variables.
    fn forwarded_configs(&self, cwd: &str, extra: &[&str], env: &[(&str, &str)]) -> Vec<String> {
        let dump = self.path().join("args.txt");
        let verdicts = self.path().join("verdicts.json");
        fs::write(&verdicts, r#"{"oh_rule": true}"#).unwrap();
        let mut cmd = Command::cargo_bin("llmlint").unwrap();
        clear_steering_env(&mut cmd);
        cmd.current_dir(self.path().join(cwd))
            .env("LLMLINT_HISTORY_DIR", self.path().join(".llmlint-history"))
            .arg("--oneharness-bin")
            .arg(cargo_bin("llmlint-mock-oneharness"))
            .args(extra)
            .env("LLMLINT_MOCK_VERSION", floor())
            .env("LLMLINT_MOCK_VERDICTS", &verdicts)
            .env("LLMLINT_MOCK_DUMP_ARGS", &dump);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.assert().success();
        let args = fs::read_to_string(&dump).expect("the mock ran and recorded its argv");
        let mut lines = args.lines();
        let mut out = Vec::new();
        while lines.by_ref().any(|l| l == "--config") {
            out.push(lines.next().expect("--config takes a value").to_string());
        }
        out
    }

    /// Resolve `configs` with the real `oneharness config --format json` from
    /// `cwd`, exactly as the `oneharness run` llmlint spawns there would load
    /// them, and return the report.
    fn resolve(&self, cwd: &str, configs: &[String]) -> Value {
        let mut cmd = Command::new(real_oneharness());
        clear_steering_env(&mut cmd);
        cmd.current_dir(self.path().join(cwd))
            .args(["config", "--format", "json"]);
        for c in configs {
            cmd.arg("--config").arg(c);
        }
        let out = cmd.assert().success().get_output().stdout.clone();
        serde_json::from_slice(&out).expect("oneharness config --format json is JSON")
    }

    /// Forward from `cwd`, resolve with the real oneharness, and assert the
    /// forwarded layers are exactly `expected` and that the winning `mode` is
    /// `mode`, attributed to `source`.
    fn assert_layers(
        &self,
        cwd: &str,
        extra: &[&str],
        env: &[(&str, &str)],
        expected: &[&str],
        mode: &str,
        source: &str,
    ) {
        let configs = self.forwarded_configs(cwd, extra, env);
        assert_eq!(configs, expected, "the --config layers llmlint forwarded");
        let report = self.resolve(cwd, &configs);
        let files: Vec<&str> = report["config_files"]
            .as_array()
            .expect("config_files is a list")
            .iter()
            .map(|f| f.as_str().expect("config file path"))
            .collect();
        assert_eq!(
            files, expected,
            "oneharness loaded exactly the forwarded files"
        );
        assert_eq!(report["mode"]["value"], mode, "{report:#}");
        assert_eq!(report["mode"]["source"], source, "{report:#}");
    }
}

/// An llmlint config at `rel` whose `oneharness.config` is `configs` (a YAML
/// flow list), over one rule the mock passes.
fn llmlint_config(p: &Project, rel: &str, configs: &str, extra: &str) {
    p.write(
        rel,
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\n{extra}oneharness:\n  config: {configs}\n\
             rules:\n  - {{ name: oh_rule, description: \"{RULE}\" }}\n"
        ),
    );
}

#[test]
fn the_tier_pins_the_multi_file_floor() {
    // `just test-oneharness` installs `oneharness-cli-version`; it must be the
    // floor llmlint enforces, or the tier proves a different release than the
    // one llmlint lets layer several files.
    assert_eq!(
        justfile_pin("oneharness-cli-version"),
        floor(),
        "the justfile's oneharness-cli-version must match LAYERED_CONFIG_MIN_VERSION"
    );
}

#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_later_configured_file_wins() {
    let p = Project::new();
    p.write("src/lib.rs", "// code\n");
    p.mode_file("a.toml", "read-only");
    p.mode_file("b.toml", "plan");
    llmlint_config(&p, "llmlint.yml", r#"["a.toml", "b.toml"]"#, "");
    p.assert_layers(".", &[], &[], &["a.toml", "b.toml"], "plan", "b.toml");
}

#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_repository_config_wins_over_its_plugin() {
    let p = Project::new();
    p.write("src/lib.rs", "// code\n");
    p.mode_file("p.toml", "plan");
    p.mode_file("r.toml", "edit");
    p.write(
        "team.yml",
        "oneharness:\n  config: [\"p.toml\"]\nrules: []\n",
    );
    llmlint_config(
        &p,
        "llmlint.yml",
        r#"["r.toml"]"#,
        "plugins:\n  - ./team.yml\n",
    );
    p.assert_layers(".", &[], &[], &["p.toml", "r.toml"], "edit", "r.toml");
}

#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_nearest_nested_config_wins() {
    // The ancestor lists `shared.toml` after its own `root.toml`; the nearer
    // config lists it too, so it is forwarded once, at the nearer config's
    // position — beneath that config's `leaf.toml`, above the ancestor's file.
    let p = Project::new();
    p.write("sub/src/lib.rs", "// code\n");
    p.mode_file("sub/root.toml", "read-only");
    p.mode_file("sub/shared.toml", "default");
    p.mode_file("sub/leaf.toml", "edit");
    p.write(
        "llmlint.yml",
        "version: 1\noneharness:\n  config: [\"root.toml\", \"shared.toml\"]\n",
    );
    llmlint_config(&p, "sub/llmlint.yml", r#"["shared.toml", "leaf.toml"]"#, "");
    p.assert_layers(
        "sub",
        &[],
        &[],
        &["root.toml", "shared.toml", "leaf.toml"],
        "edit",
        "leaf.toml",
    );
}

#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_env_paths_win_over_the_config_files() {
    let p = Project::new();
    p.write("src/lib.rs", "// code\n");
    p.mode_file("a.toml", "read-only");
    p.mode_file("e1.toml", "plan");
    p.mode_file("e2.toml", "auto");
    llmlint_config(&p, "llmlint.yml", r#"["a.toml"]"#, "");
    let env_list = std::env::join_paths(["e1.toml", "e2.toml"]).unwrap();
    p.assert_layers(
        ".",
        &[],
        &[("LLMLINT_ONEHARNESS_CONFIG", env_list.to_str().unwrap())],
        &["a.toml", "e1.toml", "e2.toml"],
        "auto",
        "e2.toml",
    );
}

#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_flag_wins_over_env_and_config() {
    let p = Project::new();
    p.write("src/lib.rs", "// code\n");
    p.mode_file("a.toml", "read-only");
    p.mode_file("e.toml", "plan");
    p.mode_file("c.toml", "edit");
    llmlint_config(&p, "llmlint.yml", r#"["a.toml"]"#, "");
    p.assert_layers(
        ".",
        &["--oneharness-config", "c.toml"],
        &[("LLMLINT_ONEHARNESS_CONFIG", "e.toml")],
        &["a.toml", "e.toml", "c.toml"],
        "edit",
        "c.toml",
    );
}

/// A judge project for `llmlint fingerprint`: a discovered `oneharness.toml`
/// whose model comes from an `extends` parent, and a named config that also
/// `extends` it.
fn fingerprint_project() -> Project {
    let p = Project::new();
    p.write("src/lib.rs", "// code\n");
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
             - {{ name: oh_rule, description: \"{RULE}\" }}\n"
        ),
    );
    p.write(
        "oneharness.toml",
        "extends = \"harness/base.toml\"\nmode = \"read-only\"\n",
    );
    p.write("harness/base.toml", "model = \"base-model\"\n");
    p.write(
        "harness/named.toml",
        "extends = \"base.toml\"\nmode = \"plan\"\n",
    );
    p
}

/// `llmlint fingerprint` in `p` against the real oneharness, held to the output
/// contract (exit 0, one line of 64 lowercase hex).
fn fingerprint(p: &Project, extra: &[&str], env: &[(&str, &str)]) -> String {
    let mut cmd = Command::cargo_bin("llmlint").unwrap();
    clear_steering_env(&mut cmd);
    isolate_home(&mut cmd, p);
    cmd.current_dir(p.path())
        .env("LLMLINT_HISTORY_DIR", p.path().join(".llmlint-history"))
        .arg("fingerprint")
        .arg("--oneharness-bin")
        .arg(report_oneharness())
        .args(extra);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.assert().success().get_output().stdout.clone();
    let out = String::from_utf8(out).unwrap();
    let digest = out.strip_suffix('\n').expect("one line").to_string();
    assert_eq!(digest.len(), 64, "{out:?}");
    assert!(digest
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    digest
}

/// The released oneharness's own `config` report — with its absolute `source`
/// paths, `extends` chains and environment overrides — is what `fingerprint`
/// hashes, so this is where the shape the hermetic double assumes is held to
/// the real tool: the digest is path-free across two checkouts, follows the
/// model through an `extends` parent (discovered and named), follows an
/// `ONEHARNESS_*` override, and ignores the recording-only history labels.
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn fingerprint_reads_the_real_harness_configuration() {
    let a = fingerprint_project();
    let b = fingerprint_project();
    let base = fingerprint(&a, &[], &[]);
    assert_eq!(
        fingerprint(&b, &[], &[]),
        base,
        "another checkout must agree"
    );
    assert_eq!(
        fingerprint(
            &a,
            &[],
            &[("ONEHARNESS_HISTORY_LABELS", "onepipeline.attempt=2")]
        ),
        base,
        "history labels only record a run"
    );
    let env_model = fingerprint(&a, &[], &[("ONEHARNESS_MODEL", "env-model")]);
    assert_ne!(env_model, base, "an ONEHARNESS_MODEL override is the judge");

    // The files `--format json` lists are the ones the real `config` report
    // read, each absolute; the environment override it also lists as a layer
    // is no file and is left out.
    let mut cmd = Command::cargo_bin("llmlint").unwrap();
    clear_steering_env(&mut cmd);
    isolate_home(&mut cmd, &a);
    let out = cmd
        .current_dir(a.path())
        .env("LLMLINT_HISTORY_DIR", a.path().join(".llmlint-history"))
        .env("ONEHARNESS_MODEL", "env-model")
        .args(["fingerprint", "--format", "json", "--oneharness-bin"])
        .arg(report_oneharness())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let canonical = |path: &Path| fs::canonicalize(path).unwrap();
    let mut listed: Vec<PathBuf> = report["oneharness_config_files"]
        .as_array()
        .unwrap_or_else(|| panic!("no file list: {report}"))
        .iter()
        .map(|file| {
            let file = Path::new(file.as_str().expect("a path"));
            assert!(file.is_absolute(), "{report}");
            canonical(file)
        })
        .collect();
    listed.sort();
    let mut read = vec![
        canonical(&a.path().join("oneharness.toml")),
        canonical(&a.path().join("harness/base.toml")),
    ];
    read.sort();
    assert_eq!(listed, read, "{report}");

    let named = fingerprint(&a, &["--oneharness-config", "harness/named.toml"], &[]);
    assert_ne!(named, base);
    assert_eq!(
        fingerprint(&b, &["--oneharness-config", "harness/named.toml"], &[]),
        named
    );

    a.write("harness/base.toml", "model = \"other-model\"\n");
    let moved = fingerprint(&a, &[], &[]);
    assert_ne!(moved, base, "the discovered file's extends parent's model");
    assert_ne!(
        fingerprint(&a, &["--oneharness-config", "harness/named.toml"], &[]),
        named,
        "the named file's extends parent's model"
    );
}

/// A oneharness config sealing a two-harness chain in `alpha`: two declared
/// confidentiality domains, and a variant of each harness cleared for `alpha`,
/// so the report carries two `domain_replacements`. `beta_billing` is beta's
/// `billing` line and `codex_variant` the name of codex's cleared variant.
fn sealed_harness(beta_billing: &str, codex_variant: &str) -> String {
    format!(
        "domain = \"alpha\"\nharnesses = [\"claude-code\", \"codex\"]\n\n\
         [domains.alpha]\nroot = \"/srv/alpha\"\nkey = {{ file = \"/keys/alpha.key\" }}\n\
         billing = \"api-key\"\n\n\
         [domains.beta]\nroot = \"/srv/beta\"\nkey = {{ file = \"/keys/beta.key\" }}\n{beta_billing}\n\
         [harness.claude-code.variant.cleared]\nbilling = \"api-key\"\ncleared_domains = [\"alpha\"]\n\n\
         [harness.codex.variant.{codex_variant}]\nbilling = \"api-key\"\ncleared_domains = [\"alpha\"]\n"
    )
}

/// `oneharness config --format json --cwd <p>` from `bin`.
fn config_report(bin: &Path, p: &Project) -> Value {
    let mut cmd = Command::new(bin);
    clear_steering_env(&mut cmd);
    isolate_home(&mut cmd, p);
    cmd.args(["config", "--format", "json", "--cwd"])
        .arg(p.path());
    let out = cmd.assert().success().get_output().stdout.clone();
    serde_json::from_slice(&out).expect("oneharness config --format json is JSON")
}

/// The domain entries oneharness 0.35.0 added to its `config` report are held
/// to the real tool: the mock reports exactly what the released binary does
/// for the same sealed configuration (two declared domains, two replacements),
/// and `llmlint fingerprint` admits the real report and re-judges when a domain
/// declaration or a replacement changes.
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_mock_reports_the_real_domain_entries() {
    let p = fingerprint_project();
    p.write("oneharness.toml", &sealed_harness("", "cleared"));
    let real = config_report(&report_oneharness(), &p);
    let mock = config_report(&cargo_bin("llmlint-mock-oneharness"), &p);
    let declared: Vec<&String> = real["domains"].as_object().unwrap().keys().collect();
    assert_eq!(declared, ["alpha", "beta"], "{real:#}");
    assert_eq!(
        real["domain_replacements"].as_array().map(Vec::len),
        Some(2),
        "{real:#}"
    );
    for entry in ["domains", "domain_replacements"] {
        assert_eq!(mock[entry], real[entry], "the mock's `{entry}`");
    }
    assert_eq!(mock["harnesses"]["value"], real["harnesses"]["value"]);
    assert_eq!(mock["domain"]["value"], real["domain"]["value"]);

    let base = fingerprint(&p, &[], &[]);
    assert_eq!(fingerprint(&p, &[], &[]), base, "an unchanged config");
    p.write(
        "oneharness.toml",
        &sealed_harness("billing = \"api-key\"\n", "cleared"),
    );
    let billing = fingerprint(&p, &[], &[]);
    assert_ne!(billing, base, "a domain declaration's billing is the judge");
    p.write("oneharness.toml", &sealed_harness("", "sealed"));
    let replaced = fingerprint(&p, &[], &[]);
    assert_ne!(
        replaced, base,
        "a domain replacement's resolved variant is the judge"
    );
    assert_ne!(replaced, billing);
}

/// A judge reaching two candidates, `claude-code` and `codex` through its
/// `fast` variant, each with a model and settings of its own.
const JUDGE_HARNESS: &str = "harnesses = [\"claude-code\", \"codex:fast\"]\nmode = \"read-only\"\n\n\
                             [harness.claude-code]\nmodel = \"cc-model\"\nallowed_tools = [\"Read\"]\n\n\
                             [harness.codex]\nmodel = \"gpt-5\"\nargs = [\"--x\"]\n\n\
                             [harness.codex.variant.fast]\nreasoning = \"low\"\n";

/// Edits of [`JUDGE_HARNESS`] that change only how the judge is routed.
fn routing_edits() -> [(&'static str, String); 4] {
    [
        (
            "an added unset_env entry",
            format!("{JUDGE_HARNESS}unset_env = [\"OPENAI_API_KEY\"]\n"),
        ),
        (
            "a changed billing",
            format!("{JUDGE_HARNESS}billing = \"api-key\"\n"),
        ),
        (
            "a variant the chain does not reach",
            format!(
                "{JUDGE_HARNESS}\n[harness.codex.variant.unused]\nmodel = \"other\"\nreasoning = \"high\"\n"
            ),
        ),
        (
            "a reordered harnesses chain",
            JUDGE_HARNESS.replace(
                "[\"claude-code\", \"codex:fast\"]",
                "[\"codex:fast\", \"claude-code\"]",
            ),
        ),
    ]
}

/// Edits of [`JUDGE_HARNESS`] that change what a reachable candidate is asked
/// or how it answers.
fn answer_edits() -> [(&'static str, String); 5] {
    [
        (
            "a reachable candidate's model",
            JUDGE_HARNESS.replace("gpt-5", "gpt-6"),
        ),
        (
            "the mode",
            JUDGE_HARNESS.replace("mode = \"read-only\"", "mode = \"plan\""),
        ),
        (
            "a candidate's allowed_tools",
            JUDGE_HARNESS.replace("[\"Read\"]", "[\"Read\", \"Grep\"]"),
        ),
        (
            "a candidate's args",
            JUDGE_HARNESS.replace("[\"--x\"]", "[\"--y\"]"),
        ),
        (
            "a candidate's reasoning effort",
            JUDGE_HARNESS.replace("reasoning = \"low\"", "reasoning = \"high\""),
        ),
    ]
}

/// `llmlint fingerprint --judgment` in `p` against the released oneharness.
fn judgment(p: &Project) -> String {
    fingerprint(p, &["--judgment"], &[])
}

/// `fingerprint --judgment` against the released oneharness that reports
/// `answer_settings`, with real oneharness config files: one digest across
/// routing-only edits — each of which the default digest sees — and a new one
/// for each change to what a reachable candidate is asked or how it answers.
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_judgment_digest_follows_only_the_real_answer_settings() {
    let p = fingerprint_project();
    p.write("oneharness.toml", JUDGE_HARNESS);
    let judged = judgment(&p);
    let replayed = fingerprint(&p, &[], &[]);
    assert_ne!(judged, replayed);
    for (what, harness) in routing_edits() {
        p.write("oneharness.toml", &harness);
        assert_ne!(
            fingerprint(&p, &[], &[]),
            replayed,
            "{what} must reach the default digest"
        );
        assert_eq!(judgment(&p), judged, "{what} routes the judge");
    }
    let mut seen = vec![("baseline", judged)];
    for (what, harness) in answer_edits() {
        p.write("oneharness.toml", &harness);
        let d = judgment(&p);
        for (other, prior) in &seen {
            assert_ne!(&d, prior, "{what} printed the same digest as {other}");
        }
        seen.push((what, d));
    }
}

/// The `answer_settings` the hermetic double reports at the release that adds
/// them is the released binary's, for the judge configuration and each of its
/// routing and answer edits.
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn the_mock_reports_the_real_answer_settings() {
    let p = fingerprint_project();
    let real_bin = report_oneharness();
    let version = justfile_pin("oneharness-cli-report-version");
    let configs = std::iter::once(("the judge", JUDGE_HARNESS.to_string()))
        .chain(routing_edits())
        .chain(answer_edits());
    for (what, harness) in configs {
        p.write("oneharness.toml", &harness);
        let real = config_report(&real_bin, &p);
        let mut mock = Command::new(cargo_bin("llmlint-mock-oneharness"));
        clear_steering_env(&mut mock);
        isolate_home(&mut mock, &p);
        let out = mock
            .env("LLMLINT_MOCK_VERSION", &version)
            .args(["config", "--format", "json", "--cwd"])
            .arg(p.path())
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let mock: Value = serde_json::from_slice(&out).unwrap();
        assert!(real["answer_settings"].is_object(), "{what}: {real:#}");
        assert_eq!(
            mock["answer_settings"], real["answer_settings"],
            "{what}: the mock's `answer_settings`"
        );
    }
}

/// A rationale that is only placeholder text, as #336 saw a judge return.
#[cfg(unix)]
const PLACEHOLDER: &str = "duplicate placeholder";

/// A real judgment, the answer a re-asked judge gives.
#[cfg(unix)]
const JUDGMENT: &str = "src/lib.rs holds one comment and it is not a TODO.";

/// The `claude-code` provider's stream-json answer: a passing verdict for
/// `oh_rule` whose rationale is `rationale`.
#[cfg(unix)]
fn provider_answer(rationale: &str) -> String {
    serde_json::json!({
        "type": "result",
        "result": "judged",
        "structured_output": {
            "oh_rule": {
                "name": "oh_rule",
                "rationale": rationale,
                "holds": true,
                "violations": [],
            }
        }
    })
    .to_string()
}

/// What one `llmlint lint` through the released oneharness saw: its exit code
/// and JSON report, how many provider attempts oneharness made, and what each
/// attempt was sent.
#[cfg(unix)]
struct ProviderRun {
    code: Option<i32>,
    report: Value,
    attempts: usize,
    deliveries: Vec<Value>,
}

/// Run the real `llmlint lint` through the released oneharness at the report
/// pin, with only the provider process doubled: a oneharness config, named by
/// llmlint's `oneharness.config`, points `claude-code`'s `bin` at a stand-in
/// that runs that same release as its deterministic responder. The responder
/// answers attempt `n` with `answers[n - 1]` and records every delivery.
#[cfg(unix)]
fn lint_through_the_provider(answers: &[String]) -> ProviderRun {
    use std::os::unix::fs::PermissionsExt;

    let oneharness = report_oneharness();
    let p = Project::new();
    p.write("src/lib.rs", "// one comment\n");
    // `ONEHARNESS_INTERNAL_MOCK_HARNESS` is set only here, in the provider's own
    // environment: in the test's, it would replace the oneharness under test.
    p.write(
        "provider.sh",
        &format!(
            "#!/bin/sh\nONEHARNESS_INTERNAL_MOCK_HARNESS=claude-code exec '{}' \"$@\"\n",
            oneharness.display()
        ),
    );
    let provider = p.path().join("provider.sh");
    fs::set_permissions(&provider, fs::Permissions::from_mode(0o755)).unwrap();
    p.write(
        "harness.toml",
        &format!("[harness.claude-code]\nbin = \"{}\"\n", provider.display()),
    );
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\noneharness:\n  config: [\"harness.toml\"]\n\
             agents:\n  default:\n    harness: claude-code\nrules:\n  \
             - {{ name: oh_rule, description: \"{RULE}\" }}\n"
        ),
    );
    let attempts = p.path().join("attempts");
    fs::write(&attempts, "0").unwrap();
    let deliveries = p.path().join("deliveries.jsonl");

    let mut cmd = Command::cargo_bin("llmlint").unwrap();
    clear_steering_env(&mut cmd);
    isolate_home(&mut cmd, &p);
    cmd.current_dir(p.path())
        .env("LLMLINT_HISTORY_DIR", p.path().join(".llmlint-history"))
        .args(["--format", "json", "--oneharness-bin"])
        .arg(&oneharness)
        .env("MOCK_ATTEMPT_FILE", &attempts)
        .env("MOCK_DELIVERY_FILE", &deliveries);
    for (i, answer) in answers.iter().enumerate() {
        cmd.env(format!("MOCK_STDOUT_{}", i + 1), answer);
    }
    let out = cmd.output().unwrap();
    let report = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "llmlint printed no JSON report ({e})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let attempts = fs::read_to_string(&attempts)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let deliveries = fs::read_to_string(&deliveries)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).expect("a delivery record is JSON"))
        .collect();
    ProviderRun {
        code: out.status.code(),
        report,
        attempts,
        deliveries,
    }
}

/// The outcome the JSON report gives `oh_rule`, or `None` when it reports no
/// verdict for it (an errored judge's rule is counted in `summary.errored`).
#[cfg(unix)]
fn rule_outcome(report: &Value) -> Option<&str> {
    report["rules"]
        .as_array()
        .expect("rules is a list")
        .iter()
        .find(|r| r["name"] == "oh_rule")
        .and_then(|r| r["outcome"].as_str())
}

/// What attempt `n` (1-based) handed the provider on stdin.
#[cfg(unix)]
fn delivered(run: &ProviderRun, n: usize) -> &str {
    run.deliveries[n - 1]["stdin"]
        .as_str()
        .unwrap_or_else(|| panic!("delivery {n} has no stdin: {:#}", run.deliveries[n - 1]))
}

/// A placeholder rationale is refused by the schema llmlint hands the released
/// oneharness: the judge is re-asked with the rejection, and the real judgment
/// it gives the second time is what passes.
#[cfg(unix)]
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn a_placeholder_rationale_is_refused_and_the_re_asked_judgment_passes() {
    let run = lint_through_the_provider(&[provider_answer(PLACEHOLDER), provider_answer(JUDGMENT)]);
    assert_eq!(run.code, Some(0), "{:#}", run.report);
    assert_eq!(rule_outcome(&run.report), Some("pass"), "{:#}", run.report);
    assert_eq!(run.attempts, 2, "the judge was asked twice");
    assert_eq!(run.deliveries.len(), 2);
    let first = delivered(&run, 1);
    assert!(!first.contains("did not conform"), "{first}");
    // The re-ask carries the rejection: the refused placeholder, and the
    // restated schema whose rationale description says why.
    let second = delivered(&run, 2);
    assert!(second.contains("did not conform"), "{second}");
    assert!(
        second.contains(&format!("is not allowed for \"{PLACEHOLDER}\"")),
        "{second}"
    );
    assert!(
        second.contains("is refused: state the judgment itself"),
        "{second}"
    );
}

/// A judge that answers with a placeholder on every attempt ends as a judge
/// error once oneharness's re-asks run out — never a pass.
#[cfg(unix)]
#[test]
#[ignore = "needs the released oneharness; run via `just test-oneharness`"]
fn a_judge_that_keeps_answering_a_placeholder_is_an_error_not_a_pass() {
    // oneharness's default `schema_max_retries` is 2: three attempts in all.
    let answers = vec![provider_answer(PLACEHOLDER); 3];
    let run = lint_through_the_provider(&answers);
    assert_eq!(run.code, Some(2), "{:#}", run.report);
    assert_eq!(run.attempts, 3, "every re-ask was spent");
    assert_eq!(rule_outcome(&run.report), None, "{:#}", run.report);
    assert_eq!(run.report["summary"]["errored"], 1, "{:#}", run.report);
    assert_eq!(run.report["summary"]["passed"], 0, "{:#}", run.report);
    let errors = run.report["errors"].to_string();
    assert!(errors.contains("failed schema validation"), "{errors}");
}

/// `install-oneharness.sh` turns the pin into a directory it deletes and
/// rebuilds, so a pin that is not a plain release version — a path, a range, a
/// word — is refused before anything is created or fetched. Offline: the script
/// stops at the pin check, ahead of any PyPI call.
#[cfg(unix)]
#[test]
fn the_installer_refuses_a_pin_that_is_not_a_release_version() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-oneharness.sh");
    for pin in ["../../elsewhere", "0.14.0/x", ">=0.14", "latest", "0.14.0 "] {
        let root = TempDir::new().unwrap();
        let dir = root.path().join("tests/real-oneharness");
        fs::create_dir_all(&dir).unwrap();
        fs::copy(&script, dir.join("install-oneharness.sh")).unwrap();
        fs::write(
            root.path().join("justfile"),
            format!("oneharness-cli-version := \"{pin}\"\n"),
        )
        .unwrap();
        let out = std::process::Command::new("bash")
            .arg(dir.join("install-oneharness.sh"))
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{pin}: {out:?}");
        assert!(err.contains("not a release version"), "{pin}: {err}");
        assert!(!root.path().join(".dev").exists(), "{pin}: nothing created");
    }
}

/// `install-released.sh` holds its pin to the same: a name it does not install, a
/// missing pin and one that is a path are refused before anything is created.
#[cfg(unix)]
#[test]
fn the_released_tools_installer_refuses_what_is_no_pin_of_its_own() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-released.sh");
    let root = TempDir::new().unwrap();
    let dir = root.path().join("tests/real-oneharness");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(&script, dir.join("install-released.sh")).unwrap();
    fs::write(
        root.path().join("justfile"),
        "rust-version := \"1.80.0\"\nonevcs-cli-version := \"../../elsewhere\"\n",
    )
    .unwrap();
    for (name, why) in [
        ("rust-version", "not a pin this script installs"),
        ("onevcs-cli-version", "not a release version"),
        ("older-llmlint-cli-version", "not a release version"),
    ] {
        let out = std::process::Command::new("bash")
            .arg(dir.join("install-released.sh"))
            .arg(name)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{name}: {out:?}");
        assert!(err.contains(why), "{name}: {err}");
    }
    assert!(!root.path().join(".dev").exists(), "nothing created");
}

/// An install already at the pin is the one used, with no network.
#[cfg(unix)]
#[test]
fn the_released_tools_installer_reuses_an_install_at_the_pin() {
    use std::os::unix::fs::PermissionsExt;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-released.sh");
    let root = TempDir::new().unwrap();
    let dir = root.path().join("tests/real-oneharness");
    let bin = root.path().join(".dev/onevcs-cli-1.2.3/bin");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&bin).unwrap();
    fs::copy(&script, dir.join("install-released.sh")).unwrap();
    fs::write(
        root.path().join("justfile"),
        "onevcs-cli-version := \"1.2.3\"\n",
    )
    .unwrap();
    fs::write(bin.join("onevcs"), "#!/bin/sh\necho onevcs 1.2.3\n").unwrap();
    fs::set_permissions(bin.join("onevcs"), fs::Permissions::from_mode(0o755)).unwrap();
    let out = std::process::Command::new("bash")
        .arg(dir.join("install-released.sh"))
        .arg("onevcs-cli-version")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let printed = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
    assert_eq!(
        printed.canonicalize().unwrap(),
        bin.join("onevcs").canonicalize().unwrap()
    );
}

/// A pin not installed is installed, over whatever another release left there, and
/// each way that can fail is named with what to do. The Python here is a stand-in
/// that does what `venv` and `pip` do, or fails at the step the case names: a real
/// one would reach PyPI, which `just bootstrap` proves on every fresh checkout.
#[cfg(unix)]
#[test]
fn the_released_tools_installer_installs_or_says_what_stopped_it() {
    use std::os::unix::fs::PermissionsExt;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-released.sh");
    let write = |path: &Path, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    for (fails_at, why) in [
        ("nothing", None),
        ("venv", Some("could not create")),
        ("pip", Some("check network access to pypi.org")),
        ("wheel", Some("installed no onevcs")),
        ("python", Some("install Python 3")),
    ] {
        let root = TempDir::new().unwrap();
        let installer = root
            .path()
            .join("tests/real-oneharness/install-released.sh");
        fs::create_dir_all(installer.parent().unwrap()).unwrap();
        fs::copy(&script, &installer).unwrap();
        let pin = "onevcs-cli-version := \"1.2.3\"\n";
        fs::write(root.path().join("justfile"), pin).unwrap();
        // Another release whose version only begins as the pin does.
        let bin = root.path().join(".dev/onevcs-cli-1.2.3/bin/onevcs");
        write(&bin, "#!/bin/sh\necho onevcs 1.2.30\n");
        let tools = root.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        for tool in [
            "dirname", "grep", "head", "cut", "rm", "mkdir", "cp", "chmod",
        ] {
            let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|dir| dir.join(tool))
                .find(|path| path.is_file());
            std::os::unix::fs::symlink(found.unwrap(), tools.join(tool)).unwrap();
        }
        if fails_at != "python" {
            write(
                &tools.join("python3"),
                &format!(
                    "#!/bin/sh\n\
                     case \"$2\" in\n\
                     venv) [ {fails_at} != venv ] || exit 1\n\
                       mkdir -p \"$3/bin\" && cp \"$0\" \"$3/bin/python\" ;;\n\
                     pip) [ {fails_at} != pip ] || exit 1\n\
                       [ {fails_at} != wheel ] || exit 0\n\
                       tool=\"${{0%/python}}/onevcs\"\n\
                       printf '#!/bin/sh\\necho onevcs 1.2.3\\n' >\"$tool\"; chmod +x \"$tool\" ;;\n\
                     esac\n"
                ),
            );
        }
        let bash = std::process::Command::new("sh")
            .args(["-c", "command -v bash"])
            .output()
            .unwrap();
        let bash = String::from_utf8(bash.stdout).unwrap();
        let out = std::process::Command::new(bash.trim())
            .arg(&installer)
            .arg("onevcs-cli-version")
            .env("PATH", &tools)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        match why {
            None => {
                assert!(out.status.success(), "{err}");
                let installed = fs::read_to_string(&bin).unwrap();
                assert!(installed.contains("onevcs 1.2.3\n"), "{installed}");
            }
            Some(why) => {
                assert_eq!(out.status.code(), Some(1), "{fails_at}: {err}");
                assert!(err.contains(why), "{fails_at}: {err}");
                assert!(out.stdout.is_empty(), "{fails_at}: no path is printed");
            }
        }
    }
}

/// The installer's argument names which pin to install, and only the tier's
/// two justfile pins and llmlint-test's `oneharness-version` are installable —
/// any other name is refused before anything is read, created or fetched.
/// Offline, like the pin check above.
#[cfg(unix)]
#[test]
fn the_installer_refuses_a_pin_name_it_does_not_install() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-oneharness.sh");
    let root = TempDir::new().unwrap();
    let dir = root.path().join("tests/real-oneharness");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(&script, dir.join("install-oneharness.sh")).unwrap();
    fs::write(
        root.path().join("justfile"),
        "rust-version := \"1.80.0\"\noneharness-cli-version := \"0.18.0\"\n",
    )
    .unwrap();
    for name in ["rust-version", "../oneharness-cli-version"] {
        let out = std::process::Command::new("bash")
            .arg(dir.join("install-oneharness.sh"))
            .arg(name)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{name:?}: {out:?}");
        assert!(
            err.contains("not a pin this script installs"),
            "{name:?}: {err}"
        );
    }
    // A known pin the justfile lacks names that pin.
    let out = std::process::Command::new("bash")
        .arg(dir.join("install-oneharness.sh"))
        .arg("oneharness-cli-report-version")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        err.contains("no oneharness-cli-report-version pin"),
        "{err}"
    );
    // llmlint-test's pin is read from its own file, and a missing one is named.
    let out = std::process::Command::new("bash")
        .arg(dir.join("install-oneharness.sh"))
        .arg("llmlint-test-oneharness-version")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        err.contains("no version in") && err.contains("llmlint-test/oneharness-version"),
        "{err}"
    );
    assert!(!root.path().join(".dev").exists(), "nothing created");
}

/// llmlint-test's pin is read from `llmlint-test/oneharness-version`: the
/// release it names selects that release's install, which an existing one at
/// the pin satisfies, so this stays offline. A pin in that file that is not a
/// release version is refused naming the file.
#[cfg(unix)]
#[test]
fn the_installer_reads_llmlint_tests_pin_from_its_file() {
    use std::os::unix::fs::PermissionsExt;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-oneharness.sh");
    let root = TempDir::new().unwrap();
    let dir = root.path().join("tests/real-oneharness");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(&script, dir.join("install-oneharness.sh")).unwrap();
    fs::create_dir_all(root.path().join("llmlint-test")).unwrap();
    // The justfile's pins name other releases: the file's pin is the one read.
    fs::write(
        root.path().join("justfile"),
        "oneharness-cli-version := \"0.18.0\"\n",
    )
    .unwrap();
    let install = |version: &str| {
        let bin = root
            .path()
            .join(format!(".dev/oneharness-cli-{version}/bin/oneharness"));
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        fs::write(
            &bin,
            format!("#!/usr/bin/env bash\necho \"oneharness {version}\"\n"),
        )
        .unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        bin
    };
    let wanted = install("0.37.0");
    install("0.18.0");
    // Its wheel is kept too, so the reuse stays offline.
    let wheelhouse = root.path().join(".dev/oneharness-cli-0.37.0/wheelhouse");
    fs::create_dir_all(&wheelhouse).unwrap();
    fs::write(
        wheelhouse.join("oneharness_cli-0.37.0-py3-none-any.whl"),
        "",
    )
    .unwrap();
    let run = || {
        std::process::Command::new("bash")
            .arg(dir.join("install-oneharness.sh"))
            .arg("llmlint-test-oneharness-version")
            .output()
            .unwrap()
    };
    fs::write(
        root.path().join("llmlint-test/oneharness-version"),
        "0.37.0\n",
    )
    .unwrap();
    let out = run();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        wanted.display().to_string()
    );

    // A file that is not exactly one release is refused, never read past.
    for (text, shown) in [
        ("latest\n", "'latest'"),
        ("0.3 7.0\n", "'0.3 7.0'"),
        ("0.37.0\n0.18.0\n", "'0.37.0\n0.18.0'"),
    ] {
        fs::write(root.path().join("llmlint-test/oneharness-version"), text).unwrap();
        let out = run();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{text:?}: {out:?}");
        assert!(
            err.contains(&format!(
                "llmlint-test/oneharness-version is {shown}, not a release version"
            )),
            "{text:?}: {err}"
        );
    }

    // An unreadable file is refused with cat's own error, never reported as
    // empty or missing. Root reads past any mode, so the case needs a user.
    let pin = root.path().join("llmlint-test/oneharness-version");
    fs::write(&pin, "0.37.0\n").unwrap();
    fs::set_permissions(&pin, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&pin).is_err() {
        let out = run();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            err.contains("Permission denied")
                && err.contains("cannot read")
                && !err.contains("no version in"),
            "{err}"
        );
    }
    fs::set_permissions(&pin, fs::Permissions::from_mode(0o644)).unwrap();
}

/// llmlint-test's pin keeps its release's wheel beside the install, for the
/// packaging journey's offline `pip install --no-index`: an install with no
/// wheel downloads it once with the venv's own pip, then reuses it; a failed
/// download is refused naming the next step, with nothing printed on stdout.
/// The venv's python is a stand-in recording what pip was asked.
#[cfg(unix)]
#[test]
fn the_installer_keeps_llmlint_tests_oneharness_wheel_beside_its_install() {
    use std::os::unix::fs::PermissionsExt;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install-oneharness.sh");
    let root = TempDir::new().unwrap();
    let dir = root.path().join("tests/real-oneharness");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(&script, dir.join("install-oneharness.sh")).unwrap();
    fs::create_dir_all(root.path().join("llmlint-test")).unwrap();
    fs::write(
        root.path().join("llmlint-test/oneharness-version"),
        "0.37.0\n",
    )
    .unwrap();
    let venv = root.path().join(".dev/oneharness-cli-0.37.0");
    let executable = |path: &Path, body: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/usr/bin/env bash\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let bin = venv.join("bin/oneharness");
    executable(&bin, "echo 'oneharness 0.37.0'");
    let asked = root.path().join("pip-asked");
    // pip download: record the arguments, write the wheel into --dest.
    executable(
        &venv.join("bin/python"),
        &format!(
            "echo \"$*\" >> '{}'\n\
             [ -n \"${{PIP_FAILS:-}}\" ] && {{ echo 'pip: no network' >&2; exit 1; }}\n\
             while [ $# -gt 0 ]; do [ \"$1\" = --dest ] && {{ mkdir -p \"$2\"; : > \"$2/oneharness_cli-0.37.0-py3-none-any.whl\"; }}; shift; done",
            asked.display()
        ),
    );
    let run = |fails: bool| {
        let mut cmd = std::process::Command::new("bash");
        cmd.arg(dir.join("install-oneharness.sh"))
            .arg("llmlint-test-oneharness-version");
        if fails {
            cmd.env("PIP_FAILS", "1");
        }
        cmd.output().unwrap()
    };

    let out = run(true);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        err.contains("pip: no network")
            && err.contains("could not download the oneharness-cli==0.37.0 wheel")
            && err.contains("re-run just bootstrap"),
        "{err}"
    );
    assert!(out.stdout.is_empty(), "{out:?}");

    let out = run(false);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        bin.display().to_string()
    );
    assert!(venv
        .join("wheelhouse/oneharness_cli-0.37.0-py3-none-any.whl")
        .is_file());
    let wheelhouse = venv.join("wheelhouse");
    assert!(
        fs::read_to_string(&asked).unwrap().lines().last().unwrap()
            == format!(
                "-m pip download --quiet --disable-pip-version-check --only-binary :all: \
                 --dest {} oneharness-cli==0.37.0",
                wheelhouse.display()
            ),
        "{}",
        fs::read_to_string(&asked).unwrap()
    );

    // Kept: a later run neither downloads nor fails without the network.
    fs::remove_file(&asked).unwrap();
    let out = run(true);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(!asked.exists(), "pip was not asked again");
}
