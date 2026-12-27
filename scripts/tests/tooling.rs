//! Journeys over the repository's own tooling scripts (`scripts/`): the pinned
//! actionlint installer and the workflow lint that runs it, the dev-environment
//! readiness check, and the agent command allowlist held to the justfile. Each
//! drives the real script the way `just`, `scripts/setup.sh`, or CI runs it, with
//! only the host's OS/CPU, the release server, and third-party binaries stood in.
//! This is the `repo-tooling` project's `test` target.

// llmlint: ignore-file[shell_test_tiers_stay_split] every journey here is offline and hermetic: installers fetch stand-in releases over file:// into scratch directories, and the only host tools used (just, curl, tar, unzip, install, sha256sum) are the gate's own required tools or the base system's, so no journey reaches a network or installs a real version; they exercise only the scripts this project owns, so a separate project would be selected by exactly the same edits

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
#[cfg(unix)]
use tempfile::TempDir;

/// The repository root: this crate's manifest sits one level below it, and
/// every path these journeys read or drive is relative to the root.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate lives one level below the repository root")
        .to_path_buf()
}

#[cfg(unix)]
/// Drop every inherited `GIT_*` variable from a command: git's
/// repository-selection variables outrank `-C`, and the repository's own gate
/// runs inside a `pre-push` hook that exports `GIT_DIR` for its own repository.
fn clear_git_env(cmd: &mut std::process::Command) {
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&name);
        }
    }
}

#[cfg(unix)]
/// A throwaway directory with helpers to write files into it.
struct Project {
    dir: TempDir,
}

#[cfg(unix)]
impl Project {
    fn new() -> Self {
        Project {
            dir: TempDir::new().unwrap(),
        }
    }
    fn path(&self) -> &Path {
        self.dir.path()
    }
    fn write(&self, rel: &str, contents: &str) -> &Self {
        let p = self.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contents).unwrap();
        self
    }
}

