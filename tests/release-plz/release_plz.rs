#![cfg(unix)]
//! The pinned release-plz, run for real: its installer
//! (`.github/scripts/install-release-plz.sh`, which `just bootstrap` runs) on
//! every path but a real download, and the release-plz it installed over a
//! scratch copy of this checkout, versioning each package (llmlint from the
//! root `release-plz.toml`, llmlint-test from `llmlint-test/release-plz.toml`)
//! from its own configuration and commits. Apart from `ci-workflows` so only
//! what these journeys read selects them (this project's `test` inputs).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate lives two levels below the repository root")
        .to_path_buf()
}

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

fn workflow(name: &str) -> Value {
    serde_saphyr::from_str(&read(&format!(".github/workflows/{name}"))).unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = clean(Command::new("git"))
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// No inherited git repository selection or Actions variable leaks into a
/// scratch run.
fn clean(mut cmd: Command) -> Command {
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy();
        if key.starts_with("GIT_") || key.starts_with("GITHUB_") || key == "RUNNER_TEMP" {
            cmd.env_remove(&name);
        }
    }
    cmd
}

/// The release-plz release-plz.yml pins, as `just bootstrap` installs it.
fn release_plz() -> PathBuf {
    let pinned = workflow("release-plz.yml")["env"]["RELEASE_PLZ_VERSION"]
        .as_str()
        .expect("release-plz.yml pins RELEASE_PLZ_VERSION")
        .to_string();
    let installer = read(".github/scripts/install-release-plz.sh");
    assert!(
        installer.contains(&format!("readonly VERSION=\"{pinned}\"")),
        "install-release-plz.sh must install release-plz.yml's pin {pinned}"
    );
    let bin = repo_root().join(format!(".dev/release-plz-{pinned}/release-plz"));
    assert!(
        bin.is_file(),
        "release-plz {pinned} is not installed at {}: run `just bootstrap` (or `bash \
         .github/scripts/install-release-plz.sh`)",
        bin.display()
    );
    bin
}

/// `.github/scripts/install-release-plz.sh`, run as `just bootstrap` runs it,
/// from a copy laid out as in a checkout so it installs under a scratch
/// `.dev/`. `uname` and `curl` are stand-ins first on PATH: the host it names
/// and the bytes the download returns are the inputs under test.
fn install_release_plz(root: &Path, uname: &str, curl: &str) -> Output {
    install_release_plz_with(root, &[("uname", uname), ("curl", curl)])
}

