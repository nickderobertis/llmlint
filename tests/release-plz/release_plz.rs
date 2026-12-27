#![cfg(unix)]
//! The pinned release-plz, run for real over a scratch copy of this checkout,
//! versioning each package (llmlint from the root `release-plz.toml`,
//! llmlint-test from `llmlint-test/release-plz.toml`) from its own
//! configuration and commits. `just bootstrap` installs it
//! (`.github/scripts/install-release-plz.sh`, whose journeys are
//! ci-workflows'). Apart from `ci-workflows` so only what these journeys read
//! selects them (this project's `test` inputs), and outside the shell coverage
//! gate, so no other shell edit runs them.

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
    let bin = repo_root().join(format!(".dev/release-plz-{pinned}/release-plz"));
    assert!(
        bin.is_file(),
        "release-plz {pinned} is not installed at {}: run `just bootstrap` (or `bash \
         .github/scripts/install-release-plz.sh`)",
        bin.display()
    );
    bin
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
    let tmp = scratch.join("tmp");
    fs::create_dir_all(&tmp).unwrap();
    clean(Command::new(plz))
        // A canonical TMPDIR: release-plz compares packages it copies there,
        // and through a symlinked one (macOS's /var is /private/var) it takes
        // every package for changed.
        .env("TMPDIR", &tmp)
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
/// change to llmlint's sources or to the UI alone the reverse. A change to an SDK alone
/// releases its own tool. A root configuration naming llmlint-test is refused.
#[test]
fn release_plz_versions_each_package_from_its_own_configuration_and_changes() {
    let plz = release_plz();
    let tmp = tempfile::tempdir().unwrap();
    // Canonical, as release-plz resolves the paths it compares: through a
    // symlinked temporary directory (macOS's /var is /private/var) it takes
    // every package for changed and re-versions llmlint too.
    let scratch = fs::canonicalize(tmp.path()).unwrap();
    let repo = scratch_checkout(&scratch);
    let root_version = version_of(&repo, "Cargo.toml");
    let test_version = version_of(&repo, "llmlint-test/Cargo.toml");
    let root_tag = format!("v{root_version}");
    let test_tag = format!("llmlint-test-v{test_version}");
    let llmlint = |repo: &Path| {
        update(
            &plz,
            repo,
            &scratch,
            "Cargo.toml",
            "release-plz.toml",
            &root_tag,
        )
    };
    let llmlint_test = |repo: &Path| {
        update(
            &plz,
            repo,
            &scratch,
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

    // A change to one SDK alone, which is released with its tool: a version, and a
    // changelog entry of its own, and nothing of the other tool's.
    type Update<'a> = &'a dyn Fn(&Path) -> Output;
    let tools: [(&str, &str, Update, Update); 2] = [
        ("", "llmlint_sdk", &llmlint, &llmlint_test),
        ("llmlint-test/", "llmlint_test_sdk", &llmlint_test, &llmlint),
    ];
    for (at, module, own, other) in tools {
        for sdk in [
            format!("{at}sdks/python/{module}/client.py"),
            format!("{at}sdks/typescript/src/client.ts"),
        ] {
            let text = fs::read_to_string(repo.join(&sdk)).unwrap();
            fs::write(repo.join(&sdk), text + "\n\n").unwrap();
            git(&repo, &["commit", "-qam", "feat(sdks): an SDK probe"]);
            let out = other(&repo);
            assert!(out.status.success(), "{out:?}");
            assert_eq!(changed(&repo), Vec::<String>::new(), "{sdk}");
            let manifest = format!("{at}Cargo.toml");
            let before = version_of(&repo, &manifest);
            let out = own(&repo);
            assert!(out.status.success(), "{out:?}");
            let released = ["CHANGELOG.md", "Cargo.lock", "Cargo.toml"];
            assert_eq!(
                changed(&repo),
                released.map(|file| format!("{at}{file}")),
                "{sdk}"
            );
            assert_ne!(version_of(&repo, &manifest), before, "{sdk}");
            let changelog = fs::read_to_string(repo.join(format!("{at}CHANGELOG.md"))).unwrap();
            assert_eq!(changelog.matches("an SDK probe").count(), 1, "{sdk}");
            git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
        }
    }

    // A change to the UI alone, which is released with llmlint too: with the digest the
    // gate holds to its files, since Cargo packages none of them in llmlint.
    let source = repo.join("llmlint-ui/src/api.rs");
    let text = fs::read_to_string(&source).unwrap();
    fs::write(&source, text + "\n// a probe\n").unwrap();
    let digest = |args: &[&str]| {
        let script = "llmlint-ui/release/inputs.mjs";
        let mut node = clean(Command::new("node"));
        node.arg(script).args(args).current_dir(&repo);
        node.output().unwrap()
    };
    let stale = digest(&["--check"]);
    assert!(!stale.status.success(), "{stale:?}");
    let said = String::from_utf8_lossy(&stale.stderr);
    assert!(
        said.contains("node llmlint-ui/release/inputs.mjs"),
        "{said}"
    );
    assert!(digest(&[]).status.success());
    assert!(digest(&["--check"]).status.success());
    git(&repo, &["commit", "-qam", "feat(ui): a UI probe"]);
    let out = llmlint_test(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(changed(&repo), Vec::<String>::new());
    let out = llmlint(&repo);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(changed(&repo), ["CHANGELOG.md", "Cargo.lock", "Cargo.toml"]);
    let released = version_of(&repo, "Cargo.toml");
    assert_ne!(released, root_version);
    let changelog = fs::read_to_string(repo.join("CHANGELOG.md")).unwrap();
    assert_eq!(changelog.matches("a UI probe").count(), 1);
    // The gate's cargo commands then write that version into the UI's lockfile, which the
    // digest outlives: the release PR changes nothing of the UI's.
    let lock = repo.join("llmlint-ui/Cargo.lock");
    let text = fs::read_to_string(&lock).unwrap();
    let start = text.find("name = \"llmlint\"").unwrap();
    let (before, own) = text.split_at(start);
    let mut lines: Vec<String> = own.lines().map(str::to_string).collect();
    lines[1] = format!("version = \"{released}\"");
    let moved = format!("{before}{}\n", lines.join("\n"));
    assert_ne!(moved, text);
    fs::write(&lock, moved).unwrap();
    let kept = digest(&["--check"]);
    assert!(kept.status.success(), "{kept:?}");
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