#[test]
fn allowlisted_just_commands_are_declared_recipes() {
    // `.claude/settings.json` pre-approves routine recipes by name; a renamed or
    // removed recipe would leave a grant for a command that no longer exists (and
    // re-prompt for the one that replaced it).
    let root = repo_root();
    let out = std::process::Command::new("just")
        .arg("--summary")
        .current_dir(&root)
        .output()
        .expect("`just` is a required dev tool (see scripts/setup-lib.sh)");
    assert!(out.status.success(), "{out:?}");
    let summary = String::from_utf8_lossy(&out.stdout);
    let recipes: Vec<&str> = summary.split_whitespace().collect();
    let settings: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/settings.json")).unwrap())
            .unwrap();
    let granted: Vec<&str> = settings["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str()?.strip_prefix("Bash(just "))
        .map(|rest| rest.split([')', ':', ' ']).next().unwrap())
        .collect();
    assert!(granted.contains(&"lint-workflows"), "{granted:?}");
    for recipe in granted {
        assert!(
            recipes.contains(&recipe),
            ".claude/settings.json grants `just {recipe}`, which the justfile does not declare"
        );
    }
}

/// The SHA-256 of a file as lowercase hex, computed the way the script does.
#[cfg(unix)]
fn sha256_hex(path: &Path) -> String {
    let out = std::process::Command::new("sha256sum")
        .arg(path)
        .output()
        .or_else(|_| {
            std::process::Command::new("shasum")
                .args(["-a", "256"])
                .arg(path)
                .output()
        })
        .expect("a sha256 tool");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

// llmlint: ignore-block[e2e_not_mocked] the real scripts run with real curl/tar/install/bash; a test cannot own the host's OS/CPU, rhysd's release server, or a second actionlint release, so only `uname`, the release tree, and (for the version/exit-code journeys) the actionlint binary are stood in
/// Read from the justfile, as both scripts do, so these journeys follow a pin
/// bump instead of going stale.
#[cfg(unix)]
fn actionlint_version() -> String {
    let justfile = fs::read_to_string(repo_root().join("justfile")).unwrap();
    justfile
        .lines()
        .find_map(|l| l.strip_prefix("actionlint-version := "))
        .expect("the justfile pins actionlint-version")
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Every asset `scripts/install-actionlint.sh` can choose, as the `uname -s` /
/// `uname -m` answer that selects it plus its `<os>_<arch>` suffix — read from the
/// script's `case` arms, so the journeys follow its platform matrix instead of
/// restating it.
#[cfg(unix)]
fn actionlint_installable_assets() -> Vec<(String, String, String)> {
    let script = fs::read_to_string(repo_root().join("scripts/install-actionlint.sh")).unwrap();
    let arms = |var: &str| -> Vec<(String, String)> {
        let needle = format!(") {var}=\"");
        script
            .lines()
            .filter_map(|l| l.split_once(&needle))
            .map(|(pattern, rest)| {
                let uname = pattern.split('|').next().unwrap().trim().to_string();
                (uname, rest.split('"').next().unwrap().to_string())
            })
            .collect()
    };
    let (oses, arches) = (arms("asset_os"), arms("asset_arch"));
    assert!(
        !oses.is_empty() && !arches.is_empty(),
        "no platform arms read"
    );
    oses.iter()
        .flat_map(|(s, os)| {
            arches
                .iter()
                .map(move |(m, arch)| (s.clone(), m.clone(), format!("{os}_{arch}")))
        })
        .collect()
}

#[cfg(unix)]
fn write_exe(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// `PATH` with `dir` in front and every directory holding an `actionlint`
/// removed, so a journey controls exactly which actionlint (if any) is found.
#[cfg(unix)]
fn path_without_actionlint(dir: &Path) -> String {
    let mut parts = vec![dir.display().to_string()];
    parts.extend(
        std::env::var("PATH")
            .unwrap_or_default()
            .split(':')
            .filter(|d| !d.is_empty() && !Path::new(d).join("actionlint").exists())
            .map(str::to_string),
    );
    parts.join(":")
}

#[cfg(unix)]
#[derive(Clone, Copy)]
enum ActionlintRelease {
    /// Well-formed; each archive's `actionlint` prints the asset it came from.
    Good,
    /// The pinned digests name different bytes (a tampered download).
    WrongDigest,
    /// The pin file lacks the asset's line.
    Unpinned,
    /// Matches its pin, but holds no top-level `actionlint`.
    NoBinary,
    /// Matches its pin, but is not a gzip tarball at all.
    Corrupt,
}

/// A stand-in release tree + pin file under `p`, served over `file://`.
#[cfg(unix)]
fn actionlint_release(p: &Project, kind: ActionlintRelease) -> PathBuf {
    let version = actionlint_version();
    let releases = p.path().join(format!("releases/v{version}"));
    fs::create_dir_all(&releases).unwrap();
    let mut sums = String::new();
    for (_, _, suffix) in actionlint_installable_assets() {
        let asset = format!("actionlint_{version}_{suffix}");
        let staging = p.path().join("staging").join(&asset);
        let inner = match kind {
            ActionlintRelease::NoBinary => "README.md",
            _ => "actionlint",
        };
        write_exe(
            &staging.join(inner),
            &format!(
                "#!/usr/bin/env bash\n[ \"${{1:-}}\" = -version ] && {{ printf '{version}\\n'; exit 0; }}\nprintf '{asset}\\n'\n"
            ),
        );
        let archive = releases.join(format!("{asset}.tar.gz"));
        if matches!(kind, ActionlintRelease::Corrupt) {
            fs::write(&archive, "not a tarball").unwrap();
        } else {
            let tar = std::process::Command::new("tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(&staging)
                .arg(inner)
                .status()
                .unwrap();
            assert!(tar.success(), "packing the stand-in {asset} release");
        }
        let digest = match kind {
            ActionlintRelease::WrongDigest => "0".repeat(64),
            _ => sha256_hex(&archive),
        };
        if !matches!(kind, ActionlintRelease::Unpinned) {
            sums.push_str(&format!("{digest}  {asset}.tar.gz\n"));
        }
    }
    let sums_file = p.path().join("actionlint.sha256");
    fs::write(&sums_file, &sums).unwrap();
    sums_file
}

/// Run the real `scripts/install-actionlint.sh` on a host whose `uname` reports
/// `os`/`arch`, with `envs` layered over the stand-in defaults.
#[cfg(unix)]
fn run_install_actionlint_in(
    p: &Project,
    os: &str,
    arch: &str,
    envs: &[(&str, String)],
) -> std::process::Output {
    let stub_dir = p.path().join("bin");
    write_exe(
        &stub_dir.join("uname"),
        &format!(
            "#!/usr/bin/env bash\ncase \"$1\" in -s) printf '{os}\\n' ;; -m) printf '{arch}\\n' ;; *) exit 2 ;; esac\n"
        ),
    );
    let mut cmd = std::process::Command::new("bash");
    cmd.arg(repo_root().join("scripts/install-actionlint.sh"))
        .env("PATH", path_without_actionlint(&stub_dir))
        .env(
            "ACTIONLINT_BASE_URL",
            format!("file://{}", p.path().join("releases").display()),
        )
        .env("ACTIONLINT_INSTALL_DIR", p.path().join("out"))
        .env("ACTIONLINT_SHA256_FILE", p.path().join("actionlint.sha256"));
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

#[cfg(unix)]
fn run_install_actionlint(
    os: &str,
    arch: &str,
    kind: ActionlintRelease,
) -> (std::process::Output, Project) {
    let p = Project::new();
    actionlint_release(&p, kind);
    let out = run_install_actionlint_in(&p, os, arch, &[]);
    (out, p)
}

#[cfg(unix)]
#[test]
fn install_actionlint_installs_the_build_matching_the_host() {
    // `just setup` and CI's gate job both install through this script, on Linux
    // and macOS hosts of either architecture, so each `uname` spelling must land
    // the matching release asset — proven by running what was installed.
    for (os, arch, asset) in [
        ("Linux", "x86_64", "linux_amd64"),
        ("Linux", "amd64", "linux_amd64"),
        ("Linux", "aarch64", "linux_arm64"),
        ("Linux", "arm64", "linux_arm64"),
        ("Darwin", "x86_64", "darwin_amd64"),
        ("Darwin", "amd64", "darwin_amd64"),
        ("Darwin", "arm64", "darwin_arm64"),
        ("Darwin", "aarch64", "darwin_arm64"),
    ] {
        let (out, p) = run_install_actionlint(os, arch, ActionlintRelease::Good);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{os}/{arch}: {stderr}");
        let installed = p.path().join("out/actionlint");
        let said = std::process::Command::new(&installed)
            .output()
            .unwrap_or_else(|e| panic!("{os}/{arch}: nothing installed ({e}): {stderr}"));
        assert_eq!(
            String::from_utf8_lossy(&said.stdout).trim(),
            format!("actionlint_{}_{asset}", actionlint_version()),
            "{os}/{arch}: installed the wrong release asset"
        );
    }
}

#[cfg(unix)]
#[test]
fn install_actionlint_reuses_an_installed_pin_without_fetching() {
    // `just setup` runs the installer on every provision: once the pinned version
    // is in the install dir, a re-run leaves it alone and needs no release server
    // (proven by deleting the stand-in tree before the second run).
    let (first, p) = run_install_actionlint("Linux", "x86_64", ActionlintRelease::Good);
    assert!(first.status.success(), "{first:?}");
    fs::remove_dir_all(p.path().join("releases")).unwrap();
    let again = run_install_actionlint_in(&p, "Linux", "x86_64", &[]);
    let stdout = String::from_utf8_lossy(&again.stdout);
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    assert!(stdout.contains("already at"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn install_actionlint_replaces_an_installed_actionlint_off_the_pin() {
    // A stale actionlint in the install dir (an earlier pin) is replaced by the
    // pinned release rather than mistaken for it.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    write_exe(
        &p.path().join("out/actionlint"),
        "#!/usr/bin/env bash\nprintf '0.0.1\\n'\n",
    );
    let out = run_install_actionlint_in(&p, "Linux", "x86_64", &[]);
    assert!(out.status.success(), "{out:?}");
    let said = std::process::Command::new(p.path().join("out/actionlint"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        format!("actionlint_{}_linux_amd64", actionlint_version())
    );
}

#[cfg(unix)]
#[test]
fn install_actionlint_refuses_to_install_unverified_without_a_sha256_tool() {
    // With no sha256sum/shasum/openssl the archive cannot be checked against its
    // pin, so nothing is installed and the missing tool is named — not reported
    // as a digest mismatch the user would chase upstream.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    let tools = p.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    for tool in [
        "bash", "curl", "awk", "tar", "gzip", "install", "mktemp", "rm", "head", "grep", "cut",
        "dirname", "cat",
    ] {
        let found = std::process::Command::new("bash")
            .args(["-c", &format!("command -v {tool}")])
            .output()
            .unwrap();
        let real = String::from_utf8_lossy(&found.stdout).trim().to_string();
        assert!(!real.is_empty(), "test host lacks {tool}");
        std::os::unix::fs::symlink(real, tools.join(tool)).unwrap();
    }
    write_exe(
        &tools.join("uname"),
        "#!/usr/bin/env bash\ncase \"$1\" in -s) echo Linux ;; *) echo x86_64 ;; esac\n",
    );
    let out = std::process::Command::new(tools.join("bash"))
        .arg(repo_root().join("scripts/install-actionlint.sh"))
        .env("PATH", &tools)
        .env("HOME", p.path())
        .env(
            "ACTIONLINT_BASE_URL",
            format!("file://{}", p.path().join("releases").display()),
        )
        .env("ACTIONLINT_INSTALL_DIR", p.path().join("out"))
        .env("ACTIONLINT_SHA256_FILE", p.path().join("actionlint.sha256"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("no SHA-256 tool"), "{stderr}");
    assert!(
        !p.path().join("out/actionlint").exists(),
        "installed anyway"
    );
}

#[cfg(unix)]
#[test]
fn install_actionlint_refuses_a_release_that_fails_validation() {
    // A tampered download, an asset the pin file does not cover, and an archive
    // whose layout moved are each refused before anything is installed, with the
    // cause and the next action named.
    for (kind, needles) in [
        (
            ActionlintRelease::WrongDigest,
            ["sha256 mismatch", "checksums.txt"],
        ),
        (
            ActionlintRelease::Unpinned,
            ["no pinned sha256", "checksums.txt"],
        ),
        (
            ActionlintRelease::NoBinary,
            ["archive layout", "actionlint-version"],
        ),
    ] {
        let (out, p) = run_install_actionlint("Linux", "x86_64", kind);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        for needle in needles {
            assert!(stderr.contains(needle), "missing {needle:?}: {stderr}");
        }
        assert!(
            !p.path().join("out/actionlint").exists(),
            "installed anyway"
        );
    }
}

#[cfg(unix)]
#[test]
fn install_actionlint_names_the_recovery_when_a_step_fails() {
    // Unreachable release, an archive that will not unpack, and an install dir
    // that cannot be written each stop with the cause and what to do next, never
    // a bare curl/tar/install error.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    fs::remove_dir_all(p.path().join("releases")).unwrap();
    let blocker = p.path().join("a-file");
    fs::write(&blocker, "").unwrap();
    let corrupt = Project::new();
    actionlint_release(&corrupt, ActionlintRelease::Corrupt);
    let unwritable = Project::new();
    actionlint_release(&unwritable, ActionlintRelease::Good);
    for (project, envs, needles) in [
        (&p, vec![], ["could not download", "ACTIONLINT_BASE_URL"]),
        (
            &corrupt,
            vec![],
            ["did not unpack", "re-pin actionlint-version"],
        ),
        (
            &unwritable,
            vec![(
                "ACTIONLINT_INSTALL_DIR",
                blocker.join("bin").display().to_string(),
            )],
            ["could not install into", "ACTIONLINT_INSTALL_DIR"],
        ),
    ] {
        let out = run_install_actionlint_in(project, "Linux", "x86_64", &envs);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        for needle in needles {
            assert!(stderr.contains(needle), "missing {needle:?}: {stderr}");
        }
    }
}

#[cfg(unix)]
#[test]
fn both_scripts_name_a_missing_version_pin() {
    // Both scripts take the version only from the justfile they ship beside; in a
    // checkout whose justfile lost the pin each names the line to restore, rather
    // than installing nothing or comparing against an empty version.
    for script in ["scripts/install-actionlint.sh", "scripts/lint-workflows.sh"] {
        let p = Project::new();
        let root = repo_root();
        for file in [script, "scripts/setup-lib.sh"] {
            p.write(file, &fs::read_to_string(root.join(file)).unwrap());
        }
        p.write("justfile", "default:\n    @true\n");
        let out = std::process::Command::new("bash")
            .arg(p.path().join(script))
            .env("HOME", p.path())
            .env("ACTIONLINT_INSTALL_DIR", p.path().join("out"))
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{script}: {stderr}");
        assert!(
            stderr.contains("no actionlint-version pin"),
            "{script}: {stderr}"
        );
        assert!(
            stderr.contains("actionlint-version :="),
            "{script}: {stderr}"
        );
        assert!(
            !p.path().join("out/actionlint").exists(),
            "installed anyway"
        );
    }
}

#[cfg(unix)]
#[test]
fn install_actionlint_refuses_a_host_with_no_pinned_build() {
    // A platform the script does not map is named, with where to get actionlint
    // instead, rather than fetching a URL that does not exist.
    for (os, arch, needle) in [
        ("Linux", "riscv64", "riscv64"),
        ("FreeBSD", "x86_64", "FreeBSD"),
    ] {
        let (out, p) = run_install_actionlint(os, arch, ActionlintRelease::Good);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{os}/{arch}: {stderr}");
        assert!(stderr.contains(needle), "{os}/{arch}: {stderr}");
        assert!(stderr.contains("install.md"), "no next action: {stderr}");
        assert!(
            !p.path().join("out/actionlint").exists(),
            "installed anyway"
        );
    }
}

#[cfg(unix)]
#[test]
fn install_actionlint_accepts_a_pinned_actionlint_already_on_path() {
    // The recovery the unsupported-host message gives — install the pinned
    // version yourself and put it on PATH — must let `just setup` pass there.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    let manual = p.path().join("manual");
    write_exe(
        &manual.join("actionlint"),
        &format!(
            "#!/usr/bin/env bash\nprintf '{}\\n'\n",
            actionlint_version()
        ),
    );
    let path = format!(
        "{}:{}",
        manual.display(),
        path_without_actionlint(&p.path().join("bin"))
    );
    let out = run_install_actionlint_in(&p, "FreeBSD", "x86_64", &[("PATH", path)]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{out:?}");
    assert!(stdout.contains("already at"), "{stdout}");
    assert!(
        !p.path().join("out/actionlint").exists(),
        "installed anyway"
    );
}

#[cfg(unix)]
#[test]
fn install_actionlint_replaces_a_stale_install_even_with_the_pin_on_path() {
    // A pinned actionlint elsewhere on PATH does not excuse a stale one in the
    // install dir: the lint step may find the install dir first, so it is
    // replaced rather than reported as already installed.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    write_exe(
        &p.path().join("out/actionlint"),
        "#!/usr/bin/env bash\nprintf '0.0.1\\n'\n",
    );
    let manual = p.path().join("manual");
    write_exe(
        &manual.join("actionlint"),
        &format!(
            "#!/usr/bin/env bash\nprintf '{}\\n'\n",
            actionlint_version()
        ),
    );
    let path = format!(
        "{}:{}",
        p.path().join("bin").display(),
        path_without_actionlint(&manual)
    );
    let out = run_install_actionlint_in(&p, "Linux", "x86_64", &[("PATH", path)]);
    assert!(out.status.success(), "{out:?}");
    let said = std::process::Command::new(p.path().join("out/actionlint"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        format!("actionlint_{}_linux_amd64", actionlint_version())
    );
}

#[cfg(unix)]
#[test]
fn install_actionlint_refuses_a_malformed_override_before_fetching() {
    // The overrides steer a download and two filesystem paths, so a bad one fails
    // with its own name attached rather than deep inside curl or awk.
    for (var, value, needle) in [
        (
            "ACTIONLINT_BASE_URL",
            "ftp://example.invalid",
            "ACTIONLINT_BASE_URL",
        ),
        // A scheme with no host or path, or a value carrying whitespace.
        ("ACTIONLINT_BASE_URL", "https://", "ACTIONLINT_BASE_URL"),
        ("ACTIONLINT_BASE_URL", "file://", "ACTIONLINT_BASE_URL"),
        (
            "ACTIONLINT_BASE_URL",
            "https://example.invalid/a b",
            "ACTIONLINT_BASE_URL",
        ),
        (
            "ACTIONLINT_BASE_URL",
            "file:///srv/a b",
            "ACTIONLINT_BASE_URL",
        ),
        ("ACTIONLINT_INSTALL_DIR", "", "ACTIONLINT_INSTALL_DIR"),
        (
            "ACTIONLINT_SHA256_FILE",
            "/nonexistent/actionlint.sha256",
            "digest pin file",
        ),
        // Readable, but a directory: refused here, not handed to awk.
        ("ACTIONLINT_SHA256_FILE", "", "digest pin file"),
    ] {
        let p = Project::new();
        let value = if var == "ACTIONLINT_SHA256_FILE" && value.is_empty() {
            p.path().display().to_string()
        } else {
            value.to_string()
        };
        let out = run_install_actionlint_in(&p, "Linux", "x86_64", &[(var, value)]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{var}: {stderr}");
        assert!(stderr.contains(needle), "{var}: {stderr}");
        assert!(
            !p.path().join("out/actionlint").exists(),
            "{var}: installed anyway"
        );
    }
}

#[cfg(unix)]
#[test]
fn committed_actionlint_pins_cover_every_installable_asset() {
    // Run the installer on every host it supports against the COMMITTED pin file:
    // each must reach the digest comparison (a stand-in archive never matches a
    // real digest) rather than stop at "no pinned sha256" — a missing line would
    // fail `just setup` or CI's gate on exactly the platform nobody pinned.
    let committed = repo_root().join("scripts/actionlint.sha256");
    for (uname_s, uname_m, suffix) in actionlint_installable_assets() {
        let p = Project::new();
        actionlint_release(&p, ActionlintRelease::Good);
        let out = run_install_actionlint_in(
            &p,
            &uname_s,
            &uname_m,
            &[("ACTIONLINT_SHA256_FILE", committed.display().to_string())],
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{suffix}: {stderr}");
        let expected = stderr
            .split("expected ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or_else(|| panic!("{suffix}: no pinned digest reached: {stderr}"));
        assert!(
            expected.len() == 64 && expected.chars().all(|c| c.is_ascii_hexdigit()),
            "{suffix}: pinned digest is not a sha256: {expected}"
        );
    }
}

/// Run the real `scripts/lint-workflows.sh` with `bin` (which may hold an
/// `actionlint`) as the only place an actionlint can be found.
#[cfg(unix)]
fn run_lint_workflows(p: &Project, bin: &Path) -> std::process::Output {
    fs::create_dir_all(bin).unwrap();
    std::process::Command::new("bash")
        .arg(repo_root().join("scripts/lint-workflows.sh"))
        .env("PATH", path_without_actionlint(bin))
        .env("HOME", p.path())
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn lint_workflows_names_the_install_command_when_actionlint_is_absent() {
    // With no actionlint anywhere on PATH (nor in the ~/.local/bin setup installs
    // into), `just check`'s workflow step fails and says how to install the pin,
    // rather than a bare "command not found".
    let p = Project::new();
    let out = run_lint_workflows(&p, &p.path().join("bin"));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("actionlint not found"), "{stderr}");
    assert!(stderr.contains("just actionlint-tools"), "{stderr}");
    assert!(stderr.contains(&actionlint_version()), "{stderr}");
}

#[cfg(unix)]
#[test]
fn lint_workflows_refuses_an_actionlint_off_the_pin() {
    // A different actionlint release checks different things, so an off-pin
    // binary is refused (naming both versions) before it lints anything, rather
    // than letting local and CI results disagree. In the install dir, reinstalling
    // fixes it; elsewhere on PATH it would shadow the reinstall, so that is said.
    for (dir, remedy) in [
        (".local/bin", "install the pinned release"),
        ("bin", "shadows"),
    ] {
        let p = Project::new();
        let bin = p.path().join(dir);
        let ran = p.path().join("linted");
        write_exe(
            &bin.join("actionlint"),
            &format!(
                "#!/usr/bin/env bash\n[ \"${{1:-}}\" = -version ] && {{ printf '0.0.1\\n'; exit 0; }}\ntouch '{}'\n",
                ran.display()
            ),
        );
        let out = run_lint_workflows(&p, &bin);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{dir}: {stderr}");
        assert!(stderr.contains("0.0.1"), "{dir}: {stderr}");
        assert!(stderr.contains(&actionlint_version()), "{dir}: {stderr}");
        assert!(stderr.contains(remedy), "{dir}: {stderr}");
        assert!(stderr.contains("just actionlint-tools"), "{dir}: {stderr}");
        assert!(!ran.exists(), "{dir}: linted with an off-pin actionlint");
    }
}

#[cfg(unix)]
#[test]
fn lint_workflows_fails_with_the_finding_when_actionlint_reports_one() {
    // The pinned actionlint's findings are the gate: they reach the user on
    // stderr with the next action, and fail the step; a clean run is silent. It is
    // invoked with no arguments from the repo root — actionlint's own "every
    // workflow in .github/workflows" mode — so no workflow is left out.
    for (exit, finding) in [(1, "bench.yml:32:12: bad [syntax-check]"), (0, "")] {
        let p = Project::new();
        let bin = p.path().join("bin");
        let call = p.path().join("call");
        write_exe(
            &bin.join("actionlint"),
            &format!(
                "#!/usr/bin/env bash\n[ \"${{1:-}}\" = -version ] && {{ printf '{}\\n'; exit 0; }}\nprintf '%s|%s' \"$PWD\" \"$#\" > '{}'\nprintf '{finding}'\nexit {exit}\n",
                actionlint_version(),
                call.display()
            ),
        );
        let out = run_lint_workflows(&p, &bin);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.stdout.is_empty(), "{out:?}");
        if exit == 0 {
            assert!(stderr.is_empty(), "not quiet on success: {stderr}");
        } else {
            assert!(stderr.starts_with(finding), "{stderr}");
            assert!(stderr.contains("re-run: just lint-workflows"), "{stderr}");
        }
        let root = fs::canonicalize(repo_root()).unwrap();
        assert_eq!(
            fs::read_to_string(&call).unwrap(),
            format!("{}|0", root.display()),
            "actionlint must run argument-free from the repo root"
        );
    }
}

#[cfg(unix)]
#[test]
fn lint_workflows_finds_the_actionlint_the_installer_put_in_its_default_dir() {
    // Setup installs to the default dir with no override, in a shell that may not
    // have ~/.local/bin on PATH; the lint step must still find that binary.
    let p = Project::new();
    actionlint_release(&p, ActionlintRelease::Good);
    let stub_dir = p.path().join("bin");
    write_exe(
        &stub_dir.join("uname"),
        "#!/usr/bin/env bash\ncase \"$1\" in -s) echo Linux ;; *) echo x86_64 ;; esac\n",
    );
    let install = std::process::Command::new("bash")
        .arg(repo_root().join("scripts/install-actionlint.sh"))
        .env("PATH", path_without_actionlint(&stub_dir))
        .env("HOME", p.path())
        .env_remove("ACTIONLINT_INSTALL_DIR")
        .env(
            "ACTIONLINT_BASE_URL",
            format!("file://{}", p.path().join("releases").display()),
        )
        .env("ACTIONLINT_SHA256_FILE", p.path().join("actionlint.sha256"))
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    assert!(p.path().join(".local/bin/actionlint").is_file());
    let out = run_lint_workflows(&p, &p.path().join("empty"));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        format!("actionlint_{}_linux_amd64", actionlint_version()),
        "the lint step ran some other actionlint"
    );
}

#[cfg(unix)]
#[test]
fn setup_check_reports_a_missing_actionlint_as_not_ready() {
    // actionlint is a gate tool, so a machine without it is not ready: the
    // session hook's readiness check names it and points at `just setup`.
    let p = Project::new();
    let bin = p.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let out = std::process::Command::new("bash")
        .arg(repo_root().join("scripts/setup-check.sh"))
        .env("PATH", path_without_actionlint(&bin))
        .env("HOME", p.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    let missing = stdout
        .lines()
        .find(|l| l.contains("missing tools:"))
        .unwrap_or_else(|| panic!("no missing-tools line: {stdout}"));
    assert!(missing.contains("actionlint"), "{stdout}");
    assert!(stdout.contains("just setup"), "{stdout}");
}
// llmlint: ignore-end[e2e_not_mocked]

/// A scratch repository carrying the real justfile and the real
/// `scripts/nx-tier.sh` + `scripts/nx-base.sh`, with only `scripts/nx` (Nx
/// itself, the orchestrator the recipes hand off to) stood in by a stub that
/// records its argv, and beside it the two platform switches it ran under
/// (`LLMLINT_COVERAGE`, `LLMLINT_SHELL_TOOLS`). History: `base` -> `feature` (HEAD) on one side, and
/// `origin/main` moved on to `upstream` on the other, so the merge base with
/// `origin/main` (`base`) is not `origin/main` itself.
#[cfg(unix)]
struct GateRepo {
    p: Project,
    base: String,
    upstream: String,
}

#[cfg(unix)]
impl GateRepo {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let p = Project::new();
        let root = repo_root();
        for file in ["justfile", "scripts/nx-tier.sh", "scripts/nx-base.sh"] {
            p.write(file, &fs::read_to_string(root.join(file)).unwrap());
        }
        p.write(
            "scripts/nx",
            "#!/usr/bin/env bash\nprintf '%s\\n' \"$*\" >> \"$NX_CALLS\"\n\
             printf 'LLMLINT_COVERAGE=%s LLMLINT_SHELL_TOOLS=%s\\n' \"${LLMLINT_COVERAGE-}\" \"${LLMLINT_SHELL_TOOLS-}\" >> \"$NX_CALLS.env\"\n",
        );
        fs::set_permissions(
            p.path().join("scripts/nx"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let git_out = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            cmd.arg("-C").arg(p.path()).args(args);
            clear_git_env(&mut cmd);
            let out = cmd.output().unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git_out(&["init", "-q", "-b", "main"]);
        git_out(&["config", "user.email", "t@t.t"]);
        git_out(&["config", "user.name", "t"]);
        git_out(&["add", "."]);
        git_out(&["commit", "-q", "-m", "base"]);
        let base = git_out(&["rev-parse", "HEAD"]);
        git_out(&["commit", "-q", "--allow-empty", "-m", "upstream"]);
        let upstream = git_out(&["rev-parse", "HEAD"]);
        git_out(&["update-ref", "refs/remotes/origin/main", &upstream]);
        git_out(&["checkout", "-q", "-b", "feature", &base]);
        git_out(&["commit", "-q", "--allow-empty", "-m", "feature"]);
        GateRepo { p, base, upstream }
    }

    /// Run `just <args>` here, with `NX_BASE` set to `nx_base` (or unset);
    /// returns the output and the argv each `scripts/nx` call received.
    fn just(&self, args: &[&str], nx_base: Option<&str>) -> (std::process::Output, Vec<String>) {
        let calls = self.p.path().join("nx-calls");
        let _ = fs::remove_file(&calls);
        let _ = fs::remove_file(self.p.path().join("nx-calls.env"));
        let mut cmd = std::process::Command::new("just");
        // The switches are the recipes' to set, never inherited from whichever
        // gate runs this journey (`check-portable` exports both).
        cmd.args(args)
            .current_dir(self.p.path())
            .env("NX_CALLS", &calls)
            .env_remove("NX_BASE")
            .env_remove("LLMLINT_COVERAGE")
            .env_remove("LLMLINT_SHELL_TOOLS");
        clear_git_env(&mut cmd);
        if let Some(base) = nx_base {
            cmd.env("NX_BASE", base);
        }
        let out = cmd
            .output()
            .expect("`just` is a required dev tool (see scripts/setup-lib.sh)");
        let recorded = fs::read_to_string(&calls).unwrap_or_default();
        (out, recorded.lines().map(str::to_string).collect())
    }

    /// The `LLMLINT_COVERAGE`/`LLMLINT_SHELL_TOOLS` each `scripts/nx` call of
    /// the last [`Self::just`] ran under, one line per call.
    fn switches(&self) -> Vec<String> {
        fs::read_to_string(self.p.path().join("nx-calls.env"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// Everything `check` runs, in one Nx invocation at its tier: the gate targets
/// and every affected project's onebudgetspec budgets, host-labelled ones too.
#[cfg(unix)]
const GATE_TARGETS: &str =
    "-t format lint lint-workflows typecheck build test doc coverage budgets budgets-host";

/// The onebudgetspec targets the `budgets` recipe runs at its tier.
#[cfg(unix)]
const BUDGET_TARGETS: &str = "-t budgets budgets-host";

#[cfg(unix)]
#[test]
fn check_runs_the_affected_tier_from_the_merge_base_with_origin_main_by_default() {
    let repo = GateRepo::new();
    let (out, calls) = repo.just(&["check"], None);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        calls,
        vec![format!("affected --base={} {GATE_TARGETS}", repo.base)]
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("merge-base with origin/main"));
}

#[cfg(unix)]
#[test]
fn check_takes_its_base_from_a_valid_nx_base() {
    let repo = GateRepo::new();
    for base in [repo.upstream.as_str(), "origin/main", "main"] {
        let (out, calls) = repo.just(&["check"], Some(base));
        assert!(out.status.success(), "{base}: {out:?}");
        assert_eq!(
            calls,
            vec![format!("affected --base={base} {GATE_TARGETS}")]
        );
        assert!(String::from_utf8_lossy(&out.stderr).contains("(NX_BASE)"));
    }
}

#[cfg(unix)]
#[test]
fn check_refuses_an_invalid_nx_base_before_any_target_runs() {
    let repo = GateRepo::new();
    // `HEAD~1` resolves, so only the plain-ref-or-SHA rule refuses it; the
    // rest are malformed or name nothing.
    for bad in [
        "HEAD~1",
        "main..feature",
        "-x",
        "main;rm",
        "",
        "no-such-ref",
    ] {
        let (out, calls) = repo.just(&["check"], Some(bad));
        assert!(!out.status.success(), "{bad:?} was accepted: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("NX_BASE"), "{bad:?}: {err}");
        assert!(calls.is_empty(), "{bad:?} reached Nx: {calls:?}");
    }
}

#[cfg(unix)]
#[test]
fn check_all_runs_the_full_sweep_and_a_mistyped_tier_runs_nothing() {
    let repo = GateRepo::new();
    let (out, calls) = repo.just(&["check", "--all"], Some("main..feature"));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(calls, vec![format!("run-many --all {GATE_TARGETS}")]);

    let (out, calls) = repo.just(&["check", "--al"], None);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown flag(s) '--al'"));
    assert!(calls.is_empty(), "{calls:?}");

    // An explicitly empty argument is a flag too, not "no flag".
    for args in [&["check", ""][..], &["check", "--all", ""][..]] {
        let (out, calls) = repo.just(args, None);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(calls.is_empty(), "{args:?}: {calls:?}");
    }
}

#[cfg(unix)]
#[test]
fn every_gate_recipe_takes_the_same_tier() {
    // The test/lint/format/doc recipes are the same tier choice over one
    // target each, so `just check-portable` in CI's cross jobs and `just
    // check` agree.
    let repo = GateRepo::new();
    for (recipe, targets) in [
        ("test", "-t test"),
        ("lint", "-t lint"),
        ("lint-workflows", "-t lint-workflows"),
        ("fmt-check", "-t format"),
        ("format", "-t format --configuration=write"),
        ("typecheck", "-t typecheck"),
        ("doc", "-t doc"),
        ("budgets", BUDGET_TARGETS),
        (
            "check-portable",
            "-t format lint test --exclude=coverage-driver,shell-tools,release-plz,history-scale,llmlint-test-history-scale,ui-e2e,llmlint-ui-explorer-e2e,llmlint-ui-packaging",
        ),
    ] {
        let (out, calls) = repo.just(&[recipe], None);
        assert!(out.status.success(), "{recipe}: {out:?}");
        assert_eq!(
            calls,
            vec![format!("affected --base={} {targets}", repo.base)]
        );
        let (out, calls) = repo.just(&[recipe, "--all"], None);
        assert!(out.status.success(), "{recipe} --all: {out:?}");
        assert_eq!(calls, vec![format!("run-many --all {targets}")]);
    }
}

/// Stands in `scripts/bun.sh` (the pinned bun the `budgets` recipe runs
/// onebudgetspec through) in a [`GateRepo`]: `path` prints a stub bun that
/// appends `bun <argv>` to the same log as the Nx stub, then exits `exit`.
#[cfg(unix)]
fn stand_in_bun(repo: &GateRepo, exit: u8) {
    use std::os::unix::fs::PermissionsExt;
    let bun = repo.p.path().join("stand-in-bun");
    repo.p.write(
        "stand-in-bun",
        &format!("#!/usr/bin/env bash\nprintf 'bun %s\\n' \"$*\" >> \"$NX_CALLS\"\nexit {exit}\n"),
    );
    fs::set_permissions(&bun, fs::Permissions::from_mode(0o755)).unwrap();
    repo.p.write(
        "scripts/bun.sh",
        &format!(
            "#!/usr/bin/env bash\n[ \"$1\" = path ] && echo '{}'\n",
            bun.display()
        ),
    );
}

#[cfg(unix)]
#[test]
fn budgets_checks_a_root_budgets_yaml_after_the_project_budgets_and_fails_with_it() {
    let repo = GateRepo::new();
    stand_in_bun(&repo, 0);
    // No root budgets.yaml: only the project budgets run.
    let (out, calls) = repo.just(&["budgets"], None);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        calls,
        vec![format!("affected --base={} {BUDGET_TARGETS}", repo.base)]
    );

    repo.p
        .write("budgets.yaml", "schema_version: 1\nbudgets: []\n");
    for (args, nx) in [
        (
            &["budgets"][..],
            format!("affected --base={} {BUDGET_TARGETS}", repo.base),
        ),
        (
            &["budgets", "--all"][..],
            format!("run-many --all {BUDGET_TARGETS}"),
        ),
    ] {
        let (out, calls) = repo.just(args, None);
        assert!(out.status.success(), "{args:?}: {out:?}");
        assert_eq!(
            calls,
            vec![nx, "bun x onebudgetspec check budgets.yaml".to_string()],
            "{args:?}"
        );
    }

    // A root budget over its threshold fails the recipe, and so `check`.
    stand_in_bun(&repo, 1);
    let (out, _) = repo.just(&["budgets"], None);
    assert!(!out.status.success(), "{out:?}");
    let (out, calls) = repo.just(&["check"], None);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("check: ok"),
        "{out:?}"
    );
    assert_eq!(
        calls.last().map(String::as_str),
        Some("bun x onebudgetspec check budgets.yaml")
    );
}

#[cfg(unix)]
#[test]
fn budgets_host_runs_every_projects_host_budgets_whatever_the_tier() {
    // `just budgets-host` runs every project's host-labelled budgets whatever
    // the tier; `check` reaches them only for affected projects (the check
    // journeys above pin its exact Nx call).
    let repo = GateRepo::new();
    for base in [None, Some("main")] {
        let (out, calls) = repo.just(&["budgets-host"], base);
        assert!(out.status.success(), "{base:?}: {out:?}");
        assert_eq!(calls, vec!["run-many --all -t budgets-host"], "{base:?}");
    }
}

#[cfg(unix)]
#[test]
fn check_portable_leaves_coverage_and_the_shell_tools_to_the_linux_gate() {
    // The cross jobs run `check-portable` on macOS/Windows: every test runs
    // unmeasured and shfmt/shellcheck stand down there, while `check` (the Linux
    // gate) runs Nx with neither switch set, so both are enforced.
    let repo = GateRepo::new();
    for tier in [&["check-portable"][..], &["check-portable", "--all"][..]] {
        let (out, _) = repo.just(tier, None);
        assert!(out.status.success(), "{tier:?}: {out:?}");
        assert_eq!(
            repo.switches(),
            vec!["LLMLINT_COVERAGE=off LLMLINT_SHELL_TOOLS=off"],
            "{tier:?}"
        );
    }
    let (out, _) = repo.just(&["check"], None);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        repo.switches(),
        vec!["LLMLINT_COVERAGE= LLMLINT_SHELL_TOOLS="]
    );
}

// llmlint: ignore-block[e2e_not_mocked] the real scripts run with real curl/unzip/sha256sum/bash; a test cannot own the host's OS/CPU, bun's release server, or a second bun release, so only `uname`, the release tree, and `bun`/`node`/`nx` themselves are stood in
/// The bun the repository pins, read from `.tool-versions` as `scripts/bun.sh`
/// reads it.
#[cfg(unix)]
fn pinned_bun_version() -> String {
    fs::read_to_string(repo_root().join(".tool-versions"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("bun "))
        .expect(".tool-versions pins bun")
        .trim()
        .to_string()
}

/// A scratch checkout holding the real `scripts/bun.sh` and `scripts/nx` beside
/// a `.tool-versions`, with `HOME`/`XDG_CACHE_HOME` scratch and a `uname` that
/// says Linux/x86_64, so the asset bun.sh picks is the same on every host.
#[cfg(unix)]
struct BunRepo {
    p: Project,
}

#[cfg(unix)]
impl BunRepo {
    fn new(tool_versions: &str) -> Self {
        Self::on_host(tool_versions, "Linux", "x86_64")
    }

    /// As [`Self::new`], on a host whose `uname -s`/`uname -m` say `os`/`arch`.
    fn on_host(tool_versions: &str, os: &str, arch: &str) -> Self {
        let p = Project::new();
        for file in ["scripts/bun.sh", "scripts/nx"] {
            p.write(file, &fs::read_to_string(repo_root().join(file)).unwrap());
        }
        p.write(".tool-versions", tool_versions);
        write_exe(
            &p.path().join("stubs/uname"),
            &format!("#!/bin/sh\ncase \"$1\" in -s) echo {os} ;; *) echo {arch} ;; esac\n"),
        );
        BunRepo { p }
    }

    /// A stand-in bun release for `version` served over `file://`: the
    /// `bun-linux-x64.zip` asset (whose `bun` prints `prints`) and the release's
    /// `SHASUMS256.txt`, naming the archive's real digest or, with
    /// `tampered`, another one.
    fn release(&self, version: &str, prints: &str, tampered: bool) -> String {
        self.release_of(
            "bun-linux-x64",
            "bun-linux-x64/bun",
            version,
            prints,
            tampered,
        )
    }

    /// [`Self::release`] for any `asset`, its `bun` stored at `inner` in the zip.
    fn release_of(
        &self,
        asset: &str,
        inner: &str,
        version: &str,
        prints: &str,
        tampered: bool,
    ) -> String {
        let dir = self.p.path().join(format!("releases/bun-v{version}"));
        let stage = self.p.path().join(format!("stage/{asset}"));
        write_exe(&stage.join("bun"), &format!("#!/bin/sh\necho {prints}\n"));
        fs::create_dir_all(&dir).unwrap();
        let zip = dir.join(format!("{asset}.zip"));
        let made = std::process::Command::new("python3")
            .args([
                "-c",
                "import sys, zipfile\n\
                 with zipfile.ZipFile(sys.argv[1], 'w') as z:\n    \
                 z.write(sys.argv[2], sys.argv[3])",
            ])
            .arg(&zip)
            .arg(stage.join("bun"))
            .arg(inner)
            .status()
            .expect("python3 builds the stand-in release archive");
        assert!(made.success());
        let digest = if tampered {
            "0".repeat(64)
        } else {
            sha256_hex(&zip)
        };
        fs::write(
            dir.join("SHASUMS256.txt"),
            format!("{digest}  {asset}.zip\n"),
        )
        .unwrap();
        format!("file://{}", self.p.path().join("releases").display())
    }

    /// Run `bash scripts/bun.sh <mode>` with only the stubs, `extra_path` and the
    /// system dirs on PATH (never the host's own bun).
    fn bun_sh(&self, mode: &str, extra_path: &Path, base: &str) -> std::process::Output {
        self.bun_sh_with(mode, extra_path, base, &[])
    }

    fn bun_sh_with(
        &self,
        mode: &str,
        extra_path: &Path,
        base: &str,
        env: &[(&str, &str)],
    ) -> std::process::Output {
        std::process::Command::new("bash")
            .arg(self.p.path().join("scripts/bun.sh"))
            .arg(mode)
            .env(
                "PATH",
                format!(
                    "{}:{}:/usr/bin:/bin",
                    self.p.path().join("stubs").display(),
                    extra_path.display()
                ),
            )
            .env("HOME", self.p.path().join("home"))
            .env("XDG_CACHE_HOME", self.p.path().join("cache"))
            .env("BUN_SH_DOWNLOAD_BASE", base)
            .env_remove("OS")
            .env_remove("OSTYPE")
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    fn cached_bun(&self, version: &str) -> PathBuf {
        self.p
            .path()
            .join(format!("cache/llmlint-dev/bun-{version}/bin/bun"))
    }
}

#[cfg(unix)]
#[test]
fn bun_sh_cleans_up_a_temporary_dir_whose_path_holds_quotes_and_spaces() {
    // The EXIT trap removes the download directory under TMPDIR; a path with an
    // apostrophe or a space must be removed as given, not re-parsed as shell
    // text (which broke the trap and leaked the directory).
    let version = pinned_bun_version();
    let repo = BunRepo::new(&format!("bun {version}\n"));
    let base = repo.release(&version, &version, false);
    let tmpdir = repo.p.path().join("it's a tmp");
    fs::create_dir_all(&tmpdir).unwrap();
    let out = repo.bun_sh_with(
        "ensure",
        &repo.p.path().join("empty"),
        &base,
        &[("TMPDIR", tmpdir.to_str().unwrap())],
    );
    assert!(out.status.success(), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("could not remove"), "{err}");
    assert!(
        fs::read_dir(&tmpdir).unwrap().next().is_none(),
        "the download directory was left under {}",
        tmpdir.display()
    );
    assert!(repo.cached_bun(&version).exists(), "bun was installed");
}

#[cfg(unix)]
#[test]
fn bun_sh_installs_the_pinned_release_verified_into_its_cache() {
    let version = pinned_bun_version();
    let repo = BunRepo::new(&format!("just 1.0.0\nbun {version}\n"));
    let base = repo.release(&version, &version, false);
    let none = repo.p.path().join("empty");
    let out = repo.bun_sh("ensure", &none, &base);
    assert!(out.status.success(), "{out:?}");
    let installed = repo.cached_bun(&version);
    let said = std::process::Command::new(&installed).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), version);
    let out = repo.bun_sh("path", &none, &base);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        installed.display().to_string()
    );
}

#[cfg(unix)]
#[test]
fn bun_sh_uses_a_pinned_bun_on_path_and_never_an_off_pin_one() {
    let version = pinned_bun_version();
    let repo = BunRepo::new(&format!("bun {version}\n"));
    let unreachable = format!("file://{}", repo.p.path().join("no-releases").display());
    let on_path = repo.p.path().join("pinned");
    write_exe(
        &on_path.join("bun"),
        &format!("#!/bin/sh\necho {version}\n"),
    );
    let out = repo.bun_sh("ensure", &on_path, &unreachable);
    assert!(
        out.status.success(),
        "a pinned bun on PATH needs no download: {out:?}"
    );
    let out = repo.bun_sh("path", &on_path, &unreachable);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        on_path.join("bun").display().to_string()
    );
    assert!(!repo.cached_bun(&version).exists());

    let off_pin = repo.p.path().join("off-pin");
    write_exe(&off_pin.join("bun"), "#!/bin/sh\necho 0.0.1\n");
    let out = repo.bun_sh("path", &off_pin, &unreachable);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!(
            "bun {version} (pinned in .tool-versions) is not installed"
        )),
        "{err}"
    );
}

#[cfg(unix)]
#[test]
fn bun_sh_refuses_a_release_that_fails_its_checksum() {
    let version = pinned_bun_version();
    let repo = BunRepo::new(&format!("bun {version}\n"));
    let base = repo.release(&version, &version, true);
    let out = repo.bun_sh("ensure", &repo.p.path().join("empty"), &base);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("checksum mismatch for bun-linux-x64.zip"),
        "{err}"
    );
    assert!(
        !repo.cached_bun(&version).exists(),
        "a tampered bun was installed"
    );
}

#[cfg(unix)]
#[test]
fn bun_sh_calls_a_missing_extra_or_unknown_mode_a_usage_error() {
    let repo = BunRepo::new(&format!("bun {}\n", pinned_bun_version()));
    let empty = repo.p.path().join("empty");
    for (mode, says) in [("", "unknown mode ''"), ("pth", "unknown mode 'pth'")] {
        let out = repo.bun_sh(mode, &empty, "file:///nowhere");
        assert_eq!(out.status.code(), Some(2), "{mode:?}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains(says) && err.contains("usage: scripts/bun.sh ensure | path"),
            "{mode:?}: {err}"
        );
    }
    let out = std::process::Command::new("bash")
        .arg(repo.p.path().join("scripts/bun.sh"))
        .args(["path", "ensure"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("expected exactly one mode (got 2)"));
}

#[cfg(unix)]
#[test]
fn bun_sh_refuses_a_missing_repeated_or_malformed_pin_before_anything_runs() {
    for (tool_versions, says) in [
        ("just 1.0.0\n", "found 0 bun lines"),
        ("bun 1.3.14\nbun 1.3.15\n", "found 2 bun lines"),
        ("bun latest\n", "(got 'latest')"),
        ("bun 1.3.14/../../x\n", "(got '1.3.14/../../x')"),
    ] {
        let repo = BunRepo::new(tool_versions);
        let out = repo.bun_sh("path", &repo.p.path().join("empty"), "file:///nowhere");
        assert_eq!(out.status.code(), Some(1), "{tool_versions:?}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(says), "{tool_versions:?}: {err}");
    }
}

#[cfg(unix)]
#[test]
fn bun_sh_picks_the_asset_for_each_supported_host_and_refuses_the_rest() {
    let version = pinned_bun_version();
    for (os, arch, asset) in [
        ("Linux", "aarch64", "bun-linux-aarch64"),
        ("Linux", "arm64", "bun-linux-aarch64"),
        ("Darwin", "arm64", "bun-darwin-aarch64"),
        ("Darwin", "x86_64", "bun-darwin-x64"),
    ] {
        let repo = BunRepo::on_host(&format!("bun {version}\n"), os, arch);
        let base = repo.release_of(asset, &format!("{asset}/bun"), &version, &version, false);
        let out = repo.bun_sh("ensure", &repo.p.path().join("empty"), &base);
        assert!(out.status.success(), "{os}/{arch}: {out:?}");
        assert!(repo.cached_bun(&version).is_file(), "{os}/{arch}");
    }
    let repo = BunRepo::on_host(&format!("bun {version}\n"), "FreeBSD", "amd64");
    let out = repo.bun_sh("ensure", &repo.p.path().join("empty"), "file:///nowhere");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("no bun build for FreeBSD/amd64"));

    // Windows never downloads: bun.sh names the manual install instead.
    let repo = BunRepo::new(&format!("bun {version}\n"));
    let out = repo.bun_sh_with(
        "ensure",
        &repo.p.path().join("empty"),
        "file:///nowhere",
        &[("OS", "Windows_NT")],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("first on PATH"));
}

#[cfg(unix)]
#[cfg(unix)]
#[test]
fn bun_sh_refuses_a_download_base_that_is_not_an_https_or_file_url() {
    let pin = format!("bun {}\n", pinned_bun_version());
    for base in [
        "http://example.invalid/bun",
        "ftp://example.invalid",
        "/srv/bun",
        // The scheme alone, or a scheme with whitespace in the value, is not a
        // URL either: a host (or a file:// path) must follow, unbroken.
        "https://",
        "file://",
        "https://example.invalid/bun releases",
        "file:///srv/bun releases",
    ] {
        let repo = BunRepo::new(&pin);
        let out = repo.bun_sh("ensure", &repo.p.path().join("empty"), base);
        assert_eq!(out.status.code(), Some(1), "{base}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("BUN_SH_DOWNLOAD_BASE must be an https:// or file:// URL"),
            "{base}: {err}"
        );
        assert!(
            !repo.p.path().join("cache").exists(),
            "{base}: nothing is installed"
        );
    }
}

#[cfg(unix)]
#[test]
fn bun_sh_refuses_a_relative_cache_root_before_installing() {
    // The cache root is where `ensure` creates and replaces the bun binary, so a
    // relative XDG_CACHE_HOME (or, without one, a relative HOME) is refused by
    // name rather than resolved against the recipe's working directory.
    let version = pinned_bun_version();
    let pin = format!("bun {version}\n");
    for (env, says) in [
        (
            vec![("XDG_CACHE_HOME", "relative/cache")],
            "XDG_CACHE_HOME must be an absolute path",
        ),
        (
            vec![("XDG_CACHE_HOME", ""), ("HOME", "relative-home")],
            "HOME must be an absolute path",
        ),
    ] {
        let repo = BunRepo::new(&pin);
        let base = repo.release(&version, &version, false);
        let out = repo.bun_sh_with("ensure", &repo.p.path().join("empty"), &base, &env);
        assert_eq!(out.status.code(), Some(1), "{env:?}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(says), "{env:?}: {err}");
        // The script runs in this test's working directory, which a relative
        // root would have resolved against.
        let cwd = std::env::current_dir().unwrap();
        assert!(
            !cwd.join("relative").exists() && !cwd.join("relative-home").exists(),
            "{env:?}: installed under a relative root"
        );
    }
    // With XDG_CACHE_HOME empty, an absolute HOME is the root.
    let repo = BunRepo::new(&pin);
    let base = repo.release(&version, &version, false);
    let home = repo.p.path().join("home");
    let out = repo.bun_sh_with(
        "ensure",
        &repo.p.path().join("empty"),
        &base,
        &[("XDG_CACHE_HOME", ""), ("HOME", home.to_str().unwrap())],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(home
        .join(format!(".cache/llmlint-dev/bun-{version}/bin/bun"))
        .is_file());
}

#[cfg(unix)]
#[test]
fn setup_lib_sets_its_own_strict_mode() {
    // Sourced from a shell with every strict option off (as the session hook
    // and setup scripts source it), the library turns them on itself.
    let out = std::process::Command::new("bash")
        .arg("-c")
        .arg(
            "set +e +u +o pipefail\ncd \"$1\"\nsource scripts/setup-lib.sh\n\
             [[ $- == *e* && $- == *u* ]] && shopt -qo pipefail && echo strict",
        )
        .arg("setup-lib")
        .arg(repo_root())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "strict\n", "{out:?}");

    // Under its own pipefail, a pin the justfile lacks still reads as empty
    // (setup then installs the latest) rather than aborting the sourcing script.
    let p = Project::new();
    p.write("justfile", "nextest-version := \"0.9.1\"\n");
    let out = std::process::Command::new("bash")
        .arg("-c")
        .arg(
            "source \"$1\"\na=\"$(_justfile_pin nextest)\"\nb=\"$(_justfile_pin absent)\"\n\
             printf '[%s][%s]\\n' \"$a\" \"$b\"",
        )
        .arg("setup-lib")
        .arg(repo_root().join("scripts/setup-lib.sh"))
        .current_dir(p.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[0.9.1][]\n",
        "{out:?}"
    );
}

#[cfg(unix)]
#[test]
fn bun_sh_refuses_a_failed_download_a_wrong_layout_a_wrong_version_and_an_unwritable_cache() {
    use std::os::unix::fs::PermissionsExt;
    let version = pinned_bun_version();
    let pin = format!("bun {version}\n");
    let empty = |r: &BunRepo| r.p.path().join("empty");
    let refuses = |r: &BunRepo, base: &str, says: &str| {
        let out = r.bun_sh("ensure", &empty(r), base);
        assert_eq!(out.status.code(), Some(1), "{says}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(says), "{says}: {err}");
    };

    let repo = BunRepo::new(&pin);
    let missing = format!("file://{}", repo.p.path().join("no-releases").display());
    refuses(&repo, &missing, "bun-linux-x64.zip failed");

    let repo = BunRepo::new(&pin);
    let base = repo.release_of("bun-linux-x64", "elsewhere/bun", &version, &version, false);
    refuses(&repo, &base, "holds no bun-linux-x64/bun");

    let repo = BunRepo::new(&pin);
    let base = repo.release(&version, "0.0.1", false);
    refuses(
        &repo,
        &base,
        &format!("installed bun does not report {version}"),
    );

    let repo = BunRepo::new(&pin);
    let base = repo.release(&version, &version, false);
    let cache = repo.p.path().join("cache");
    fs::create_dir_all(&cache).unwrap();
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o555)).unwrap();
    refuses(&repo, &base, "could not install into");
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Run the real `scripts/nx` in `repo` with a pinned `bun` stub on PATH (it
/// records `bun install` and lays down a `node_modules/.bin/nx` stub that
/// records its argv and the Nx environment), plus a `node`. Returns the output.
#[cfg(unix)]
fn run_nx_wrapper(repo: &BunRepo, args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
    let version = pinned_bun_version();
    let tools = repo.p.path().join("tools");
    write_exe(
        &tools.join("nx-stub"),
        "#!/usr/bin/env bash\n\
         { printf 'args=%s\\n' \"$*\"\n\
           printf 'daemon=%s\\nisolate=%s\\nno_timeouts=%s\\ncache=%s\\ndata=%s\\n' \"$NX_DAEMON\" \"$NX_ISOLATE_PLUGINS\" \"$NX_PLUGIN_NO_TIMEOUTS\" \"$NX_CACHE_DIRECTORY\" \"$NX_WORKSPACE_DATA_DIRECTORY\"\n\
         } >> \"$NX_CALLS\"\n",
    );
    write_exe(
        &tools.join("bun"),
        &format!(
            "#!/usr/bin/env bash\n\
             case \"$1\" in\n\
               --version) echo {version} ;;\n\
               install) printf 'bun %s\\n' \"$*\" >> \"$NX_CALLS\"; mkdir -p node_modules/.bin; \
             cp \"$(dirname \"$0\")/nx-stub\" node_modules/.bin/nx ;;\n\
             esac\n"
        ),
    );
    write_exe(&tools.join("node"), "#!/bin/sh\nexit 0\n");
    std::process::Command::new("bash")
        .arg(repo.p.path().join("scripts/nx"))
        .args(args)
        .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
        .env("HOME", repo.p.path().join("home"))
        .env("XDG_CACHE_HOME", repo.p.path().join("cache"))
        .env("NX_CALLS", repo.p.path().join("nx-calls"))
        .env_remove("NX_CACHE_DIRECTORY")
        .env_remove("NX_WORKSPACE_DATA_DIRECTORY")
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn the_nx_wrapper_installs_the_locked_nx_once_and_keeps_its_cache_in_the_checkout() {
    let repo = BunRepo::new(&format!("bun {}\n", pinned_bun_version()));
    repo.p
        .write("package.json", "{}\n")
        .write("bun.lock", "{}\n");
    // The wrapper names its root by the logical path it was run through (`pwd`),
    // not a canonical one: macOS's temp dir sits behind the /var -> /private/var
    // symlink, so canonicalizing here would expect a path it never prints.
    let root = repo.p.path();
    let calls = || fs::read_to_string(repo.p.path().join("nx-calls")).unwrap_or_default();

    let out = run_nx_wrapper(&repo, &["show", "projects"], &[]);
    assert!(out.status.success(), "{out:?}");
    let expected = format!(
        "bun install --frozen-lockfile\nargs=show projects\ndaemon=false\nisolate=false\nno_timeouts=true\ncache={0}/.nx/cache\ndata={0}/.nx/workspace-data\n",
        root.display()
    );
    assert_eq!(
        calls(),
        expected,
        "first run: install, then Nx in this checkout's .nx/"
    );

    // A fresh install stamp: no reinstall. An explicit cache dir is honoured;
    // an ambient plugin-isolation or timeout setting is not, so a graph computed
    // from inside another Nx task never waits on plugin workers' load window.
    let _ = fs::remove_file(repo.p.path().join("nx-calls"));
    let out = run_nx_wrapper(
        &repo,
        &["graph"],
        &[
            ("NX_CACHE_DIRECTORY", "/elsewhere"),
            ("NX_ISOLATE_PLUGINS", "true"),
            ("NX_PLUGIN_NO_TIMEOUTS", "false"),
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(!calls().contains("bun install"), "{}", calls());
    assert!(
        calls().contains("args=graph\n") && calls().contains("cache=/elsewhere\n"),
        "{}",
        calls()
    );
    assert!(
        calls().contains("isolate=false\nno_timeouts=true\n"),
        "{}",
        calls()
    );

    // A lockfile newer than the install reinstalls before Nx runs.
    let _ = fs::remove_file(repo.p.path().join("nx-calls"));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.p.write("bun.lock", "{\"changed\":true}\n");
    let out = run_nx_wrapper(&repo, &["graph"], &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        calls().starts_with("bun install --frozen-lockfile\nargs=graph\n"),
        "{}",
        calls()
    );

    // So does a package.json newer than the install (a bumped Nx pin).
    let _ = fs::remove_file(repo.p.path().join("nx-calls"));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.p.write("package.json", "{\"changed\":true}\n");
    let out = run_nx_wrapper(&repo, &["graph"], &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        calls().starts_with("bun install --frozen-lockfile\nargs=graph\n"),
        "{}",
        calls()
    );
}

#[cfg(unix)]
#[test]
fn setup_check_reports_a_missing_pinned_bun_as_not_ready() {
    // bun installs and runs Nx, so a machine without the pinned one is not
    // ready, even with every other gate tool on PATH; with it, readiness moves
    // on to the setup stamp.
    let p = Project::new();
    let root = repo_root();
    for file in [
        "scripts/setup-check.sh",
        "scripts/setup-lib.sh",
        "scripts/bun.sh",
        ".tool-versions",
        "justfile",
        "rust-toolchain.toml",
    ] {
        p.write(file, &fs::read_to_string(root.join(file)).unwrap());
    }
    let tools = p.path().join("tools");
    for bin in [
        "rustc",
        "cargo",
        "just",
        "cargo-nextest",
        "cargo-llvm-cov",
        "actionlint",
        "shfmt",
        "shellcheck",
        "node",
        "ruby",
        "bundle",
    ] {
        write_exe(&tools.join(bin), "#!/bin/sh\nexit 0\n");
    }
    let check = |path: String| {
        std::process::Command::new("bash")
            .arg(p.path().join("scripts/setup-check.sh"))
            .env("PATH", path)
            .env("HOME", p.path().join("home"))
            .env("XDG_CACHE_HOME", p.path().join("cache"))
            .output()
            .unwrap()
    };
    let out = check(format!("{}:/usr/bin:/bin", tools.display()));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("missing tools: bun (the .tool-versions pin)"),
        "{stdout}"
    );

    write_exe(
        &p.path().join("pinned/bun"),
        &format!("#!/bin/sh\necho {}\n", pinned_bun_version()),
    );
    let out = check(format!(
        "{}:{}:/usr/bin:/bin",
        tools.display(),
        p.path().join("pinned").display()
    ));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("no setup stamp"), "{stdout}");
}
// llmlint: ignore-end[e2e_not_mocked]

// llmlint: ignore-block[e2e_not_mocked] the real setup.sh and setup-check.sh (with the real setup-lib.sh) run under bash; a test cannot own which gate tools a host has installed, nor let setup provision real rustup, cargo, just, Node or Ruby over the network, so only those binaries are stand-ins (each recording that it ran) on a PATH of the base tools
/// Under the shell coverage run (`tools/coverage/shcov.sh`), keep measuring the
/// script a journey starts with a cleared environment: shcov hands over the
/// snippet that records each bash process as `SHCOV_BASH_ENV`, and bash reads
/// `BASH_ENV`. Outside that run there is nothing to keep.
#[cfg(unix)]
fn keep_shell_coverage(cmd: &mut std::process::Command) -> &mut std::process::Command {
    if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
        cmd.env("BASH_ENV", snippet);
    }
    cmd
}

/// The first `name` on the test's own PATH, if any.
#[cfg(unix)]
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[cfg(unix)]
#[test]
fn setup_check_requires_the_shell_toolchain_and_follows_the_lockfiles() {
    // `just check` now runs shfmt, shellcheck and (through Ruby + Bundler)
    // bashcov, so a machine missing any of them is not ready, each named; and the
    // locked bashcov and Python environment are part of what a setup stamp vouches
    // for, so a change to either lockfile asks for setup again. PATH is only the base tools the readiness
    // check runs plus stand-ins for the gate tools, so "missing" means missing
    // even on a runner that ships shellcheck or Ruby in /usr/bin.
    let p = Project::new();
    let root = repo_root();
    for file in [
        "scripts/setup-check.sh",
        "scripts/setup-lib.sh",
        "scripts/bun.sh",
        ".tool-versions",
        "justfile",
        "rust-toolchain.toml",
        "Gemfile.lock",
        "uv.lock",
    ] {
        p.write(file, &fs::read_to_string(root.join(file)).unwrap());
    }
    let bin = p.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    for base in [
        "bash",
        "dirname",
        "cat",
        "grep",
        "head",
        "cut",
        "awk",
        "mkdir",
        "sha256sum",
        "shasum",
    ] {
        if let Some(real) = on_path(base) {
            std::os::unix::fs::symlink(real, bin.join(base)).unwrap();
        }
    }
    let gate_tools = [
        "rustc",
        "cargo",
        "just",
        "cargo-nextest",
        "cargo-llvm-cov",
        "actionlint",
        "shfmt",
        "shellcheck",
        "node",
        "ruby",
        "bundle",
    ];
    for tool in gate_tools {
        write_exe(&bin.join(tool), "#!/bin/sh\nexit 0\n");
    }
    write_exe(
        &bin.join("bun"),
        &format!("#!/bin/sh\necho {}\n", pinned_bun_version()),
    );
    let run = |script: &[&str]| {
        keep_shell_coverage(
            std::process::Command::new(bin.join("bash"))
                .args(script)
                .current_dir(p.path())
                .env_clear(),
        )
        .env("PATH", &bin)
        .env("HOME", p.path().join("home"))
        .output()
        .unwrap()
    };
    let out = run(&["-c", ". scripts/setup-lib.sh; _write_stamp"]);
    assert!(out.status.success(), "{out:?}");
    let out = run(&["scripts/setup-check.sh"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");

    for tool in ["shfmt", "shellcheck", "ruby", "bundle"] {
        fs::rename(bin.join(tool), p.path().join(tool)).unwrap();
        let out = run(&["scripts/setup-check.sh"]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{tool}: {stdout}");
        assert!(
            stdout.contains(&format!("missing tools: {tool}")),
            "{tool}: {stdout}"
        );
        assert!(stdout.contains("just setup"), "{tool}: {stdout}");
        fs::rename(p.path().join(tool), bin.join(tool)).unwrap();
    }

    for lock in ["Gemfile.lock", "uv.lock"] {
        let lock = p.path().join(lock);
        let locked = fs::read_to_string(&lock).unwrap();
        fs::write(&lock, format!("{locked}\n")).unwrap();
        let out = run(&["scripts/setup-check.sh"]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{}: {stdout}", lock.display());
        assert!(
            stdout.contains("toolchain or tool versions changed since last setup"),
            "{stdout}"
        );
        fs::write(&lock, locked).unwrap();
    }
    assert_eq!(run(&["scripts/setup-check.sh"]).status.code(), Some(0));
}

#[cfg(unix)]
#[test]
fn setup_refuses_to_provision_without_ruby_and_bundler_and_proceeds_with_them() {
    // Setup refuses a missing Ruby or Bundler before the toolchain: no stand-in,
    // rustup included, has run by then.
    let p = Project::new();
    let root = repo_root();
    for file in [
        "scripts/setup.sh",
        "scripts/setup-lib.sh",
        ".tool-versions",
        "justfile",
        "rust-toolchain.toml",
        "Gemfile.lock",
    ] {
        p.write(file, &fs::read_to_string(root.join(file)).unwrap());
    }
    let bin = p.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    for base in [
        "bash",
        "dirname",
        "cat",
        "grep",
        "head",
        "cut",
        "awk",
        "mkdir",
        "rm",
        "sha256sum",
        "shasum",
    ] {
        if let Some(real) = on_path(base) {
            std::os::unix::fs::symlink(real, bin.join(base)).unwrap();
        }
    }
    let calls = p.path().join("calls");
    for tool in [
        "rustup",
        "rustc",
        "cargo",
        "just",
        "cargo-nextest",
        "cargo-llvm-cov",
        "node",
        "ruby",
        "bundle",
    ] {
        write_exe(
            &bin.join(tool),
            &format!("#!/bin/sh\necho \"{tool} $*\" >> \"{}\"\n", calls.display()),
        );
    }
    let setup = || {
        let _ = fs::remove_file(&calls);
        let out = keep_shell_coverage(
            std::process::Command::new(bin.join("bash"))
                .arg("scripts/setup.sh")
                .current_dir(p.path())
                .env_clear(),
        )
        .env("PATH", &bin)
        .env("HOME", p.path().join("home"))
        .output()
        .unwrap();
        (out, fs::read_to_string(&calls).unwrap_or_default())
    };

    for missing in ["ruby", "bundle"] {
        fs::rename(bin.join(missing), p.path().join(missing)).unwrap();
        let (out, ran) = setup();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{missing}: {out:?}");
        assert!(
            stderr.contains("Ruby with Bundler is required to run bashcov"),
            "{missing}: {stderr}"
        );
        assert!(
            ran.is_empty(),
            "{missing}: setup provisioned before refusing: {ran}"
        );
        assert!(!p.path().join(".dev/setup.stamp").exists(), "{missing}");
        fs::rename(p.path().join(missing), bin.join(missing)).unwrap();
    }

    let (out, ran) = setup();
    assert!(out.status.success(), "{out:?}");
    assert!(ran.contains("rustup "), "{ran}");
    assert!(ran.contains("just actionlint-tools"), "{ran}");
    assert!(ran.contains("just bootstrap"), "{ran}");
    assert!(p.path().join(".dev/setup.stamp").exists());
}
// llmlint: ignore-end[e2e_not_mocked]

// llmlint: ignore-block[e2e_not_mocked] the real public installer runs under the host's /bin/sh; a test cannot own the host's OS/CPU, whether the kernel is translating it, or GitHub's release server, so only `uname`, `sysctl` and the forge download (`curl`, which records the URL it was asked for) are stood in
/// Run `scripts/install.sh` the way `curl … | sh` does, on a host whose `uname`
/// reports `os`/`arch` and whose `sysctl.proc_translated` is `translated` (no
/// `sysctl` at all when `None`). Returns the run and every URL the installer
/// asked the forge for.
#[cfg(unix)]
fn install_sh_on(os: &str, arch: &str, translated: Option<&str>) -> (std::process::Output, String) {
    let p = Project::new();
    let bin = p.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    for base in ["mktemp", "rm"] {
        let real = on_path(base).unwrap_or_else(|| panic!("test host lacks {base}"));
        std::os::unix::fs::symlink(real, bin.join(base)).unwrap();
    }
    write_exe(
        &bin.join("uname"),
        &format!("#!/bin/sh\ncase \"$1\" in -s) echo {os} ;; *) echo {arch} ;; esac\n"),
    );
    if let Some(value) = translated {
        write_exe(
            &bin.join("sysctl"),
            &format!(
                "#!/bin/sh\n[ \"$*\" = '-n sysctl.proc_translated' ] || exit 1\necho {value}\n"
            ),
        );
    }
    let fetched = p.path().join("fetched");
    // The forge has no such release, so the run stops at the first download.
    write_exe(
        &bin.join("curl"),
        &format!(
            "#!/bin/sh\nfor a; do last=\"$a\"; done\necho \"$last\" >>'{}'\nexit 22\n",
            fetched.display()
        ),
    );
    let out = std::process::Command::new("/bin/sh")
        .arg(repo_root().join("scripts/install.sh"))
        .env_clear()
        .env("PATH", &bin)
        .env("HOME", p.path())
        .env("LLMLINT_VERSION", "v9.9.9")
        .env("LLMLINT_INSTALL_DIR", p.path().join("installed"))
        .output()
        .unwrap();
    assert!(!p.path().join("installed").exists(), "{os}/{arch}: {out:?}");
    (out, fs::read_to_string(&fetched).unwrap_or_default())
}

#[cfg(unix)]
#[test]
fn install_sh_refuses_intel_macos_before_fetching_anything() {
    // Intel macOS is no longer released: an Intel Mac (whether or not it has
    // sysctl's translation key) is told so, and nothing is downloaded.
    for translated in [None, Some("0")] {
        let (out, fetched) = install_sh_on("Darwin", "x86_64", translated);
        assert_eq!(out.status.code(), Some(1), "{translated:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("Intel macOS (x86_64) is no longer supported"),
            "{translated:?}: {stderr}"
        );
        assert!(
            stderr.contains("cargo install llmlint --locked"),
            "{stderr}"
        );
        assert!(fetched.is_empty(), "{translated:?}: fetched {fetched}");
    }
}

#[cfg(unix)]
#[test]
fn install_sh_fetches_the_arm64_build_on_apple_silicon_and_every_other_platform_as_before() {
    let base = "https://github.com/nickderobertis/llmlint/releases/download/v9.9.9";
    for (os, arch, translated, asset) in [
        ("Darwin", "arm64", None, "aarch64-apple-darwin.tar.gz"),
        // A Rosetta shell on Apple Silicon reports x86_64 but is translated.
        ("Darwin", "x86_64", Some("1"), "aarch64-apple-darwin.tar.gz"),
        ("Linux", "x86_64", None, "x86_64-unknown-linux-gnu.tar.gz"),
        ("Linux", "aarch64", None, "aarch64-unknown-linux-gnu.tar.gz"),
        (
            "MINGW64_NT-10.0",
            "x86_64",
            None,
            "x86_64-pc-windows-msvc.zip",
        ),
    ] {
        let (out, fetched) = install_sh_on(os, arch, translated);
        assert_eq!(out.status.code(), Some(1), "{os}/{arch}: {out:?}");
        let archive = format!("{base}/llmlint-v9.9.9-{asset}");
        assert_eq!(fetched.lines().collect::<Vec<_>>(), [archive.as_str()]);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("download failed: {archive}")),
            "{os}/{arch}: {out:?}"
        );
    }
}
// llmlint: ignore-end[e2e_not_mocked]

/// The justfile's pool-maintenance recipes delegate to the scripts that own the
/// maintenance and its pins (pool-maintenance/), so that project — and the
/// budget whose figure they time — never reads the justfile, and a justfile
/// edit never selects the budget's two workspace builds.
#[test]
fn the_pool_maintenance_recipes_delegate_to_the_pool_maintenance_scripts() {
    for (recipe, line) in [
        ("pool-maintenance", "bash pool-maintenance/maintain.sh"),
        ("bootstrap", "bash pool-maintenance/install-pruner.sh"),
    ] {
        let out = std::process::Command::new("just")
            .args(["--dry-run", recipe])
            .current_dir(repo_root())
            .output()
            .expect("`just` is a required dev tool (see scripts/setup-lib.sh)");
        assert!(out.status.success(), "{recipe}: {out:?}");
        let echoed = String::from_utf8_lossy(&out.stderr);
        assert!(
            echoed.lines().any(|l| l.trim() == line),
            "`just {recipe}` must run `{line}`: {echoed}"
        );
    }
}

/// `just upgrade` refreshes every Cargo lockfile — the root workspace's and the
/// separate llmlint-test workspace's — before it re-runs the full sweep, so an
/// upgrade never leaves one workspace's dependencies behind.
#[test]
fn upgrade_refreshes_both_cargo_workspaces_before_the_full_sweep() {
    let out = std::process::Command::new("just")
        .args(["--dry-run", "upgrade"])
        .current_dir(repo_root())
        .output()
        .expect("`just` is a required dev tool (see scripts/setup-lib.sh)");
    assert!(out.status.success(), "{out:?}");
    let echoed = String::from_utf8_lossy(&out.stderr);
    let lines: Vec<&str> = echoed.lines().map(str::trim).collect();
    let at = |line: &str| {
        lines
            .iter()
            .position(|l| *l == line)
            .unwrap_or_else(|| panic!("`just upgrade` must run `{line}`: {echoed}"))
    };
    let sweep = at("just check --all");
    assert!(at("cargo update") < sweep, "{echoed}");
    assert!(
        at("cargo update --manifest-path llmlint-test/Cargo.toml") < sweep,
        "{echoed}"
    );
    let inputs = at("node llmlint-ui/release/inputs.mjs");
    assert!(
        at("cargo update --manifest-path llmlint-ui/Cargo.toml") < inputs && inputs < sweep,
        "{echoed}"
    );
}

// llmlint: ignore-block[e2e_not_mocked] the real setup.sh, setup-lib.sh and session hook run under bash; a test cannot let them download rustup, just or cargo tools, nor install the released llmlint, so those binaries (rustup and its installer, cargo, just) are stand-ins recording each call, on a PATH of base tools that deliberately has no flock
/// A scratch checkout holding the real setup scripts, with a PATH of the base
/// tools they use (no `flock`, as on stock macOS) and stand-ins for everything
/// setup would install or call, each appending its argv to `calls`. `just
/// bootstrap` takes a second, so a provisioning job holds its lock long enough
/// for a second one to meet it, and while a file named `hold-just-bootstrap` is
/// in the checkout it waits for that file to go. A file named `fail-<tool>` in the checkout makes
/// that stand-in fail, and `fail-<tool>-<first argument>` makes only that call
/// fail. `curl` serves the rustup installer, which lays down a recording
/// `rustup` in `$HOME/.cargo/bin`.
#[cfg(unix)]
struct SetupHost {
    p: Project,
    bin: PathBuf,
    calls: PathBuf,
}

#[cfg(unix)]
impl SetupHost {
    fn new() -> Self {
        let p = Project::new();
        let root = repo_root();
        for file in [
            "scripts/setup.sh",
            "scripts/setup-lib.sh",
            "scripts/session-setup.sh",
            "scripts/bun.sh",
            ".tool-versions",
            "justfile",
            "rust-toolchain.toml",
            "Gemfile.lock",
        ] {
            p.write(file, &fs::read_to_string(root.join(file)).unwrap());
        }
        let bin = p.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for base in [
            "bash",
            "sh",
            "dirname",
            "cat",
            "grep",
            "head",
            "cut",
            "awk",
            "mkdir",
            "rm",
            "ln",
            "mv",
            "sleep",
            "setsid",
            "nohup",
            "sha256sum",
            "shasum",
            "chmod",
        ] {
            if let Some(real) = on_path(base) {
                std::os::unix::fs::symlink(real, bin.join(base)).unwrap();
            }
        }
        assert!(!bin.join("flock").exists());
        let calls = p.path().join("calls");
        let root = p.path().display();
        let record = |tool: &str, then: &str| {
            format!(
                "#!/bin/sh\necho \"{tool} $*\" >> \"{}\"\n\
                 [ ! -e '{root}/fail-{tool}' ] || exit 3\n\
                 [ ! -e \"{root}/fail-{tool}-$1\" ] || exit 3\n{then}",
                calls.display()
            )
        };
        for tool in [
            "rustup",
            "rustc",
            "cargo",
            "cargo-nextest",
            "cargo-llvm-cov",
            "actionlint",
            "shfmt",
            "shellcheck",
            "node",
            "ruby",
            "bundle",
        ] {
            write_exe(&bin.join(tool), &record(tool, ""));
        }
        write_exe(
            &bin.join("just"),
            &record(
                "just",
                &format!(
                    "[ \"$1\" != bootstrap ] || sleep 1\n\
                     while [ \"$1\" = bootstrap ] && [ -e '{root}/hold-just-bootstrap' ]; do sleep 0.1; done\n"
                ),
            ),
        );
        write_exe(
            &bin.join("bun"),
            &format!("#!/bin/sh\necho {}\n", pinned_bun_version()),
        );
        let rustup = record("rustup", "");
        let just = record("just", "[ \"$1\" != bootstrap ] || sleep 1\n");
        write_exe(
            &bin.join("curl"),
            &record(
                "curl",
                &format!(
                    "case \"$*\" in\n*just.systems*) cat <<'INSTALLER'\n\
                     echo \"just-installer $*\" >> '{calls}'\n\
                     while [ $# -gt 0 ]; do [ \"$1\" != --to ] || dir=\"$2\"; shift; done\n\
                     [ ! -e '{root}/just-installer-noop' ] || exit 0\n\
                     cat > \"$dir/just\" <<'JUST'\n{just}JUST\n\
                     chmod +x \"$dir/just\"\nINSTALLER\n;;\n\
                     *) cat <<'INSTALLER'\nmkdir -p \"$HOME/.cargo/bin\"\n\
                     cat > \"$HOME/.cargo/bin/rustup\" <<'RUSTUP'\n{rustup}RUSTUP\n\
                     chmod +x \"$HOME/.cargo/bin/rustup\"\nINSTALLER\n;;\nesac\n",
                    calls = calls.display()
                ),
            ),
        );
        SetupHost { p, bin, calls }
    }

    fn home(&self) -> PathBuf {
        self.p.path().join("home")
    }

    fn mark(&self, name: &str) {
        fs::write(self.p.path().join(name), "").unwrap();
    }

    fn command(&self, script: &str, env: &[(&str, &str)]) -> std::process::Command {
        let mut cmd = std::process::Command::new(self.bin.join("bash"));
        keep_shell_coverage(cmd.arg(script).current_dir(self.p.path()).env_clear())
            .env("PATH", &self.bin)
            .env("HOME", self.home());
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd
    }

    fn run(&self, script: &str, env: &[(&str, &str)]) -> std::process::Output {
        self.command(script, env).output().unwrap()
    }

    /// Record a setup stamp for the current pins, as a finished setup would.
    fn stamp(&self) {
        let out = self
            .command("-c", &[])
            .arg(". scripts/setup-lib.sh; _write_stamp")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.calls)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.p.path().join(".dev/setup.log")).unwrap_or_default()
    }

    /// Wait for every provisioning job to finish: each removes its own pid file,
    /// and its holder the lock, as it exits. The bound only guards against a
    /// job that hangs.
    fn wait_for_provisioning(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !self.lock_files().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "the provisioning job never finished; files: {:?}; calls: {:?}; log: {}",
                self.lock_files(),
                self.calls(),
                self.log()
            );
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Replace the stand-in for `tool` with a script that runs `body` before
    /// handing its arguments to the real one, `$real`.
    fn wrap(&self, tool: &str, body: &str) {
        let real = on_path(tool).unwrap();
        fs::remove_file(self.bin.join(tool)).unwrap();
        write_exe(
            &self.bin.join(tool),
            &format!(
                "#!/bin/bash\nreal='{}'\nroot='{}'\n{body}\nexec \"$real\" \"$@\"\n",
                real.display(),
                self.p.path().display()
            ),
        );
    }

    /// The files the lock leaves in `.dev/` besides the log and stamp.
    fn lock_files(&self) -> Vec<String> {
        let Ok(dir) = fs::read_dir(self.p.path().join(".dev")) else {
            return Vec::new();
        };
        let mut names: Vec<String> = dir
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("provision"))
            .collect();
        names.sort();
        names
    }
}

#[cfg(unix)]
#[test]
fn setup_prints_one_line_on_success_and_stops_naming_a_failed_step() {
    let host = SetupHost::new();
    let out = host.run("scripts/setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(printed.lines().count(), 1, "{printed}");
    assert!(printed.starts_with("setup: ready"), "{printed}");
    assert!(host.p.path().join(".dev/setup.stamp").exists());

    let stops_at = |step: &str, never: &str| {
        let _ = fs::remove_file(host.p.path().join(".dev/setup.stamp"));
        let _ = fs::remove_file(&host.calls);
        let out = host.run("scripts/setup.sh", &[]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{step}: {out:?}");
        assert!(
            stderr.contains(&format!("setup: {step}")) && stderr.contains(" failed"),
            "{step}: {stderr}"
        );
        assert!(
            !host.calls().iter().any(|c| c.starts_with(never)),
            "{step}: {:?}",
            host.calls()
        );
        assert!(!host.p.path().join(".dev/setup.stamp").exists(), "{step}");
    };

    // `just` missing and its installer's download failing: setup stops on that
    // step, by name, before anything else runs, and installs no `just`.
    fs::rename(host.bin.join("just"), host.p.path().join("just")).unwrap();
    host.mark("fail-curl");
    stops_at("installing just ", "rustup");
    assert!(!host.home().join(".local/bin/just").exists());
    fs::rename(host.p.path().join("just"), host.bin.join("just")).unwrap();
    fs::remove_file(host.p.path().join("fail-curl")).unwrap();

    // The pinned toolchain cannot be installed: nothing after it runs.
    host.mark("fail-rustup-show");
    stops_at("installing the rust-toolchain.toml toolchain", "cargo");
    fs::remove_file(host.p.path().join("fail-rustup-show")).unwrap();

    // A failed cargo-tool install stops setup with that step's name.
    fs::remove_file(host.bin.join("cargo-nextest")).unwrap();
    host.mark("fail-cargo");
    stops_at("cargo install cargo-nextest ", "just ");
    fs::remove_file(host.p.path().join("fail-cargo")).unwrap();
    write_exe(&host.bin.join("cargo-nextest"), "#!/bin/sh\n");

    // `just bootstrap`, the last step, failing leaves no stamp either.
    host.mark("fail-just-bootstrap");
    stops_at("just bootstrap", "never-called");
}

#[cfg(unix)]
#[test]
fn setup_installs_rustup_when_it_is_missing_and_stops_when_its_download_fails() {
    let host = SetupHost::new();
    fs::remove_file(host.bin.join("rustup")).unwrap();
    host.mark("fail-curl");
    let out = host.run("scripts/setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("setup: installing rustup failed"),
        "{out:?}"
    );
    assert!(!host.home().join(".cargo/bin/rustup").exists());

    fs::remove_file(host.p.path().join("fail-curl")).unwrap();
    let out = host.run("scripts/setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    let calls = host.calls();
    let at = |call: &str| calls.iter().position(|c| c.starts_with(call)).unwrap();
    assert!(
        at("curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs") < at("rustup show"),
        "{calls:?}"
    );
    assert!(host.home().join(".cargo/bin/rustup").exists());
}

/// Run setup after replacing `from` with `to` in one of its pin files.
#[cfg(unix)]
fn setup_with_pin_edit(host: &SetupHost, file: &str, from: &str, to: &str) -> std::process::Output {
    let path = host.p.path().join(file);
    let text = fs::read_to_string(&path).unwrap();
    let edited = text.replacen(from, to, 1);
    assert_ne!(edited, text, "{file} holds no {from:?}");
    fs::write(&path, edited).unwrap();
    let _ = fs::remove_file(&host.calls);
    host.run("scripts/setup.sh", &[])
}

#[cfg(unix)]
#[test]
fn setup_installs_just_and_cargo_tools_at_their_pins_or_the_latest_without_one() {
    let host = SetupHost::new();
    fs::remove_file(host.bin.join("just")).unwrap();
    fs::remove_file(host.bin.join("cargo-nextest")).unwrap();
    let out = host.run("scripts/setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    let calls = host.calls();
    let has = |call: &str| calls.iter().any(|c| c == call);
    let pin = |file: &str, key: &str| {
        fs::read_to_string(host.p.path().join(file))
            .unwrap()
            .lines()
            .find_map(|l| {
                l.strip_prefix(key)
                    .map(|v| v.trim_matches(|c| " :=\"".contains(c)).to_string())
            })
            .unwrap()
    };
    let just_pin = pin(".tool-versions", "just ");
    let nextest_pin = pin("justfile", "nextest-version");
    let local_bin = host.home().join(".local/bin");
    assert!(
        has(&format!(
            "just-installer --to {} --tag {just_pin}",
            local_bin.display()
        )),
        "{calls:?}"
    );
    assert!(
        has(&format!(
            "cargo install --quiet cargo-nextest --locked --version {nextest_pin}"
        )),
        "{calls:?}"
    );

    // With the pins gone, the same steps install the latest releases.
    fs::remove_file(local_bin.join("just")).unwrap();
    fs::remove_file(host.p.path().join(".dev/setup.stamp")).unwrap();
    let out = setup_with_pin_edit(&host, ".tool-versions", &format!("just {just_pin}"), "");
    assert!(out.status.success(), "{out:?}");
    assert!(
        host.calls()
            .contains(&format!("just-installer --to {}", local_bin.display())),
        "{:?}",
        host.calls()
    );
    let out = setup_with_pin_edit(
        &host,
        "justfile",
        &format!("nextest-version := \"{nextest_pin}\""),
        "",
    );
    assert!(out.status.success(), "{out:?}");
    assert!(
        host.calls()
            .contains(&"cargo install --quiet cargo-nextest --locked".to_string()),
        "{:?}",
        host.calls()
    );
}

#[cfg(unix)]
#[test]
fn setup_names_what_it_lacks_before_installing_just_or_rustup() {
    let host = SetupHost::new();
    let stops = |needle: &str| {
        let _ = fs::remove_file(&host.calls);
        let out = host.run("scripts/setup.sh", &[]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{needle}: {out:?}");
        assert!(stderr.contains(needle), "{needle}: {stderr}");
        host.calls()
    };

    // No just and no curl to fetch it.
    fs::rename(host.bin.join("just"), host.p.path().join("just")).unwrap();
    fs::rename(host.bin.join("curl"), host.p.path().join("curl")).unwrap();
    assert!(stops("curl is required to install just").is_empty());
    // An unreadable pin file is named, not read as "no pin".
    fs::rename(host.p.path().join("curl"), host.bin.join("curl")).unwrap();
    fs::rename(
        host.p.path().join(".tool-versions"),
        host.p.path().join("tool-versions"),
    )
    .unwrap();
    let calls = stops("cannot read .tool-versions");
    assert!(!calls.iter().any(|c| c.starts_with("curl")), "{calls:?}");
    fs::rename(
        host.p.path().join("tool-versions"),
        host.p.path().join(".tool-versions"),
    )
    .unwrap();
    // Nowhere to put it.
    fs::create_dir_all(host.home()).unwrap();
    fs::write(host.home().join(".local"), "").unwrap();
    assert!(stops("cannot create").is_empty());
    fs::remove_file(host.home().join(".local")).unwrap();
    fs::rename(host.p.path().join("just"), host.bin.join("just")).unwrap();

    // just is there but Node is not: setup stops before the toolchain.
    fs::rename(host.bin.join("node"), host.p.path().join("node")).unwrap();
    let calls = stops("Node is required to run Nx");
    assert!(!calls.iter().any(|c| c.starts_with("rustup")), "{calls:?}");
    fs::rename(host.p.path().join("node"), host.bin.join("node")).unwrap();

    // No rustup and no curl to fetch it.
    fs::remove_file(host.bin.join("rustup")).unwrap();
    fs::remove_file(host.bin.join("curl")).unwrap();
    let calls = stops("curl is required to install rustup");
    assert!(!calls.iter().any(|c| c.starts_with("cargo")), "{calls:?}");
}

#[cfg(unix)]
#[test]
fn setup_says_only_ready_when_oneharness_is_on_path_too() {
    let host = SetupHost::new();
    write_exe(&host.bin.join("oneharness"), "#!/bin/sh\n");
    let out = host.run("scripts/setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "setup: ready\n");
    assert!(out.stderr.is_empty(), "{out:?}");
}

#[cfg(unix)]
#[test]
fn setup_installs_a_missing_just_and_stops_when_the_installer_leaves_none() {
    let host = SetupHost::new();
    fs::remove_file(host.bin.join("just")).unwrap();
    host.mark("just-installer-noop");
    let out = host.run("scripts/setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("the just installer finished but just is not in"),
        "{out:?}"
    );
    assert!(!host.p.path().join(".dev/setup.stamp").exists());

    fs::remove_file(host.p.path().join("just-installer-noop")).unwrap();
    let out = host.run("scripts/setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(host.home().join(".local/bin/just").exists());
    let calls = host.calls();
    let fetched = calls
        .iter()
        .position(|c| c.starts_with("curl") && c.ends_with("https://just.systems/install.sh"))
        .unwrap_or_else(|| panic!("{calls:?}"));
    // The installed just, found on the PATH setup extends, runs the later steps.
    let used = calls
        .iter()
        .position(|c| c == "just bootstrap")
        .unwrap_or_else(|| panic!("{calls:?}"));
    assert!(fetched < used, "{calls:?}");
}

#[cfg(unix)]
#[test]
fn the_session_hook_does_nothing_when_ci_is_set() {
    let host = SetupHost::new();
    for (name, value) in [("CI", "true"), ("GITHUB_ACTIONS", "true")] {
        let out = host.run("scripts/session-setup.sh", &[(name, value)]);
        assert!(out.status.success(), "{name}: {out:?}");
        assert!(
            out.stdout.is_empty() && out.stderr.is_empty(),
            "{name}: {out:?}"
        );
        assert!(!host.p.path().join(".dev").exists(), "{name}");
    }
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn the_session_hook_only_advises_under_llmlint_no_auto_setup() {
    let host = SetupHost::new();
    let out = host.run(
        "scripts/session-setup.sh",
        &[("LLMLINT_NO_AUTO_SETUP", "1")],
    );
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.contains("ACTION: run 'just setup'"), "{stdout}");
    assert!(!host.p.path().join(".dev").exists());
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn llmlint_no_auto_setup_still_installs_llmlint_into_a_ready_environment() {
    let host = SetupHost::new();
    host.stamp();
    let out = host.run(
        "scripts/session-setup.sh",
        &[("LLMLINT_NO_AUTO_SETUP", "1")],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Installing the released llmlint"),
        "{out:?}"
    );
    host.wait_for_provisioning();
    assert_eq!(host.calls(), ["just setup-llmlint"]);
}

#[cfg(unix)]
#[test]
fn the_session_hook_names_an_unwritable_log_and_launches_nothing() {
    let host = SetupHost::new();
    // A file where .dev/ belongs: neither the log nor the lock can be made.
    fs::write(host.p.path().join(".dev"), "").unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Cannot write")
            && String::from_utf8_lossy(&out.stderr).contains(".dev/setup.log"),
        "{out:?}"
    );
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn the_session_hook_stops_on_a_lock_whose_pid_is_not_a_process_id() {
    let host = SetupHost::new();
    let lock = host.p.path().join(".dev/provision.lock");
    fs::create_dir_all(host.p.path().join(".dev")).unwrap();
    fs::write(&lock, "garbage").unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("not a process id") && stderr.contains("delete"),
        "{stderr}"
    );
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        "garbage",
        "a lock it did not take stays"
    );
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn two_session_hooks_without_flock_provision_once_then_install_llmlint() {
    let host = SetupHost::new();
    // Both jobs reach `ln` before either has linked, and `ln` reports success
    // even when it loses, as uutils' mkdir does: only the job whose file the
    // lock then is may provision.
    host.wrap("ln", "sleep 0.5\n\"$real\" \"$@\" 2>/dev/null\nexit 0");
    let hooks: Vec<_> = (0..2)
        .map(|_| {
            host.command("scripts/session-setup.sh", &[])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for hook in hooks {
        let out = hook.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(stdout.lines().count(), 1, "{stdout}");
        assert!(
            stdout.contains("provisioning in the background"),
            "{stdout}"
        );
    }
    host.wait_for_provisioning();
    let calls = host.calls();
    let count = |call: &str| calls.iter().filter(|c| c.as_str() == call).count();
    assert_eq!(count("just bootstrap"), 1, "{calls:?}; log: {}", host.log());
    assert_eq!(
        count("just setup-llmlint"),
        1,
        "{calls:?}; log: {}",
        host.log()
    );
    // The llmlint install starts only once setup has provisioned the toolchain.
    let at = |call: &str| calls.iter().position(|c| c == call).unwrap();
    assert!(at("just bootstrap") < at("just setup-llmlint"), "{calls:?}");
    assert!(host.p.path().join(".dev/setup.stamp").exists());
    assert!(host.lock_files().is_empty(), "{:?}", host.lock_files());
}
#[cfg(unix)]
#[test]
fn the_session_hook_returns_while_provisioning_is_still_running() {
    let host = SetupHost::new();
    host.mark("hold-just-bootstrap");
    let mut hook = host
        .command("scripts/session-setup.sh", &[])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Provisioning cannot finish while the hold is in place, so a hook that
    // waited for it would never exit here.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while hook.try_wait().unwrap().is_none() {
        if std::time::Instant::now() >= deadline {
            let _ = hook.kill();
            fs::remove_file(host.p.path().join("hold-just-bootstrap")).unwrap();
            panic!(
                "the hook waited for provisioning; calls: {:?}",
                host.calls()
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let out = hook.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("provisioning in the background"),
        "{out:?}"
    );
    // The handshake: the job is inside the held `just bootstrap`, with the
    // llmlint install still ahead of it, after the hook has already returned.
    while !host.calls().iter().any(|c| c == "just bootstrap") {
        assert!(std::time::Instant::now() < deadline, "log: {}", host.log());
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(
        !host.calls().iter().any(|c| c == "just setup-llmlint"),
        "{:?}",
        host.calls()
    );

    fs::remove_file(host.p.path().join("hold-just-bootstrap")).unwrap();
    host.wait_for_provisioning();
    let calls = host.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.as_str() == "just setup-llmlint")
            .count(),
        1,
        "{calls:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_ready_session_hands_only_the_llmlint_install_to_its_recipe() {
    let host = SetupHost::new();
    host.stamp();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[llmlint] Installing the released llmlint in the background (log: .dev/setup.log).\n"
    );
    host.wait_for_provisioning();
    assert_eq!(host.calls(), ["just setup-llmlint"]);

    // With llmlint on PATH too, the hook is silent and launches nothing.
    write_exe(&host.bin.join("llmlint"), "#!/bin/sh\n");
    fs::remove_file(&host.calls).unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(!host.calls.exists(), "{:?}", host.calls());
}

/// The pid of a process that has exited.
#[cfg(unix)]
fn dead_pid() -> u32 {
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    dead
}

#[cfg(unix)]
#[test]
fn the_session_hook_replaces_a_lock_its_holder_died_holding() {
    let host = SetupHost::new();
    let dead = dead_pid();
    fs::create_dir_all(host.p.path().join(".dev")).unwrap();
    fs::write(host.p.path().join(".dev/provision.lock"), dead.to_string()).unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    assert!(
        host.calls().iter().any(|c| c == "just setup-llmlint"),
        "{:?}; log: {}",
        host.calls(),
        host.log()
    );
    assert!(host.lock_files().is_empty(), "{:?}", host.lock_files());
}
#[cfg(unix)]
#[test]
fn a_job_arriving_while_a_stale_lock_is_replaced_cannot_take_it() {
    let host = SetupHost::new();
    let dead = dead_pid();
    fs::create_dir_all(host.p.path().join(".dev")).unwrap();
    fs::write(host.p.path().join(".dev/provision.lock"), dead.to_string()).unwrap();
    // Two jobs read the dead pid and set out to reclaim the lock. The first to
    // get there waits for the second, which then waits until the first has a
    // live lock in place, so it acts on a pid that is no longer the holder.
    // Whichever job then writes `.dev/provision.lock` over another file stops
    // there until a third session has started and its hook has returned.
    let gates = format!(
        "lock=\"$root/.dev/provision.lock\"\n\
         claim() {{\n\
         n=1; until (set -C; : >\"$root/claim-$n\") 2>/dev/null; do n=$((n + 1)); done\n\
         if [ $n = 1 ]; then\n\
         for ((k = 0; k < 50; k++)); do [ -e \"$root/claim-2\" ] && break; sleep 0.1; done\n\
         elif [ $n = 2 ]; then\n\
         for ((k = 0; k < 100; k++)); do\n\
         h=\"$(cat \"$lock\" 2>/dev/null)\" && [ -n \"$h\" ] && [ \"$h\" != {dead} ] && break\n\
         sleep 0.1; done\n\
         fi\n}}\n\
         replace() {{\n\
         : >\"$root/replacing\"\n\
         for ((k = 0; k < 100; k++)); do [ -e \"$root/third-done\" ] && break; sleep 0.1; done\n}}\n"
    );
    host.wrap(
        "ln",
        &format!("{gates}case \"$*\" in *provision.reclaim.*) claim ;; esac"),
    );
    host.wrap(
        "mv",
        &format!(
            "{gates}case \"$*\" in\n\"-- .dev/provision.lock \"*) claim ;;\n\
             *\" .dev/provision.lock\") replace ;;\nesac"
        ),
    );
    let spawn = || {
        host.command("scripts/session-setup.sh", &[])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let hooks = [spawn(), spawn()];
    let replacing = host.p.path().join("replacing");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !replacing.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "no job replaced the stale lock; calls: {:?}; log: {}",
            host.calls(),
            host.log()
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // A third session while the lock is being replaced: it reports the
    // provisioning under way, and its job must not take the lock.
    let third = spawn().wait_with_output().unwrap();
    host.mark("third-done");
    assert!(third.status.success(), "{third:?}");
    assert!(
        String::from_utf8_lossy(&third.stdout).contains("provisioning in the background"),
        "{third:?}"
    );
    for hook in hooks {
        let out = hook.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
    }
    host.wait_for_provisioning();
    assert!(
        host.p.path().join("claim-2").exists(),
        "both jobs reclaimed"
    );
    let calls = host.calls();
    let count = |call: &str| calls.iter().filter(|c| c.as_str() == call).count();
    assert_eq!(count("just bootstrap"), 1, "{calls:?}; log: {}", host.log());
    assert_eq!(count("just setup-llmlint"), 1, "{calls:?}");
}
#[cfg(unix)]
#[test]
fn a_launch_that_fails_releases_the_lock_so_the_next_session_provisions() {
    let host = SetupHost::new();
    host.stamp();
    let launchers: Vec<_> = ["setsid", "nohup"]
        .into_iter()
        .filter(|l| host.bin.join(l).exists())
        .collect();
    for launcher in &launchers {
        let real = host.p.path().join(format!("real-{launcher}"));
        fs::rename(host.bin.join(launcher), &real).unwrap();
        write_exe(
            &host.bin.join(launcher),
            &format!("#!/bin/sh\necho '{launcher}: cannot run bash' >&2\nexit 126\n"),
        );
    }
    let out = host.run("scripts/session-setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("The background setup did not start"),
        "{out:?}"
    );
    assert!(host.log().contains("cannot run bash"), "{}", host.log());
    assert!(!host.p.path().join(".dev/provision.lock").exists());
    assert!(host.calls().is_empty(), "{:?}", host.calls());

    for launcher in &launchers {
        fs::remove_file(host.bin.join(launcher)).unwrap();
        fs::rename(
            host.p.path().join(format!("real-{launcher}")),
            host.bin.join(launcher),
        )
        .unwrap();
    }
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    assert_eq!(host.calls(), ["just setup-llmlint"]);
}

/// `script` (the hook, with `args`) run in the foreground against a lock
/// `prepare` set up, so its verdict on that lock is read as soon as it exits.
#[cfg(unix)]
fn run_against(
    host: &SetupHost,
    args: &[&str],
    prepare: impl FnOnce(&Path),
) -> std::process::Output {
    let dev = host.p.path().join(".dev");
    fs::create_dir_all(&dev).unwrap();
    prepare(&dev.join("provision.lock"));
    host.command("scripts/session-setup.sh", &[])
        .args(args)
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn the_session_hook_leaves_a_held_lock_and_names_one_it_cannot_judge() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };

    // A lock a live process holds: the hook reports the provisioning under way,
    // launches nothing, and touches nothing.
    let host = SetupHost::new();
    let live = std::process::id().to_string();
    let out = run_against(&host, &[], |lock| fs::write(lock, &live).unwrap());
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(
        stdout.contains("provisioning in the background"),
        "{stdout}"
    );
    assert_eq!(
        fs::read_to_string(host.p.path().join(".dev/provision.lock")).unwrap(),
        live
    );
    assert!(host.log().is_empty(), "{}", host.log());
    assert!(host.calls().is_empty(), "{:?}", host.calls());

    // Only a positive pid is one: a pid of 0, however spelled, would make
    // `kill -0` ask after the hook's own process group, and the lock is never
    // empty, since it is linked only once it holds its pid.
    for bad in ["", "0", "00", "-1", "12x"] {
        let host = SetupHost::new();
        let out = run_against(&host, &[], |lock| fs::write(lock, bad).unwrap());
        assert_eq!(out.status.code(), Some(1), "{bad:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr)
                .contains(&format!("holds '{bad}', not a process id; delete it")),
            "{out:?}"
        );
        assert_eq!(
            fs::read_to_string(host.p.path().join(".dev/provision.lock")).unwrap(),
            bad,
            "a lock it did not take stays"
        );
        assert!(host.calls().is_empty(), "{:?}", host.calls());
    }

    // An unreadable pid is named, with its cause.
    let host = SetupHost::new();
    let out = run_against(&host, &[], |lock| {
        fs::write(lock, "1").unwrap();
        mode(lock, 0o000);
    });
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    mode(&host.p.path().join(".dev/provision.lock"), 0o644);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("Permission denied") && stderr.contains("cannot read"),
        "{stderr}"
    );
}

/// The hook's verdict, and the job's log, on a job that stops before it can
/// take the lock: the hook says it did not start, and the lock is as it was.
#[cfg(unix)]
fn assert_did_not_start(host: &SetupHost, out: &std::process::Output, cause: &str) {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("The background setup did not start"),
        "{out:?}"
    );
    assert!(host.log().contains(cause), "{}", host.log());
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn a_job_that_cannot_take_the_lock_names_the_cause_and_leaves_it() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let dead = dead_pid().to_string();

    // A stale lock in a directory the job cannot change: the log is writable,
    // so the hook launches it, and the job cannot write its pid.
    let host = SetupHost::new();
    let dev = host.p.path().join(".dev");
    let out = run_against(&host, &[], |lock| {
        fs::write(lock, &dead).unwrap();
        fs::write(dev.join("setup.log"), "").unwrap();
        mode(&dev, 0o555);
    });
    mode(&dev, 0o755);
    assert_did_not_start(&host, &out, "Permission denied");
    assert!(host
        .log()
        .contains("session-setup: cannot write .dev/provision."));
    assert_eq!(
        fs::read_to_string(dev.join("provision.lock")).unwrap(),
        dead
    );

    // A filesystem with no hard links: no lock can be made.
    let host = SetupHost::new();
    host.wrap("ln", "echo \"ln: $*: Operation not supported\" >&2\nexit 1");
    let out = run_against(&host, &[], |_| {});
    assert_did_not_start(&host, &out, "cannot take .dev/provision.lock (ln: ");
    assert!(
        host.log().contains("Operation not supported"),
        "{}",
        host.log()
    );
    assert!(host.lock_files().is_empty(), "{:?}", host.lock_files());

    // A stale lock that cannot be replaced stays, named with mv's cause, and
    // the claim on it is released.
    let host = SetupHost::new();
    host.wrap("mv", "echo \"mv: $*: Operation not permitted\" >&2\nexit 1");
    let out = run_against(&host, &[], |lock| fs::write(lock, &dead).unwrap());
    assert_did_not_start(
        &host,
        &out,
        "session-setup: cannot replace .dev/provision.lock (mv: -- .dev/provision.",
    );
    assert!(
        host.log().contains(&format!(
            "Operation not permitted); it still names exited process {dead}"
        )),
        "{}",
        host.log()
    );
    assert_eq!(
        fs::read_to_string(host.p.path().join(".dev/provision.lock")).unwrap(),
        dead
    );
    assert_eq!(host.lock_files(), ["provision.lock"]);

    // A claim that cannot be removed once the stale lock is replaced stays,
    // named with rm's cause; deleting it, as the message says, recovers.
    let host = SetupHost::new();
    host.stamp();
    let claim = format!(".dev/provision.reclaim.{dead}");
    host.wrap(
        "rm",
        "case \"$*\" in *provision.reclaim.*) echo \"rm: cannot remove '$2': Read-only file system\" >&2; exit 1 ;; esac",
    );
    // The job, run here in the foreground: its hook has already returned once
    // the lock names the job.
    let out = run_against(&host, &["--provision"], |lock| {
        fs::write(lock, &dead).unwrap()
    });
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(host.calls().is_empty(), "{:?}", host.calls());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(&format!(
            "session-setup: cannot remove {claim} (rm: cannot remove '{claim}': Read-only \
             file system); it stays, and .dev/provision.lock names this job, so the next \
             session replaces it; delete it once no setup is running"
        )),
        "{out:?}"
    );
    assert_eq!(
        host.lock_files(),
        ["provision.lock", &claim[".dev/".len()..]]
    );
    let job = fs::read_to_string(host.p.path().join(".dev/provision.lock")).unwrap();
    assert_ne!(job, dead, "the lock was replaced by the job's own");
    assert_eq!(fs::read_to_string(host.p.path().join(&claim)).unwrap(), job);
    fs::remove_file(host.bin.join("rm")).unwrap();
    std::os::unix::fs::symlink(on_path("rm").unwrap(), host.bin.join("rm")).unwrap();
    fs::remove_file(host.p.path().join(&claim)).unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    assert_eq!(host.calls(), ["just setup-llmlint"]);

    // A claim on the stale lock left by a job that died is named, never
    // waited on for ever.
    let host = SetupHost::new();
    let dev = host.p.path().join(".dev");
    let claim = format!("provision.reclaim.{dead}");
    let out = run_against(&host, &[], |lock| {
        fs::write(lock, &dead).unwrap();
        fs::write(dev.join(&claim), &dead).unwrap();
    });
    assert_did_not_start(
        &host,
        &out,
        &format!(
            ".dev/{claim} was left by a job that died replacing .dev/provision.lock; delete both"
        ),
    );
    assert_eq!(host.lock_files(), ["provision.lock", claim.as_str()]);
}

#[cfg(unix)]
#[test]
fn a_job_leaves_a_stale_lock_to_the_live_job_that_claimed_it() {
    let host = SetupHost::new();
    let dead = dead_pid().to_string();
    let live = std::process::id().to_string();
    let dev = host.p.path().join(".dev");
    let claim = dev.join(format!("provision.reclaim.{dead}"));
    let out = run_against(&host, &["--provision"], |lock| {
        fs::write(lock, &dead).unwrap();
        fs::write(&claim, &live).unwrap();
    });
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(
        fs::read_to_string(dev.join("provision.lock")).unwrap(),
        dead
    );
    assert_eq!(fs::read_to_string(&claim).unwrap(), live);
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}
#[cfg(unix)]
#[test]
fn the_provisioning_job_names_a_log_it_cannot_write_and_releases_its_lock() {
    // The log cannot be opened once the lock is taken: named, nothing runs, and
    // the job exits 3, which its hook reads as started.
    let host = SetupHost::new();
    let out = run_against(&host, &["--provision"], |_| {
        fs::create_dir_all(host.p.path().join(".dev/setup.log")).unwrap();
    });
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("cannot write .dev/setup.log"),
        "{out:?}"
    );
    assert!(host.lock_files().is_empty(), "{:?}", host.lock_files());
    assert!(host.calls().is_empty(), "{:?}", host.calls());

    // A job launched while a live job holds the lock leaves it to that one.
    let host = SetupHost::new();
    let live = std::process::id().to_string();
    let out = run_against(&host, &["--provision"], |lock| {
        fs::write(lock, &live).unwrap();
    });
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(host.lock_files(), ["provision.lock"]);
    assert_eq!(
        fs::read_to_string(host.p.path().join(".dev/provision.lock")).unwrap(),
        live
    );
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn a_session_with_llmlint_installed_provisions_only_the_toolchain() {
    let host = SetupHost::new();
    write_exe(&host.bin.join("llmlint"), "#!/bin/sh\n");
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("provisioning in the background"),
        "{out:?}"
    );
    host.wait_for_provisioning();
    let calls = host.calls();
    assert!(calls.iter().any(|c| c == "just bootstrap"), "{calls:?}");
    assert!(
        !calls.iter().any(|c| c == "just setup-llmlint"),
        "{calls:?}"
    );
    assert!(host.p.path().join(".dev/setup.stamp").exists());
    assert!(!host.log().contains("session-setup: "), "{}", host.log());
}
#[cfg(unix)]
#[test]
fn a_session_on_a_machine_without_just_installs_it_then_hands_off_to_it() {
    // Neither just nor ~/.local/bin exists: setup.sh installs just there, and
    // the job finds it there for the llmlint handoff.
    let host = SetupHost::new();
    fs::remove_file(host.bin.join("just")).unwrap();
    assert!(!host.home().join(".local/bin").exists());
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    let calls = host.calls();
    assert!(
        !host.log().contains("session-setup: "),
        "{calls:?}; log: {}",
        host.log()
    );
    let at = |call: &str| {
        calls
            .iter()
            .position(|c| c.starts_with(call))
            .unwrap_or_else(|| panic!("{call}: {calls:?}; log: {}", host.log()))
    };
    assert!(at("just-installer") < at("just bootstrap"), "{calls:?}");
    assert!(at("just bootstrap") < at("just setup-llmlint"), "{calls:?}");
    assert!(host.p.path().join(".dev/setup.stamp").exists());
}

#[cfg(unix)]
#[test]
fn the_session_hook_falls_back_to_nohup_and_refuses_with_no_launcher() {
    let host = SetupHost::new();
    host.stamp();
    // macOS ships no setsid, so the host may already lack it.
    let setsid = host.bin.join("setsid");
    if setsid.exists() {
        fs::remove_file(setsid).unwrap();
    }
    assert!(host.bin.join("nohup").exists());
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    assert_eq!(host.calls(), ["just setup-llmlint"]);

    fs::remove_file(host.bin.join("nohup")).unwrap();
    fs::remove_file(&host.calls).unwrap();
    let out = host.run("scripts/session-setup.sh", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Neither setsid nor nohup"),
        "{out:?}"
    );
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[cfg(unix)]
#[test]
fn the_session_hook_installs_llmlint_only_after_setup_succeeds() {
    // setup.sh fails at its first `just` step: the job stops naming it, and
    // never starts the llmlint install.
    let host = SetupHost::new();
    host.mark("fail-just-actionlint-tools");
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    let log = host.log();
    assert!(log.contains("setup: just actionlint-tools failed"), "{log}");
    assert!(
        log.contains("session-setup: scripts/setup.sh failed"),
        "{log}"
    );
    assert!(
        !host.calls().iter().any(|c| c == "just setup-llmlint"),
        "{:?}",
        host.calls()
    );

    // setup passes but the llmlint install fails: the job names that recipe.
    fs::remove_file(host.p.path().join("fail-just-actionlint-tools")).unwrap();
    fs::remove_file(host.p.path().join(".dev/setup.log")).unwrap();
    host.mark("fail-just-setup-llmlint");
    let out = host.run("scripts/session-setup.sh", &[]);
    assert!(out.status.success(), "{out:?}");
    host.wait_for_provisioning();
    let log = host.log();
    assert!(
        log.contains("session-setup: just setup-llmlint failed"),
        "{log}"
    );
}
// llmlint: ignore-end[e2e_not_mocked]

// llmlint: ignore-block[e2e_not_mocked] the real public installer runs under /bin/sh with the real curl, tar and sha256sum, fetching a release served from file:// directories; a test cannot own the host's OS/CPU, GitHub's release server or its API, nor make a real tool fail on cue, so `uname`, the API's answer, and the verifiers and host tools a journey shows failing are stood in
/// A release of `v9.9.9` for x86_64 Linux served from file:// (the archive from
/// a mirror directory, its checksum from a separate trust-root directory), and
/// an install directory already holding an llmlint.
#[cfg(unix)]
struct Forge {
    p: Project,
    bin: PathBuf,
}

#[cfg(unix)]
impl Forge {
    const ARCHIVE: &'static str = "llmlint-v9.9.9-x86_64-unknown-linux-gnu.tar.gz";
    const SUM: &'static str = "llmlint-v9.9.9-x86_64-unknown-linux-gnu.sha256";

    fn new() -> Self {
        let p = Project::new();
        let bin = p.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for tool in [
            "curl",
            "mktemp",
            "rm",
            "sha256sum",
            "tar",
            "gzip",
            "mkdir",
            "find",
            "basename",
            "install",
            "cp",
            "chmod",
            "sed",
            "cat",
            "awk",
        ] {
            if let Some(real) = on_path(tool) {
                std::os::unix::fs::symlink(real, bin.join(tool)).unwrap();
            }
        }
        write_exe(
            &bin.join("uname"),
            "#!/bin/sh\ncase \"$1\" in -s) echo Linux ;; *) echo x86_64 ;; esac\n",
        );
        write_exe(
            &p.path().join("installed/llmlint"),
            "#!/bin/sh\necho previously installed\n",
        );
        Forge { p, bin }
    }

    fn installed(&self) -> String {
        fs::read_to_string(self.p.path().join("installed/llmlint")).unwrap()
    }

    /// Publish `archive` as the release, with `sum_of`'s SHA-256 as its checksum.
    fn publish(&self, archive: &[u8], sum_of: &[u8]) {
        let release = self.p.path().join("mirror/v9.9.9");
        let sums = self.p.path().join("sums/v9.9.9");
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(&sums).unwrap();
        fs::write(release.join(Self::ARCHIVE), archive).unwrap();
        let sum_file = self.p.path().join("sum-input");
        fs::write(&sum_file, sum_of).unwrap();
        let digest = sha256_hex(&sum_file);
        fs::write(
            sums.join(Self::SUM),
            format!("{digest}  {}\n", Self::ARCHIVE),
        )
        .unwrap();
    }

    /// A real tar.gz holding an llmlint that prints `says`.
    fn archive(&self, says: &str) -> Vec<u8> {
        let stage = self.p.path().join("stage");
        fs::create_dir_all(&stage).unwrap();
        write_exe(&stage.join("llmlint"), &format!("#!/bin/sh\necho {says}\n"));
        let out = self.p.path().join("built.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&out)
            .arg("-C")
            .arg(&stage)
            .arg("llmlint")
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(out).unwrap()
    }

    fn install(&self) -> std::process::Output {
        self.install_as(Some("v9.9.9"))
    }

    /// Run the installer for `version`, or for the latest release when `None`.
    fn install_as(&self, version: Option<&str>) -> std::process::Output {
        self.install_with(version, &[])
    }

    /// [`Forge::install_as`] with `env` set too.
    fn install_with(&self, version: Option<&str>, env: &[(&str, &str)]) -> std::process::Output {
        let url = |dir: &str| format!("file://{}", self.p.path().join(dir).display());
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.arg(repo_root().join("scripts/install.sh"))
            .env_clear()
            .env("PATH", &self.bin)
            .env("HOME", self.p.path())
            .env("LLMLINT_INSTALL_DIR", self.p.path().join("installed"))
            .env("LLMLINT_RELEASE_BASE_URL", url("mirror"))
            .env("LLMLINT_CHECKSUM_BASE_URL", url("sums"));
        if let Some(version) = version {
            cmd.env("LLMLINT_VERSION", version);
        }
        cmd.envs(env.iter().copied());
        cmd.output().unwrap()
    }

    /// Swap the host tool `tool` on the installer's PATH for `with`, or drop it.
    fn replace(&self, tool: &str, with: Option<&Path>) {
        let _ = fs::remove_file(self.bin.join(tool));
        if let Some(real) = with {
            std::os::unix::fs::symlink(real, self.bin.join(tool)).unwrap();
        }
    }

    /// A real tar.gz holding `entries` (path, script text) under one root.
    fn archive_of(&self, entries: &[(&str, &str)]) -> Vec<u8> {
        let stage = self.p.path().join("stage-tree");
        let _ = fs::remove_dir_all(&stage);
        for (path, text) in entries {
            write_exe(&stage.join(path), text);
        }
        let out = self.p.path().join("tree.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&out)
            .arg("-C")
            .arg(&stage)
            .arg(".")
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(out).unwrap()
    }

    fn says(&self) -> String {
        let out = std::process::Command::new(self.p.path().join("installed/llmlint"))
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}

/// llmlint-test's newest release is found by checking every tag `git
/// ls-remote` lists with grep: a grep that cannot check them (here one that
/// fails as on a read error) is a refusal naming grep's own reason and how to
/// pin the release, never a listing read as valid, and installs nothing.
#[cfg(unix)]
#[test]
fn install_sh_refuses_a_tag_listing_grep_cannot_check() {
    let forge = Forge::new();
    forge.replace("git", Some(&on_path("git").unwrap()));
    let repo = forge.p.path().join("releases");
    fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "release",
        ],
        &["tag", "llmlint-test-v0.1.0"],
    ] {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }
    write_exe(
        &forge.bin.join("grep"),
        "#!/bin/sh\necho 'grep: read error' >&2\nexit 2\n",
    );
    let out = forge.install_with(
        None,
        &[
            ("LLMLINT_PACKAGE", "llmlint-test"),
            ("LLMLINT_GIT_URL", &format!("file://{}", repo.display())),
        ],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("grep: read error")
            && stderr.contains("grep could not check the tags git ls-remote listed")
            && stderr.contains("--version llmlint-test-vX.Y.Z"),
        "{stderr}"
    );
    assert!(!forge.p.path().join("installed/llmlint-test").exists());
}

#[cfg(unix)]
#[test]
fn install_sh_resolves_the_latest_release_from_the_github_api() {
    let forge = Forge::new();
    let whole = forge.archive("latest release");
    forge.publish(&whole, &whole);
    let real_curl = on_path("curl").unwrap();
    // The API answer is the one thing served from a file: GitHub's real
    // `releases/latest` shape, pretty-printed, with tag_name not first.
    let answer = forge.p.path().join("latest.json");
    let wrap = |body: &str| {
        fs::write(&answer, body).unwrap();
        forge.replace("curl", None);
        write_exe(
            &forge.bin.join("curl"),
            &format!(
                "#!/bin/sh
for a; do case \"$a\" in https://api.github.com/repos/nickderobertis/llmlint/releases/latest) cat '{}'; exit 0 ;; esac; done\nexec '{}' \"$@\"\n",
                answer.display(),
                real_curl.display()
            ),
        );
    };
    wrap("{\n  \"url\": \"https://api.github.com/x\",\n  \"tag_name\": \"v9.9.9\",\n  \"name\": \"v9.9.9\"\n}\n");
    let out = forge.install_as(None);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(forge.says(), "latest release");

    // LLMLINT_API_URL (a trailing slash aside) replaces the API origin: the
    // latest release is resolved there, and GitHub's is never asked.
    fs::write(&answer, "{\n  \"tag_name\": \"v9.9.9\"\n}\n").unwrap();
    forge.replace("curl", None);
    write_exe(
        &forge.bin.join("curl"),
        &format!(
            "#!/bin/sh
for a; do case \"$a\" in https://releases.example/api/repos/llmlint/releases/latest) cat '{}'; exit 0 ;; https://api.github.com/*) echo 'curl: asked GitHub' >&2; exit 22 ;; esac; done\nexec '{}' \"$@\"\n",
            answer.display(),
            real_curl.display()
        ),
    );
    let out = forge.install_with(
        None,
        &[(
            "LLMLINT_API_URL",
            "https://releases.example/api/repos/llmlint/",
        )],
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(forge.says(), "latest release");
    let out = forge.install_as(None);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("curl: asked GitHub"),
        "{out:?}"
    );
    wrap("{\n  \"tag_name\": \"v9.9.9\"\n}\n");

    // A sed that cannot read the answer is named, with sed's own reason.
    let real_sed = on_path("sed").unwrap();
    forge.replace("sed", None);
    write_exe(
        &forge.bin.join("sed"),
        "#!/bin/sh\necho 'sed: read error on stdin' >&2\nexit 4\n",
    );
    let out = forge.install_as(None);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("sed: read error on stdin")
            && stderr.contains("could not read the latest release tag"),
        "{stderr}"
    );
    forge.replace("sed", Some(&real_sed));

    // An answer with no tag (a rate-limit message, say) is named, and points at --version.
    wrap("{\"message\": \"API rate limit exceeded\"}\n");
    let out = forge.install_as(None);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("could not parse the latest release tag")
            && stderr.contains("--version <tag>"),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn install_sh_checks_the_sum_with_shasum_or_openssl_and_refuses_with_neither() {
    let forge = Forge::new();
    let whole = forge.archive("checked release");
    forge.publish(&whole, &whole);
    forge.replace("sha256sum", None);
    for tool in ["shasum", "openssl"] {
        forge.replace(tool, Some(&on_path(tool).unwrap()));
        let out = forge.install();
        assert!(out.status.success(), "{tool}: {out:?}");
        assert_eq!(forge.says(), "checked release", "{tool}");
        forge.replace(tool, None);
    }
    // A mismatch is caught by the fallback too, not just by sha256sum.
    forge.replace("openssl", Some(&on_path("openssl").unwrap()));
    forge.publish(&whole[..whole.len() / 2], &whole);
    let out = forge.install();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("checksum mismatch"),
        "{out:?}"
    );
    forge.replace("openssl", None);

    forge.publish(&whole, &whole);
    write_exe(
        &forge.p.path().join("installed/llmlint"),
        "#!/bin/sh\necho kept\n",
    );
    let out = forge.install();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no SHA-256 tool"),
        "{out:?}"
    );
    assert_eq!(forge.says(), "kept");
}

#[cfg(unix)]
#[test]
fn install_sh_names_a_hash_tool_that_fails_and_installs_nothing() {
    let forge = Forge::new();
    let whole = forge.archive("unhashed release");
    forge.publish(&whole, &whole);
    for tool in ["sha256sum", "shasum", "openssl"] {
        for other in ["sha256sum", "shasum", "openssl"] {
            forge.replace(other, None);
        }
        write_exe(
            &forge.bin.join(tool),
            "#!/bin/sh\necho 'Input/output error' >&2\nexit 1\n",
        );
        let out = forge.install();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{tool}: {out:?}");
        assert!(
            stderr.contains("Input/output error")
                && stderr.contains(&format!("{tool} could not read"))
                && stderr.contains("TMPDIR"),
            "{tool}: {stderr}"
        );
        assert_eq!(forge.installed(), "#!/bin/sh\necho previously installed\n");
    }
}

#[cfg(unix)]
#[test]
fn install_sh_names_an_unpack_directory_it_cannot_create() {
    let forge = Forge::new();
    let whole = forge.archive("release");
    forge.publish(&whole, &whole);
    let real = on_path("mkdir").unwrap();
    forge.replace("mkdir", None);
    write_exe(
        &forge.bin.join("mkdir"),
        &format!(
            "#!/bin/sh\ncase \"$*\" in */unpack) echo 'mkdir: No space left on device' >&2; exit 1 ;; esac\nexec '{}' \"$@\"\n",
            real.display()
        ),
    );
    let out = forge.install();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("No space left on device")
            && stderr.contains("unpack the archive into; check that TMPDIR is writable"),
        "{stderr}"
    );
    assert_eq!(forge.installed(), "#!/bin/sh\necho previously installed\n");
}

#[cfg(unix)]
#[test]
fn install_sh_shows_each_refusing_verifiers_reason_then_falls_back_to_the_checksum() {
    let forge = Forge::new();
    let whole = forge.archive("verified release");
    forge.publish(&whole, &whole);
    fs::write(
        forge
            .p
            .path()
            .join("mirror/v9.9.9/llmlint-v9.9.9-x86_64-unknown-linux-gnu.sigstore.json"),
        "{}",
    )
    .unwrap();
    for (tool, reason) in [
        ("sigstore", "Verification failed: bad bundle"),
        ("gh", "no attestations found"),
    ] {
        write_exe(
            &forge.bin.join(tool),
            &format!("#!/bin/sh\necho '{reason}' >&2\nexit 1\n"),
        );
    }
    let out = forge.install();
    assert!(out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let sigstore = stderr
        .find("sigstore said:\nVerification failed: bad bundle")
        .unwrap_or_else(|| panic!("{stderr}"));
    let gh = stderr
        .find("gh said:\nno attestations found")
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(sigstore < gh, "{stderr}");
    assert_eq!(forge.says(), "verified release");
}

#[cfg(unix)]
#[test]
fn install_sh_finds_the_binary_under_a_leading_directory_and_names_an_archive_without_one() {
    let forge = Forge::new();
    let nested = forge.archive_of(&[("llmlint-v9.9.9/llmlint", "#!/bin/sh\necho nested\n")]);
    forge.publish(&nested, &nested);
    let out = forge.install();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(forge.says(), "nested");

    // Two copies: exactly one of them is installed, whole.
    let twice = forge.archive_of(&[
        ("a/llmlint", "#!/bin/sh\necho first\n"),
        ("b/llmlint", "#!/bin/sh\necho second\n"),
    ]);
    forge.publish(&twice, &twice);
    let out = forge.install();
    assert!(out.status.success(), "{out:?}");
    assert!(
        ["first", "second"].contains(&forge.says().as_str()),
        "{}",
        forge.says()
    );

    // A search that fails is named, with find's own reason.
    let real_find = on_path("find").unwrap();
    forge.replace("find", None);
    write_exe(
        &forge.bin.join("find"),
        "#!/bin/sh\necho 'find: Permission denied' >&2\nexit 1\n",
    );
    forge.publish(&nested, &nested);
    let out = forge.install();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains("find: Permission denied") && stderr.contains("could not search"),
        "{stderr}"
    );
    forge.replace("find", Some(&real_find));
    write_exe(
        &forge.p.path().join("installed/llmlint"),
        "#!/bin/sh\necho nested\n",
    );

    let empty = forge.archive_of(&[("README", "#!/bin/sh\n")]);
    forge.publish(&empty, &empty);
    let out = forge.install();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains(&format!("binary 'llmlint' not found in {}", Forge::ARCHIVE)),
        "{out:?}"
    );
    assert_eq!(forge.says(), "nested");
}

#[cfg(unix)]
#[test]
fn install_sh_stops_on_a_corrupt_archive_and_leaves_the_installed_llmlint_in_place() {
    let forge = Forge::new();

    // An archive that is not a gzip at all, though its checksum matches: the
    // download verifies, unpacking fails, and the installed llmlint stays.
    let garbage = b"not a tar.gz".to_vec();
    forge.publish(&garbage, &garbage);
    let out = forge.install();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains(&format!("error: could not unpack {}", Forge::ARCHIVE)),
        "{stderr}"
    );
    assert_eq!(forge.installed(), "#!/bin/sh\necho previously installed\n");

    // A truncated download: the checksum of the whole archive no longer matches.
    let whole = forge.archive("new release");
    forge.publish(&whole[..whole.len() / 2], &whole);
    let out = forge.install();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stderr.contains(&format!("error: checksum mismatch for {}", Forge::ARCHIVE)),
        "{stderr}"
    );
    assert_eq!(forge.installed(), "#!/bin/sh\necho previously installed\n");

    // The same release served whole installs over it, so the failures above
    // were the archive's, not the harness's. A verifier that refuses the bundle
    // has its own reason shown before the installer falls back to the checksum.
    forge.publish(&whole, &whole);
    fs::write(
        forge
            .p
            .path()
            .join("mirror/v9.9.9/llmlint-v9.9.9-x86_64-unknown-linux-gnu.sigstore.json"),
        "{}",
    )
    .unwrap();
    write_exe(
        &forge.bin.join("cosign"),
        "#!/bin/sh\necho 'Error: no matching attestations' >&2\nexit 1\n",
    );
    let out = forge.install();
    assert!(out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cosign said:\nError: no matching attestations"),
        "{stderr}"
    );
    assert_eq!(forge.installed(), "#!/bin/sh\necho new release\n");
}
// llmlint: ignore-end[e2e_not_mocked]
