#![cfg(unix)]
//! The release-plz installer (`.github/scripts/install-release-plz.sh`, which
//! `just bootstrap` runs) on every path but a real download: its pin, its
//! reuse, each refusal and a verified install. Here in `ci-workflows`, whose
//! shell record the shell coverage gate merges, rather than beside the real
//! release-plz journeys, which only their release inputs select.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate lives in .github under the repository root")
        .to_path_buf()
}

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("reading {path}: {e}"))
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

/// The installer installs the release-plz release-plz.yml pins, the one the
/// release-plz journeys run.
#[test]
fn install_release_plz_installs_release_plz_yml_s_pin() {
    let workflow: Value =
        serde_saphyr::from_str(&read(".github/workflows/release-plz.yml")).unwrap();
    let pinned = workflow["env"]["RELEASE_PLZ_VERSION"]
        .as_str()
        .expect("release-plz.yml pins RELEASE_PLZ_VERSION");
    assert!(
        read(".github/scripts/install-release-plz.sh")
            .contains(&format!("readonly VERSION=\"{pinned}\"")),
        "install-release-plz.sh must install release-plz.yml's pin {pinned}"
    );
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

/// The installer's pinned VERSION and, for each host it supports, the
/// `uname -s`/`uname -m` answer and the SHA-256 it pins for that build.
fn pins() -> (String, Vec<(String, String, String)>) {
    let installer = read(".github/scripts/install-release-plz.sh");
    let version = installer
        .lines()
        .find_map(|l| l.strip_prefix("readonly VERSION=\""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("the installer pins VERSION")
        .to_string();
    let hosts: Vec<_> = installer
        .lines()
        .filter_map(|l| {
            let (host, rest) = l.trim().split_once(") target=")?;
            let (os, arch) = host.split_once('-')?;
            let sum = rest.split_once(" sum=")?.1.split_whitespace().next()?;
            Some((os.to_string(), arch.to_string(), sum.to_string()))
        })
        .collect();
    assert_eq!(
        hosts.len(),
        3,
        "Linux x86_64 and aarch64, and Apple Silicon"
    );
    (version, hosts)
}

/// A `uname` answering `os` and `arch`.
fn uname(os: &str, arch: &str) -> String {
    format!("case \"$1\" in -s) echo {os} ;; -m) echo {arch} ;; esac")
}

/// A gzipped tar holding `release-plz`, a script printing its version, as
/// the release's archive does; and a `curl` that writes it to its `-o`.
fn release_archive(root: &Path, version: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let stage = root.join("stage");
    fs::create_dir_all(&stage).unwrap();
    fs::write(
        stage.join("release-plz"),
        format!("#!/bin/sh\necho \"release-plz {version}\"\n"),
    )
    .unwrap();
    fs::set_permissions(stage.join("release-plz"), fs::Permissions::from_mode(0o755)).unwrap();
    let archive = root.join("release-plz.tar.gz");
    let tar = Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .args(["-C", stage.to_str().unwrap(), "release-plz"])
        .output()
        .unwrap();
    assert!(tar.status.success(), "{tar:?}");
    format!(
        "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && cp '{}' \"$2\"; shift; done",
        archive.display()
    )
}

/// What is left in a scratch root after a run, beside the fixtures.
fn left(root: &Path) -> Vec<String> {
    let mut left: Vec<String> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    left
}

/// On every host it pins a build for, a download whose SHA-256 is that
/// host's pin is unpacked and installed: the installer prints the installed
/// binary's path, the binary there runs, and the download's scratch
/// directory is gone. `sha256sum` (or, where it cannot run, `shasum`)
/// answers the pin for the archive `curl` returns, since no archive built
/// here can hash to the real release's pinned digest.
#[test]
fn install_release_plz_installs_a_download_whose_digest_is_the_pin() {
    let (version, hosts) = pins();
    for (os, arch, pin) in &hosts {
        for (checksums, via) in [
            (
                vec![("sha256sum", format!("echo '{pin}  '\"$1\""))],
                "sha256sum",
            ),
            (
                vec![
                    ("sha256sum", "exit 127".to_string()),
                    ("shasum", format!("echo '{pin}  '\"$3\"")),
                ],
                "shasum",
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            let curl = release_archive(root.path(), &version);
            let uname = uname(os, arch);
            let mut stubs = vec![("uname", uname.as_str()), ("curl", curl.as_str())];
            stubs.extend(checksums.iter().map(|(n, b)| (*n, b.as_str())));
            let out = install_release_plz_with(root.path(), &stubs);
            assert!(out.status.success(), "{os}-{arch} via {via}: {out:?}");
            let bin = root
                .path()
                .join(format!(".dev/release-plz-{version}/release-plz"));
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                bin.to_str().unwrap(),
                "{os}-{arch} via {via}: {out:?}"
            );
            let ran = Command::new(&bin).output().unwrap();
            assert_eq!(
                String::from_utf8_lossy(&ran.stdout),
                format!("release-plz {version}\n"),
                "{ran:?}"
            );
            // Only the installed binary, the stand-ins and the fixture
            // remain: the download's scratch directory is removed.
            assert_eq!(
                left(root.path()),
                [".dev", ".github", "release-plz.tar.gz", "stage", "stubs"],
                "{os}-{arch} via {via}: {out:?}"
            );
        }
    }
}

/// Every step between the download and the install that can fail does so
/// with exit 1 and the installer's own next step, after the failing command's
/// message, and installs nothing and leaves no scratch directory: no
/// scratch directory can be made, neither checksum tool can read the
/// download, the archive cannot be unpacked, the install directory cannot be
/// created, or the binary cannot be moved into it (which a re-run then
/// installs).
#[test]
fn install_release_plz_installs_nothing_when_a_step_after_the_download_fails() {
    let (version, hosts) = pins();
    let (os, arch, pin) = &hosts[0];
    let uname = uname(os, arch);
    let sha256sum = format!("echo '{pin}  '\"$1\"");
    for (case, extra) in [
        (
            "no scratch directory",
            vec![("mktemp", "echo 'mktemp: read-only' >&2; exit 1")],
        ),
        (
            "no checksum tool",
            vec![
                ("sha256sum", "echo 'sha256sum: cannot read' >&2; exit 1"),
                ("shasum", "echo 'shasum: cannot read' >&2; exit 1"),
            ],
        ),
        (
            "a damaged archive",
            vec![
                ("sha256sum", sha256sum.as_str()),
                ("tar", "echo 'tar: damaged' >&2; exit 2"),
            ],
        ),
        (
            "no install directory",
            vec![("sha256sum", sha256sum.as_str())],
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let curl = release_archive(root.path(), &version);
        if case == "no install directory" {
            fs::write(root.path().join(".dev"), "a file, not a directory").unwrap();
        }
        let mut stubs = vec![("uname", uname.as_str()), ("curl", curl.as_str())];
        stubs.extend(extra.iter().copied());
        let out = install_release_plz_with(root.path(), &stubs);
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{case}: {out:?}");
        assert!(
            said.contains("install-release-plz: failed (above); nothing was installed")
                && said.contains("re-run just bootstrap"),
            "{case}: {out:?}"
        );
        assert!(out.stdout.is_empty(), "{case}: {out:?}");
        let mut expected = vec![".github", "release-plz.tar.gz", "stage", "stubs"];
        if case == "no install directory" {
            expected.insert(0, ".dev");
        } else {
            assert!(
                !root
                    .path()
                    .join(format!(".dev/release-plz-{version}"))
                    .exists(),
                "{case}"
            );
        }
        assert_eq!(left(root.path()), expected, "{case}: {out:?}");
    }

    // The final move into place fails: nothing is installed and the scratch
    // directory is gone, and a re-run, as the refusal says, installs it.
    let root = tempfile::tempdir().unwrap();
    let curl = release_archive(root.path(), &version);
    let failing_mv = [
        ("uname", uname.as_str()),
        ("curl", curl.as_str()),
        ("sha256sum", sha256sum.as_str()),
        ("mv", "echo 'mv: cannot move' >&2; exit 1"),
    ];
    let out = install_release_plz_with(root.path(), &failing_mv);
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said.contains("mv: cannot move")
            && said.contains("install-release-plz: failed (above); nothing was installed")
            && said.contains("re-run just bootstrap"),
        "{out:?}"
    );
    let bin = root
        .path()
        .join(format!(".dev/release-plz-{version}/release-plz"));
    assert!(!bin.exists() && out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        left(root.path()),
        [".dev", ".github", "release-plz.tar.gz", "stage", "stubs"],
        "{out:?}"
    );
    fs::remove_file(root.path().join("stubs/mv")).unwrap();
    let out = install_release_plz_with(root.path(), &failing_mv[..3]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        bin.to_str().unwrap()
    );
    assert!(Command::new(&bin).output().unwrap().status.success());
}