/// [`install_release_plz`] with `stubs` (name, body) first on PATH.
fn install_release_plz_with(root: &Path, stubs_: &[(&str, &str)]) -> Output {
    use std::os::unix::fs::PermissionsExt;
    let scripts = root.join(".github/scripts");
    let stubs = root.join("stubs");
    for dir in [&scripts, &stubs] {
        fs::create_dir_all(dir).unwrap();
    }
    let script = scripts.join("install-release-plz.sh");
    fs::write(&script, read(".github/scripts/install-release-plz.sh")).unwrap();
    for (name, body) in stubs_ {
        let stub = stubs.join(name);
        fs::write(&stub, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(stubs).chain(std::env::split_paths(&path))).unwrap();
    clean(Command::new("bash"))
        .arg(&script)
        .env("PATH", path)
        .env("TMPDIR", root)
        .output()
        .unwrap()
}

/// Every refusal of the release-plz installer, and its reuse: an install at
/// the pin is reused, a host with no pinned build exits 3 (which
/// `just bootstrap` accepts), and a failed command or a download whose
/// SHA-256 is not the pin exits 1, naming the next step, and installs
/// nothing.
#[test]
fn install_release_plz_reuses_its_pin_and_refuses_what_it_cannot_install() {
    let installer = read(".github/scripts/install-release-plz.sh");
    let version = installer
        .lines()
        .find_map(|l| l.strip_prefix("readonly VERSION=\""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("the installer pins VERSION");
    let linux = "case \"$1\" in -s) echo Linux ;; -m) echo x86_64 ;; esac";
    let said = |out: &Output| String::from_utf8_lossy(&out.stderr).to_string();
    let bin = |root: &Path| root.join(format!(".dev/release-plz-{version}/release-plz"));

    let root = tempfile::tempdir().unwrap();
    let out = install_release_plz(
        root.path(),
        "case \"$1\" in -s) echo Plan9 ;; -m) echo mips ;; esac",
        "exit 1",
    );
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(
        said(&out).contains("no pinned release-plz build for Plan9-mips"),
        "{out:?}"
    );
    assert!(out.stdout.is_empty() && !bin(root.path()).exists());
    let out = install_release_plz(root.path(), "exit 1", "exit 1");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said(&out).contains("install-release-plz: failed (above)"),
        "{out:?}"
    );
    // A failed `uname -s` is a failure, never an unsupported host, even when
    // `uname -m` answers.
    let out = install_release_plz(
        root.path(),
        "case \"$1\" in -s) exit 1 ;; -m) echo x86_64 ;; esac",
        "exit 1",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said(&out).contains("install-release-plz: failed (above)"),
        "{out:?}"
    );

    let out = install_release_plz(
        root.path(),
        linux,
        "echo 'curl: (6) no network' >&2; exit 6",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said(&out).contains("curl: (6) no network")
            && said(&out).contains("failed (above); nothing was installed")
            && said(&out).contains("re-run just bootstrap"),
        "{out:?}"
    );

    // The download's bytes are not the pinned archive.
    let out = install_release_plz(
        root.path(),
        linux,
        "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && echo tampered > \"$2\"; shift; done",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said(&out).contains("not the pinned") && said(&out).contains("nothing was installed"),
        "{out:?}"
    );
    assert!(!bin(root.path()).exists());

    // An install at the pin is reused without a download.
    fs::create_dir_all(bin(root.path()).parent().unwrap()).unwrap();
    fs::write(bin(root.path()), "").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(bin(root.path()), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = install_release_plz(root.path(), "exit 1", "exit 1");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        bin(root.path()).to_str().unwrap()
    );
}

/// A download whose SHA-256 is the pin is unpacked and installed: the
/// installer prints the installed binary's path, the binary there runs, and
/// the download's scratch directory is gone. `sha256sum` answers the pin for
/// the archive `curl` returns, since no archive built here can hash to the
/// real release's pinned digest.
#[test]
fn install_release_plz_installs_a_download_whose_digest_is_the_pin() {
    let installer = read(".github/scripts/install-release-plz.sh");
    let version = installer
        .lines()
        .find_map(|l| l.strip_prefix("readonly VERSION=\""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("the installer pins VERSION");
    let pin = installer
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("Linux-x86_64) target=x86_64-unknown-linux-gnu sum=")
        })
        .and_then(|l| l.split_whitespace().next())
        .expect("the installer pins the Linux x86_64 build");

    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("stage");
    fs::create_dir_all(&stage).unwrap();
    fs::write(
        stage.join("release-plz"),
        format!("#!/bin/sh\necho \"release-plz {version}\"\n"),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(stage.join("release-plz"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let archive = root.path().join("release-plz.tar.gz");
    let tar = Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .args(["-C", stage.to_str().unwrap(), "release-plz"])
        .output()
        .unwrap();
    assert!(tar.status.success(), "{tar:?}");

    let curl = format!(
        "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && cp '{}' \"$2\"; shift; done",
        archive.display()
    );
    let sha256sum = format!("echo '{pin}  '\"$1\"");
    let out = install_release_plz_with(
        root.path(),
        &[
            (
                "uname",
                "case \"$1\" in -s) echo Linux ;; -m) echo x86_64 ;; esac",
            ),
            ("curl", &curl),
            ("sha256sum", &sha256sum),
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let bin = root
        .path()
        .join(format!(".dev/release-plz-{version}/release-plz"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        bin.to_str().unwrap(),
        "{out:?}"
    );
    let ran = Command::new(&bin).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        format!("release-plz {version}\n"),
        "{ran:?}"
    );
    // Only the installed binary, the stand-ins and the fixture remain: the
    // download's scratch directory is removed.
    let mut left: Vec<String> = fs::read_dir(root.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [".dev", ".github", "release-plz.tar.gz", "stage", "stubs"],
        "{out:?}"
    );
}

/// A scratch git repository holding this checkout's files (tracked and
/// unignored, as committed or not), committed once and tagged as both
/// packages' current versions have been released.
fn scratch_checkout(dir: &Path) -> PathBuf {
    let repo = dir.join("repo");
    fs::create_dir(&repo).unwrap();
    let files = clean(Command::new("git"))
        .args(["ls-files", "-co", "--exclude-standard", "-z"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(files.status.success(), "{files:?}");
    for file in files.stdout.split(|b| *b == 0).filter(|f| !f.is_empty()) {
        let rel = std::str::from_utf8(file).unwrap();
        let from = repo_root().join(rel);
        let Ok(meta) = fs::symlink_metadata(&from) else {
            continue;
        };
        let to = repo.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        if meta.file_type().is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(&from).unwrap(), &to).unwrap();
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "t@t.t"]);
    git(&repo, &["config", "user.name", "t"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "chore: base"]);
    for (manifest, prefix) in [
        ("Cargo.toml", "v"),
        ("llmlint-test/Cargo.toml", "llmlint-test-v"),
    ] {
        git(
            &repo,
            &["tag", &format!("{prefix}{}", version_of(&repo, manifest))],
        );
    }
    repo
}

fn version_of(repo: &Path, manifest: &str) -> String {
    let doc: toml::Value =
        toml::from_str(&fs::read_to_string(repo.join(manifest)).unwrap()).unwrap();
    doc["package"]["version"].as_str().unwrap().to_string()
}

/// `release-plz update` for one package's workspace, baselined at its newest
/// tag (as release-plz.yml's baseline steps do).
fn update(
    plz: &Path,
    repo: &Path,
    scratch: &Path,
    manifest: &str,
    config: &str,
    tag: &str,
) -> Output {
    let baseline = scratch.join(format!("baseline-{tag}"));
    if !baseline.exists() {
        git(
            repo,
            &[
                "worktree",
                "add",
                "-q",
                "--detach",
                baseline.to_str().unwrap(),
                tag,
            ],
        );
    }
    clean(Command::new(plz))
        .args(["update", "--manifest-path", manifest, "--config", config])
        .arg("--registry-manifest-path")
        .arg(baseline.join(manifest))
        .current_dir(repo)
        .output()
        .unwrap()
}

// llmlint: ignore-block[shell_test_tiers_stay_split] only the real release-plz can show it accepts each package's configuration against its own workspace; the pinned binary is installed once by `just bootstrap`, and this journey runs it offline over a local scratch repository, reaching no network, and only an edit to the release files this project names as inputs runs it
/// The real, pinned release-plz accepts each package's configuration against
/// its own workspace and versions only the package a change touches: a change
/// only under llmlint-test/ gives no new llmlint version (nor changelog
/// entry) and a new llmlint-test one in llmlint-test/CHANGELOG.md, and a
/// change to llmlint's sources the reverse. A root configuration naming
/// llmlint-test is refused.
#[test]
fn release_plz_versions_each_package_from_its_own_configuration_and_changes() {
    let plz = release_plz();
    let scratch = tempfile::tempdir().unwrap();
    let repo = scratch_checkout(scratch.path());
    let root_version = version_of(&repo, "Cargo.toml");
    let test_version = version_of(&repo, "llmlint-test/Cargo.toml");
    let root_tag = format!("v{root_version}");
    let test_tag = format!("llmlint-test-v{test_version}");
    let llmlint = |repo: &Path| {
        update(
            &plz,
            repo,
            scratch.path(),
            "Cargo.toml",
            "release-plz.toml",
            &root_tag,
        )
    };
    let llmlint_test = |repo: &Path| {
        update(
            &plz,
            repo,
            scratch.path(),
            "llmlint-test/Cargo.toml",
            "llmlint-test/release-plz.toml",
            &test_tag,
        )
    };
    let changed = |repo: &Path| -> Vec<String> {
        let mut files: Vec<String> = git(repo, &["diff", "--name-only", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect();
        files.extend(
            git(repo, &["ls-files", "-o", "--exclude-standard"])
                .lines()
                .map(str::to_string),
        );
        files
    };

    // Nothing since either release: both configurations are accepted and
    // neither package moves.
    for out in [llmlint(&repo), llmlint_test(&repo)] {
        assert!(out.status.success(), "{out:?}");
    }
    assert_eq!(changed(&repo), Vec::<String>::new());

    // A change only under llmlint-test/.
    fs::write(
        repo.join("llmlint-test/src/lib.rs"),
        fs::read_to_string(repo.join("llmlint-test/src/lib.rs")).unwrap() + "\n// a probe\n",
    )
    .unwrap();
    git(&repo, &["commit", "-qam", "feat(llmlint-test): a probe"]);
    let out = llmlint(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        changed(&repo),
        Vec::<String>::new(),
        "llmlint is not re-versioned"
    );
    let out = llmlint_test(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        changed(&repo),
        [
            "llmlint-test/CHANGELOG.md",
            "llmlint-test/Cargo.lock",
            "llmlint-test/Cargo.toml"
        ]
    );
    assert_ne!(version_of(&repo, "llmlint-test/Cargo.toml"), test_version);
    assert_eq!(version_of(&repo, "Cargo.toml"), root_version);
    assert!(fs::read_to_string(repo.join("llmlint-test/CHANGELOG.md"))
        .unwrap()
        .contains("a probe"));
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);

    // A change to llmlint's own sources.
    fs::write(
        repo.join("src/main.rs"),
        fs::read_to_string(repo.join("src/main.rs")).unwrap() + "\n// a probe\n",
    )
    .unwrap();
    git(&repo, &["commit", "-qam", "feat: a root probe"]);
    let out = llmlint_test(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        changed(&repo),
        Vec::<String>::new(),
        "llmlint-test is not re-versioned"
    );
    let out = llmlint(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(changed(&repo), ["CHANGELOG.md", "Cargo.lock", "Cargo.toml"]);
    assert!(fs::read_to_string(repo.join("CHANGELOG.md"))
        .unwrap()
        .contains("a root probe"));
    git(&repo, &["checkout", "-q", "--", "."]);

    // The root configuration may not name llmlint-test.
    let config = repo.join("release-plz.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap()
            + "\n[[package]]\nname = \"llmlint-test\"\nrelease = false\n",
    )
    .unwrap();
    let out = llmlint(&repo);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("not present in the workspace: `llmlint-test`"),
        "{out:?}"
    );
}
// llmlint: ignore-end[shell_test_tiers_stay_split]
