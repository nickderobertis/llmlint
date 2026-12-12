//! The real `llmlint fingerprint` against the released oneharness at the
//! justfile's `oneharness-cli-report-version` pin — the newest release a fresh
//! install of llmlint resolves, whose `oneharness config` report once carried
//! an entry (0.38.2's `answer_settings`) that made every lint exit 2. It needs
//! no network: `just bootstrap` installs that pin under `.dev/`. A missing
//! install is a hard failure, never a skip.

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use tempfile::TempDir;

/// Environment prefixes that steer llmlint or oneharness; every command here
/// starts without any inherited one, so the host never reroutes the judge.
const STEERING_PREFIXES: [&str; 2] = ["LLMLINT_", "ONEHARNESS_"];

/// The value of the justfile's `oneharness-cli-report-version := "x.y.z"` pin.
fn report_pin() -> String {
    let justfile = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../justfile"));
    justfile
        .lines()
        .find_map(|l| {
            l.strip_prefix("oneharness-cli-report-version := \"")?
                .strip_suffix('"')
        })
        .expect("the justfile pins `oneharness-cli-report-version`")
        .to_string()
}

/// The install `just bootstrap` makes of the report pin, checked to be that
/// release.
fn report_oneharness() -> PathBuf {
    let pin = report_pin();
    let venv = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.dev")
        .join(format!("oneharness-cli-{pin}"));
    let bin = [
        venv.join("bin").join("oneharness"),
        venv.join("Scripts").join("oneharness.exe"),
    ]
    .into_iter()
    .find(|b| b.is_file())
    .unwrap_or_else(|| {
        panic!(
            "the released oneharness {pin} is not installed at {}: run `just bootstrap` \
             (or `bash tests/real-oneharness/install-oneharness.sh \
             oneharness-cli-report-version`)",
            venv.display()
        )
    });
    let out = std::process::Command::new(&bin)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| panic!("running {} --version: {e}", bin.display()));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("oneharness {pin}"),
        "{} is not the pinned release",
        bin.display()
    );
    bin
}

/// A judge project: one rule, and a discovered `oneharness.toml` whose model
/// comes from an `extends` parent, so the report carries a sourced chain.
fn project() -> TempDir {
    let dir = TempDir::new().unwrap();
    for (rel, contents) in [
        ("src/lib.rs", "// code\n"),
        (
            "llmlint.yml",
            "version: 1\nfiles:\n  include: [\"src/**\"]\nrules:\n  \
             - { name: oh_rule, description: \"Code has no TODO comments.\" }\n",
        ),
        (
            "oneharness.toml",
            "extends = \"harness/base.toml\"\nmode = \"read-only\"\n",
        ),
        ("harness/base.toml", "model = \"base-model\"\n"),
    ] {
        let p = dir.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contents).unwrap();
    }
    dir
}

/// `llmlint fingerprint` in `dir` against the pinned release, with `extra`
/// flags and `env` added, held to the output contract (exit 0, one line of 64
/// lowercase hex).
fn fingerprint(dir: &Path, extra: &[&str], env: &[(&str, &str)]) -> String {
    let mut cmd = Command::cargo_bin("llmlint").unwrap();
    for (name, _) in std::env::vars_os() {
        if STEERING_PREFIXES
            .iter()
            .any(|p| name.to_string_lossy().starts_with(p))
        {
            cmd.env_remove(&name);
        }
    }
    // An empty home, so the host's own oneharness user config never layers in.
    let home = dir.join(".home");
    fs::create_dir_all(&home).unwrap();
    cmd.current_dir(dir)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env_remove("XDG_CONFIG_HOME")
        .env("LLMLINT_HISTORY_DIR", dir.join(".llmlint-history"))
        .arg("fingerprint")
        .arg("--oneharness-bin")
        .arg(report_oneharness())
        .args(extra)
        .envs(env.iter().copied());
    let out = cmd.assert().success().get_output().stdout.clone();
    let out = String::from_utf8(out).unwrap();
    let digest = out.strip_suffix('\n').expect("one line").to_string();
    assert_eq!(digest.len(), 64, "{out:?}");
    assert!(
        digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "{out:?}"
    );
    digest
}

/// Both digests exit 0 on the pinned release's report, stay stable across two
/// checkouts, and still follow the model the report resolves.
#[test]
fn fingerprint_reads_the_report_release() {
    let a = project();
    let b = project();
    let full = fingerprint(a.path(), &[], &[]);
    let judgment = fingerprint(a.path(), &["--judgment"], &[]);
    assert_ne!(full, judgment, "the two digests hash different material");
    assert_eq!(
        full,
        fingerprint(b.path(), &[], &[]),
        "path-free across checkouts"
    );
    assert_ne!(
        full,
        fingerprint(a.path(), &[], &[("ONEHARNESS_MODEL", "other-model")]),
        "the digest follows the resolved model"
    );
}
