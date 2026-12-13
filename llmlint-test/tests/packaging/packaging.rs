//! llmlint-test's release packages, built and used as a user gets them.
//!
//! `llmlint-test/release/package.sh` builds the host's release archive and
//! `llmlint-test-cli` wheel with the real compiler and maturin (as
//! release-llmlint-test.yml's darwin job does on the Mac), and each is then
//! installed into a clean environment, with no other llmlint or oneharness on
//! PATH, and run against a real git repository: `--version`, `check`, and
//! `run` on one registered case with a `result` and a `rationale` expectation,
//! through the real llmlint and the real oneharness. Only the paid model is
//! stood in: `claude` on PATH is this directory's `claude` script.
//!
//! - The wheel: one `pip install llmlint-test-cli`, resolving llmlint-cli and
//!   oneharness-cli itself, from a local wheelhouse (`--no-index`, so which
//!   llmlint is tested is never left to an index). Its llmlint-cli is this
//!   tree's, built natively with maturin, standing in for the floor release
//!   (labelled the floor while the tree's version is below it, as it is until
//!   that release's PR merges); oneharness-cli is the release whose wheel
//!   `just bootstrap` keeps (`llmlint-test/oneharness-version`), so the
//!   journey never reaches PyPI.
//! - The archive: unpacked alone, it names the missing llmlint and how to
//!   install it; after the README's install (`pip install llmlint-cli`) it
//!   checks and runs the same case.
//!
//! Unix only: package.sh builds the Linux and macOS packages.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../../tests/release-packaging/build_lock.rs"]
mod build_lock;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("reading {rel}: {e}"))
}

/// `key = "value"` from the first line of `text` that starts with `key =`.
fn quoted(text: &str, key: &str, origin: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("{key} = \"")))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("{origin} has no {key}"))
        .to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Run `cmd`, failing with everything it printed unless it succeeds.
fn ok(cmd: &mut Command) -> Output {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("running {cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?} failed ({}):\n{}\n{}",
        out.status,
        text(&out.stdout),
        text(&out.stderr)
    );
    out
}

/// Parse `a.b.c` into a comparable triple.
fn semver(v: &str) -> (u64, u64, u64) {
    let mut parts = v.split('.').map(|p| p.parse::<u64>().unwrap());
    (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    )
}

fn host_target() -> String {
    let out = ok(Command::new("rustc").arg("-vV"));
    text(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .unwrap()
        .to_string()
}

/// The one file in `dir` whose name starts with `prefix` and ends with `suffix`.
fn only(dir: &Path, prefix: &str, suffix: &str) -> PathBuf {
    let found: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "{prefix}*{suffix} in {}: {found:?}",
        dir.display()
    );
    found.into_iter().next().unwrap()
}

/// Relabel the wheel at `wheel` (distribution `dist`, version `from`) as
/// version `to`, in `out`: its file name, dist-info directory, METADATA and
/// RECORD hashes, with the binary inside untouched.
fn relabel_wheel(wheel: &Path, dist: &str, from: &str, to: &str, out: &Path) -> PathBuf {
    let name = wheel.file_name().unwrap().to_string_lossy().into_owned();
    let target = out.join(name.replacen(&format!("{dist}-{from}-"), &format!("{dist}-{to}-"), 1));
    ok(Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(
            r#"
import base64, hashlib, re, sys, zipfile
src, dst, dist, old, new = sys.argv[1:]
old_info, new_info = f'{dist}-{old}.dist-info/', f'{dist}-{new}.dist-info/'
entries = []
with zipfile.ZipFile(src) as z:
    for info in z.infolist():
        data = z.read(info)
        name = info.filename.replace(old_info, new_info, 1)
        if name == new_info + 'METADATA':
            data = re.sub(rb'^Version: .*$', f'Version: {new}'.encode(), data, count=1, flags=re.M)
        entries.append((info, name, data))
record = []
for _, name, data in entries:
    if name == new_info + 'RECORD':
        continue
    digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b'=').decode()
    record.append(f'{name},sha256={digest},{len(data)}')
record.append(new_info + 'RECORD,,')
with zipfile.ZipFile(dst, 'w', zipfile.ZIP_DEFLATED) as z:
    for info, name, data in entries:
        info.filename = name
        if name == new_info + 'RECORD':
            data = ('\n'.join(record) + '\n').encode()
        z.writestr(info, data)
"#,
        )
        .arg(wheel)
        .arg(&target)
        .arg(dist)
        .arg(from)
        .arg(to));
    target
}

/// A fresh virtual environment at `dir`, returning its `bin`.
fn venv(dir: &Path) -> PathBuf {
    ok(Command::new("python3").args(["-I", "-m", "venv"]).arg(dir));
    dir.join("bin")
}

/// `pip install --no-index` of `what` into the environment at `bin`, from
/// the `wheels` directories only: pip resolves the dependencies itself.
fn pip_install(bin: &Path, wheels: &[&Path], what: &str) {
    let mut cmd = Command::new(bin.join("python"));
    cmd.args([
        "-I",
        "-m",
        "pip",
        "install",
        "--quiet",
        "--no-index",
        "--disable-pip-version-check",
    ]);
    for dir in wheels {
        cmd.arg("--find-links").arg(dir);
    }
    ok(cmd.arg(what));
}

/// The scratch of one journey: a git repository with one rule, one registered
/// case and its expectations; a HOME; the stand-in model and its call log; and
/// a tools directory holding only git and python3, so nothing else of the host
/// (no llmlint, oneharness or claude) is on PATH.
struct Scenario {
    dir: PathBuf,
}

impl Scenario {
    fn new(dir: &Path) -> Self {
        let s = Scenario {
            dir: dir.to_path_buf(),
        };
        for d in ["repo", "home", "tools", "model"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for tool in ["git", "python3"] {
            let found = ok(Command::new("sh").args(["-c", &format!("command -v {tool}")]));
            let path = text(&found.stdout).trim().to_string();
            symlink(path, dir.join("tools").join(tool)).unwrap();
        }
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("claude"),
            dir.join("model/claude"),
        )
        .unwrap();
        s.git(&["init", "-q", "-b", "main"]);
        s.git(&["config", "user.email", "packaging@example.com"]);
        s.git(&["config", "user.name", "packaging"]);
        s.git(&["config", "commit.gpgsign", "false"]);
        s.write(
            "llmlint.yml",
            "version: 1\nfiles:\n  include: [\"**\"]\nrules:\n  \
             - { name: small_functions, description: \"Functions are small.\", rationale: true }\n",
        );
        s.write("oneharness.toml", "harnesses = [\"claude-code\"]\n");
        s.write("lib.rs", "fn a() {}\n");
        s.commit("chore: start");
        s.write("lib.rs", "fn a() {}\nfn b() {\n    let _ = 1;\n}\n");
        s.commit("feat: add b");
        s
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn write(&self, rel: &str, body: &str) {
        fs::write(self.repo().join(rel), body).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let out = ok(Command::new("git")
            .args(args)
            .current_dir(self.repo())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", self.dir.join("home")));
        text(&out.stdout).trim().to_string()
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// The stand-in model's calls so far.
    fn model_calls(&self) -> usize {
        fs::read_to_string(self.dir.join("model.log"))
            .map(|l| l.lines().count())
            .unwrap_or(0)
    }

    /// `program` with `args` in the repository, with nothing of this process's
    /// environment: PATH is `path` then the stand-in model and the tools.
    fn run(&self, program: &Path, args: &[&str], path: &[&Path]) -> Output {
        let mut dirs: Vec<PathBuf> = path.iter().map(|p| p.to_path_buf()).collect();
        dirs.extend([self.dir.join("model"), self.dir.join("tools")]);
        Command::new(program)
            .args(args)
            .current_dir(self.repo())
            .env_clear()
            .env("PATH", std::env::join_paths(&dirs).unwrap())
            .env("HOME", self.dir.join("home"))
            .env("TMPDIR", &self.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("FAKE_CLAUDE_LOG", self.dir.join("model.log"))
            .output()
            .unwrap()
    }
}

/// Register the scenario's last commit with `llmlint-test register`, then give
/// the case its expectations: llmlint passes the rule, and its rationale says
/// what the stand-in model's rationale says.
fn register(s: &Scenario, llmlint_test: &Path, path: &[&Path]) {
    let out = s.run(llmlint_test, &["register", "HEAD"], path);
    assert!(
        out.status.success(),
        "register: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    let cases = s.repo().join("llmlint-tests/cases.yaml");
    let body = fs::read_to_string(&cases).unwrap();
    assert!(body.contains("  expect: []\n"), "{body}");
    fs::write(
        &cases,
        body.replace(
            "  expect: []\n",
            "  expect:\n  - { rule: small_functions, result: pass }\n  \
             - { rule: small_functions, rationale: \"gives the stand-in model's text\" }\n",
        ),
    )
    .unwrap();
    s.commit("test: register feat: add b");
}

/// `check` reports the case ready, and `run` passes it, having asked the
/// model twice: llmlint's judge, then llmlint-test's rationale judge.
fn check_and_run(s: &Scenario, llmlint_test: &Path, path: &[&Path]) {
    let check = s.run(llmlint_test, &["check"], path);
    assert!(
        check.status.success(),
        "check: {}{}",
        text(&check.stdout),
        text(&check.stderr)
    );
    assert!(
        text(&check.stdout).contains("1 ready, 0 refused"),
        "{}",
        text(&check.stdout)
    );
    eprintln!("$ llmlint-test check\n{}", text(&check.stdout));
    let before = s.model_calls();
    let run = s.run(llmlint_test, &["run"], path);
    let stdout = text(&run.stdout);
    eprintln!("$ llmlint-test run\n{stdout}");
    assert!(run.status.success(), "run: {stdout}{}", text(&run.stderr));
    assert!(stdout.contains("PASS feat-add-b"), "{stdout}");
    assert!(
        stdout.contains("ok small_functions: rationale:"),
        "{stdout}"
    );
    assert!(stdout.contains("1 passed, 0 failed"), "{stdout}");
    assert_eq!(s.model_calls() - before, 2, "{stdout}");
}

#[test]
fn the_release_archive_and_wheel_install_cleanly_and_test_a_rule() {
    let root = repo_root();
    let _build_lock = build_lock::packaging_build_lock(&root);
    let target = host_target();
    let version = quoted(
        &read("llmlint-test/Cargo.toml"),
        "version",
        "llmlint-test/Cargo.toml",
    );
    let tag = format!("llmlint-test-v{version}");
    let floor = read("llmlint-test/pyproject.toml")
        .split("\"llmlint-cli>=")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("llmlint-test/pyproject.toml depends on llmlint-cli>=<floor>")
        .to_string();
    let llmlint_version = quoted(&read("Cargo.toml"), "version", "Cargo.toml");
    let scratch = tempfile::tempdir().unwrap();
    let scratch = scratch.path();

    // The release packages, as release-llmlint-test.yml builds them.
    let dist = scratch.join("dist");
    ok(Command::new("bash")
        .arg("llmlint-test/release/package.sh")
        .arg(&dist)
        .arg(&target)
        .current_dir(&root)
        .env("GITHUB_REF_NAME", &tag));
    let stem = format!("{tag}-{target}");
    ok(Command::new("shasum")
        .args(["-a", "256", "-c"])
        .arg(format!("{stem}.sha256"))
        .current_dir(&dist));
    let archive = dist.join(format!("{stem}.tar.gz"));
    only(&dist, &format!("llmlint_test_cli-{version}-"), ".whl");

    // The wheelhouse: this tree's llmlint-cli (labelled the floor while the
    // tree is below it) and the oneharness-cli it depends on.
    let built = scratch.join("llmlint-wheel");
    ok(Command::new("maturin")
        .args(["build", "--release", "--locked", "--out"])
        .arg(&built)
        .current_dir(&root));
    let wheels = scratch.join("wheels");
    fs::create_dir(&wheels).unwrap();
    let llmlint_wheel = only(&built, &format!("llmlint_cli-{llmlint_version}-"), ".whl");
    if semver(&llmlint_version) < semver(&floor) {
        relabel_wheel(
            &llmlint_wheel,
            "llmlint_cli",
            &llmlint_version,
            &floor,
            &wheels,
        );
    } else {
        fs::copy(
            &llmlint_wheel,
            wheels.join(llmlint_wheel.file_name().unwrap()),
        )
        .unwrap();
    }
    // oneharness-cli is the release `just bootstrap` keeps the wheel of
    // (llmlint-test/oneharness-version), so this journey never reaches PyPI.
    let oneharness = read("llmlint-test/oneharness-version").trim().to_string();
    let kept = root.join(format!(".dev/oneharness-cli-{oneharness}/wheelhouse"));
    assert!(
        kept.is_dir(),
        "no oneharness-cli {oneharness} wheel kept at {}: run `just bootstrap`",
        kept.display()
    );
    let wheel = only(&kept, &format!("oneharness_cli-{oneharness}-"), ".whl");
    fs::copy(&wheel, wheels.join(wheel.file_name().unwrap())).unwrap();
    let env = venv(&scratch.join("wheel-env"));

    // The wheel: one pip install brings llmlint-test, llmlint and oneharness.
    let s = Scenario::new(&scratch.join("run"));
    pip_install(&env, &[&wheels, &dist], "llmlint-test-cli");
    for program in ["llmlint-test", "llmlint", "oneharness"] {
        assert!(
            env.join(program).is_file(),
            "the wheel install has no {program}"
        );
    }
    let llmlint_test = env.join("llmlint-test");
    eprintln!(
        "wheel environment: pip install llmlint-test-cli from {}",
        wheels.display()
    );
    let out = s.run(&llmlint_test, &["--version"], &[&env]);
    eprintln!("$ llmlint-test --version\n{}", text(&out.stdout));
    assert_eq!(text(&out.stdout).trim(), format!("llmlint-test {version}"));
    let out = s.run(&env.join("llmlint"), &["--version"], &[&env]);
    assert_eq!(
        text(&out.stdout).trim(),
        format!("llmlint {llmlint_version}"),
        "this tree's llmlint"
    );
    register(&s, &llmlint_test, &[&env]);
    check_and_run(&s, &llmlint_test, &[&env]);

    // The archive, unpacked on its own, over the same repository and case:
    // llmlint is missing, and named with how to install it.
    let unpacked = scratch.join("archive");
    fs::create_dir(&unpacked).unwrap();
    ok(Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&unpacked));
    let llmlint_test = unpacked.join("llmlint-test");
    let out = s.run(&llmlint_test, &["--version"], &[&unpacked]);
    eprintln!(
        "archive: {}\n$ llmlint-test --version\n{}",
        archive.display(),
        text(&out.stdout)
    );
    assert_eq!(text(&out.stdout).trim(), format!("llmlint-test {version}"));
    let out = s.run(&llmlint_test, &["check"], &[&unpacked]);
    let stderr = text(&out.stderr);
    eprintln!(
        "$ llmlint-test check (archive alone, exit {:?})\n{stderr}",
        out.status.code()
    );
    assert_eq!(out.status.code(), Some(2), "{}{stderr}", text(&out.stdout));
    assert!(
        stderr.contains("cannot find llmlint: no `llmlint` is on PATH or beside llmlint-test"),
        "{stderr}"
    );
    assert!(stderr.contains("pip install llmlint-cli"), "{stderr}");

    // The README's install for the archive: `pip install llmlint-cli`.
    let env = venv(&scratch.join("archive-env"));
    pip_install(&env, &[&wheels], "llmlint-cli");
    eprintln!("archive + `pip install llmlint-cli`:");
    check_and_run(&s, &llmlint_test, &[&unpacked, &env]);
}
