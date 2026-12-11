//! `llmlint-test/install.sh`, the release-archive installer, run for real (as
//! `curl … | sh` runs it) against a release list and release assets served
//! over HTTP from this process: the archive release-llmlint-test.yml
//! publishes for this host, packed around the freshly built llmlint-test.
//! Only the forge is stood in, and, where a journey is about the host, the
//! `uname`, `sysctl` and Sigstore verifiers the installer asks. The list holds
//! newer llmlint releases and an older llmlint-test one, listed first, so only
//! a script that picks the newest llmlint-test release itself installs
//! anything.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use crate::package_version;
use crate::support::built;

type Files = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// A forge on localhost: each request path answers the bytes stored under it,
/// anything else 404. The thread ends with the test process.
fn serve(files: Files) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let body = files.lock().unwrap().get(&path).cloned();
            let (status, body) = match body {
                Some(body) => ("200 OK", body),
                None => ("404 Not Found", b"not found".to_vec()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    origin
}

/// The host's Rust target as release-llmlint-test.yml names it.
fn host_target() -> String {
    let out = Command::new("rustc").arg("-vV").output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(str::to_string))
        .expect("rustc -vV names the host")
}

fn run(program: &str, args: &[&str], cwd: &Path) -> Output {
    let out = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(out.status.success(), "{program} {args:?}: {out:?}");
    out
}

/// The host tools the installer uses, less `without`: no Sigstore verifier
/// (cosign, sigstore, gh) is among them, so the checksum root decides unless
/// a journey puts a stand-in verifier first on PATH.
const TOOLS: [&str; 20] = [
    "sh",
    "uname",
    "curl",
    "sed",
    "awk",
    "tr",
    "expr",
    "mktemp",
    "mkdir",
    "rm",
    "tar",
    "gzip",
    "unzip",
    "cp",
    "chmod",
    "basename",
    "sha256sum",
    "shasum",
    "openssl",
    "cat",
];

/// A directory linking each host tool in `tools`.
fn tool_dir(dir: &Path, name: &str, tools: &[&str]) -> PathBuf {
    let bin = dir.join(name);
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in tools {
        if let Some(found) = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
        {
            std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
        }
    }
    bin
}

/// A stand-in executable `name` in `dir` running `body`.
fn stub(dir: &Path, name: &str, body: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The release list GitHub's API answers, as far as the installer reads it:
/// pretty-printed objects with `tag_name` not first.
fn release_list(tags: &[&str]) -> Vec<u8> {
    let entries: Vec<String> = tags
        .iter()
        .map(|tag| {
            format!(
                "  {{\n    \"url\": \"https://api.github.com/x/{tag}\",\n    \"tag_name\": \"{tag}\",\n    \"name\": \"{tag}\"\n  }}"
            )
        })
        .collect();
    format!("[\n{}\n]\n", entries.join(",\n")).into_bytes()
}

/// One forge serving the newest llmlint-test release for this host: the
/// archive (and, on demand, its Sigstore bundle) under `/mirror` on one
/// origin, and its checksum under `/sums` on another and under `/mirror-sums`
/// on the mirror's own.
struct Forge {
    dir: tempfile::TempDir,
    root: PathBuf,
    tag: String,
    stem: String,
    files: Files,
    mirror: String,
    sums: String,
    tools: PathBuf,
}

impl Forge {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let tag = format!("llmlint-test-v{}", package_version());
        let stem = format!("{tag}-{}", host_target());

        // The archive release-llmlint-test.yml packs: the binary and the docs
        // at its root, its checksum file named by the archive's stem.
        let stage = dir.path().join("stage");
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::copy(built("llmlint-test"), stage.join("llmlint-test")).unwrap();
        for (from, to) in [
            ("llmlint-test/README.md", "README.md"),
            ("LICENSE", "LICENSE"),
            ("llmlint-test/CHANGELOG.md", "CHANGELOG.md"),
        ] {
            std::fs::copy(root.join(from), stage.join(to)).unwrap();
        }
        let archive = dir.path().join(format!("{stem}.tar.gz"));
        run(
            "tar",
            &[
                "-czf",
                archive.to_str().unwrap(),
                "llmlint-test",
                "README.md",
                "LICENSE",
                "CHANGELOG.md",
            ],
            &stage,
        );
        let sum = run(
            "sh",
            &[
                "-c",
                "sha256sum \"$0\" 2>/dev/null || shasum -a 256 \"$0\"",
                &format!("{stem}.tar.gz"),
            ],
            dir.path(),
        );

        let files: Files = Arc::default();
        {
            let mut served = files.lock().unwrap();
            // Newer llmlint releases, and an older llmlint-test one, listed
            // before the newest llmlint-test release; a prerelease is passed
            // over.
            served.insert(
                "/releases".into(),
                release_list(&[
                    "v9.9.9",
                    "llmlint-test-v0.0.1",
                    "llmlint-test-v99.0.0-rc.1",
                    "v10.0.0",
                    &tag,
                    "llmlint-test-v0.0.9",
                ]),
            );
            served.insert(
                format!("/mirror/{tag}/{stem}.tar.gz"),
                std::fs::read(&archive).unwrap(),
            );
            served.insert(format!("/sums/{tag}/{stem}.sha256"), sum.stdout.clone());
            served.insert(
                format!("/mirror-sums/{tag}/{stem}.sha256"),
                sum.stdout.clone(),
            );
        }
        // Two listeners: two origins, one forge.
        let mirror = serve(files.clone());
        let sums = serve(files.clone());
        let tools = tool_dir(dir.path(), "tools", &TOOLS);
        Forge {
            dir,
            root,
            tag,
            stem,
            files,
            mirror,
            sums,
            tools,
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn put(&self, path: &str, body: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(path.into(), body.to_vec());
    }

    fn drop_file(&self, path: &str) {
        self.files.lock().unwrap().remove(path);
    }

    /// install.sh with `args`, wired to this forge, with `stubs` (when given)
    /// before the host tools on PATH and `env` set over the wiring.
    fn install_with(&self, args: &[&str], stubs: Option<&Path>, env: &[(&str, &str)]) -> Output {
        let path = match stubs {
            Some(stubs) => std::env::join_paths([stubs, self.tools.as_path()]).unwrap(),
            None => self.tools.clone().into_os_string(),
        };
        let mut cmd = Command::new("sh");
        cmd.arg(self.root.join("llmlint-test/install.sh"))
            .args(args)
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.path())
            .env("TMPDIR", self.path())
            .env(
                "LLMLINT_TEST_RELEASES_URL",
                format!("{}/releases", self.mirror),
            )
            .env(
                "LLMLINT_TEST_RELEASE_BASE_URL",
                format!("{}/mirror", self.mirror),
            )
            .env(
                "LLMLINT_TEST_CHECKSUM_BASE_URL",
                format!("{}/sums", self.sums),
            );
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    fn install(&self, to: &Path) -> Output {
        self.install_with(&["--to", to.to_str().unwrap()], None, &[])
    }
}

fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

/// The one error line a refused install printed, with its exit status 1.
fn refused(out: &Output) -> String {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    stderr_of(out)
}

/// A successful install prints one line, naming what it installed, how it
/// was verified, and what else llmlint-test needs.
fn installed(forge: &Forge, out: &Output, to: &Path, verified_by: &str) {
    assert!(out.status.success(), "{out:?}");
    let said = stderr_of(out);
    assert_eq!(said.lines().count(), 1, "one line on success: {said}");
    assert!(
        said.starts_with(&format!(
            "installed llmlint-test {} to {}/llmlint-test, verified by {verified_by}",
            forge.tag,
            to.display()
        )) && said.contains("pip install llmlint-cli"),
        "{said}"
    );
    assert!(to.join("llmlint-test").is_file());
}

#[test]
fn install_sh_installs_the_newest_llmlint_test_release_and_refuses_a_bad_checksum() {
    let forge = Forge::new();
    let to = forge.path().join("bin");
    let out = forge.install(&to);
    installed(&forge, &out, &to, "its SHA-256 checksum");
    assert!(
        stderr_of(&out).contains(&format!("add {} to PATH", to.display())),
        "it names the PATH step: {out:?}"
    );
    let binary = to.join("llmlint-test");
    let version = Command::new(&binary).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout),
        format!("llmlint-test {}\n", package_version()),
        "{version:?}"
    );
    // The installed copy works, not only answers its version.
    let schema = Command::new(&binary)
        .args(["schema", "case"])
        .output()
        .unwrap();
    assert!(schema.status.success(), "{schema:?}");
    assert!(String::from_utf8_lossy(&schema.stdout).contains("\"schema_version\""));

    // A checksum that does not match the archive is refused, and nothing is
    // installed.
    forge.put(
        &format!("/sums/{}/{}.sha256", forge.tag, forge.stem),
        format!("{}  {}.tar.gz\n", "0".repeat(64), forge.stem).as_bytes(),
    );
    let refused_to = forge.path().join("refused");
    let said = refused(&forge.install(&refused_to));
    assert!(
        said.contains(&format!("checksum mismatch for {}.tar.gz", forge.stem))
            && said.contains("nothing was installed: re-run"),
        "{said}"
    );
    assert!(!refused_to.join("llmlint-test").exists());

    // A list with no llmlint-test release names that, and how to pick one.
    forge.put("/releases", &release_list(&["v9.9.9", "v10.0.0"]));
    let said = refused(&forge.install(&forge.path().join("none")));
    assert!(
        said.contains("names no llmlint-test-vX.Y.Z release") && said.contains("--version <tag>"),
        "{said}"
    );
}

#[test]
fn install_sh_reads_every_release_of_a_compact_list_and_refuses_one_that_is_not_a_list() {
    let forge = Forge::new();
    // GitHub's API may answer on one line: every release on it counts.
    let compact = format!(
        "[{{\"tag_name\":\"v10.0.0\"}},{{\"tag_name\":\"{}\"}},{{\"tag_name\":\"llmlint-test-v0.0.9\"}}]",
        forge.tag
    );
    forge.put("/releases", compact.as_bytes());
    let to = forge.path().join("bin");
    installed(&forge, &forge.install(&to), &to, "its SHA-256 checksum");

    for (body, says) in [
        (
            "{\"message\": \"Not Found\", \"tag_name\": \"llmlint-test-v9.9.9\"}",
            "is not a JSON array of releases",
        ),
        (
            "<html>rate limited</html>",
            "is not a JSON array of releases",
        ),
    ] {
        forge.put("/releases", body.as_bytes());
        let said = refused(&forge.install(&forge.path().join("not-a-list")));
        assert!(
            said.contains(says) && said.contains("--version <tag>"),
            "{said}"
        );
    }
    forge.drop_file("/releases");
    let said = refused(&forge.install(&forge.path().join("no-list")));
    assert!(
        said.contains("could not read the release list") && said.contains("GITHUB_TOKEN"),
        "{said}"
    );
}

#[test]
fn install_sh_takes_flags_over_the_environment_and_refuses_bad_options() {
    let forge = Forge::new();
    let flag_to = forge.path().join("flag");
    let env_to = forge.path().join("env");
    // A flag wins over its variable: the version and the directory.
    let out = forge.install_with(
        &["--to", flag_to.to_str().unwrap(), "--version", &forge.tag],
        None,
        &[
            ("LLMLINT_TEST_INSTALL_DIR", env_to.to_str().unwrap()),
            ("LLMLINT_TEST_VERSION", "llmlint-test-v0.0.9"),
        ],
    );
    installed(&forge, &out, &flag_to, "its SHA-256 checksum");
    assert!(!env_to.exists());
    // The variables alone are honoured: an explicit older release is asked
    // for, not the newest.
    let said = refused(&forge.install_with(
        &[],
        None,
        &[
            ("LLMLINT_TEST_INSTALL_DIR", env_to.to_str().unwrap()),
            ("LLMLINT_TEST_VERSION", "llmlint-test-v0.0.9"),
        ],
    ));
    assert!(
        said.contains(&format!(
            "download failed: {}/mirror/llmlint-test-v0.0.9/llmlint-test-v0.0.9-",
            forge.mirror
        )) && said.contains("or pass --version <tag>"),
        "{said}"
    );

    let said = refused(&forge.install_with(&["--bogus"], None, &[]));
    assert!(
        said.contains("unknown option: --bogus (try --help)"),
        "{said}"
    );
    for version in [
        "v1.2.3",
        "llmlint-test-v1.2",
        "llmlint-test-v1.2.3/../../evil",
        "llmlint-test-v1.2.3?x=1",
    ] {
        let said = refused(&forge.install_with(&["--version", version], None, &[]));
        assert!(
            said.contains(&format!(
                "--version takes an llmlint-test release tag such as llmlint-test-v0.1.0, not '{version}'"
            )),
            "{said}"
        );
    }
    let said = refused(&forge.install_with(&["--base-url", "file:///tmp/x"], None, &[]));
    assert!(
        said.contains("must be an http:// or https:// URL"),
        "{said}"
    );
    let help = forge.install_with(&["--help"], None, &[]);
    assert!(
        help.status.success() && stderr_of(&help).contains("Usage: install.sh"),
        "{help:?}"
    );
}

#[test]
fn install_sh_refuses_a_missing_or_hollow_archive_and_an_unwritable_destination() {
    let forge = Forge::new();
    let archive = format!("/mirror/{}/{}.tar.gz", forge.tag, forge.stem);
    // An unwritable destination: a path under a regular file.
    let file = forge.path().join("a-file");
    std::fs::write(&file, "").unwrap();
    let said = refused(&forge.install(&file.join("bin")));
    assert!(
        said.contains("could not create install directory") && said.contains("--to <dir>"),
        "{said}"
    );

    // An archive without the binary, its checksum matching.
    let hollow = forge.path().join("hollow");
    std::fs::create_dir_all(&hollow).unwrap();
    std::fs::write(hollow.join("README.md"), "").unwrap();
    let packed = forge.path().join("hollow.tar.gz");
    run(
        "tar",
        &["-czf", packed.to_str().unwrap(), "README.md"],
        &hollow,
    );
    let sum = run(
        "sh",
        &[
            "-c",
            "sha256sum \"$0\" 2>/dev/null || shasum -a 256 \"$0\"",
            "hollow.tar.gz",
        ],
        forge.path(),
    );
    forge.put(&archive, &std::fs::read(&packed).unwrap());
    forge.put(
        &format!("/sums/{}/{}.sha256", forge.tag, forge.stem),
        &sum.stdout,
    );
    let said = refused(&forge.install(&forge.path().join("hollow-bin")));
    assert!(
        said.contains("'llmlint-test' is not in") && said.contains("--version <tag>"),
        "{said}"
    );

    forge.drop_file(&archive);
    let said = refused(&forge.install(&forge.path().join("missing")));
    assert!(said.contains("download failed: "), "{said}");
}

#[test]
fn install_sh_trusts_a_sigstore_verifier_and_never_a_checksum_on_the_mirrors_origin() {
    let forge = Forge::new();
    let bundle = format!("/mirror/{}/{}.sigstore.json", forge.tag, forge.stem);
    // The checksum on the mirror's own origin, under another path: no root.
    let mirror_sums = format!("{}/mirror-sums", forge.mirror);
    let same_origin = [("LLMLINT_TEST_CHECKSUM_BASE_URL", mirror_sums.as_str())];
    let to = forge.path().join("bin");
    let said = refused(&forge.install_with(&["--to", to.to_str().unwrap()], None, &same_origin));
    assert!(
        said.contains("the only checksum shares the mirror's origin")
            && said.contains("Install a verifier"),
        "{said}"
    );
    assert!(!to.join("llmlint-test").exists());

    // Each verifier that vouches is enough, even then.
    forge.put(&bundle, b"{\"stand-in\": \"bundle\"}");
    for verifier in ["cosign", "sigstore", "gh"] {
        let stubs = forge.path().join(format!("stubs-{verifier}"));
        stub(&stubs, verifier, "exit 0");
        let to = forge.path().join(format!("by-{verifier}"));
        let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &same_origin);
        installed(
            &forge,
            &out,
            &to,
            &format!("its Sigstore provenance ({verifier})"),
        );
    }

    // A verifier that cannot vouch says why, and the checksum root decides.
    let stubs = forge.path().join("stubs-failing");
    stub(
        &stubs,
        "cosign",
        "echo 'Error: no matching signatures' >&2; exit 1",
    );
    let to = forge.path().join("by-checksum");
    let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &[]);
    assert!(out.status.success(), "{out:?}");
    let said = stderr_of(&out);
    assert!(
        said.contains("no verifier could vouch for the attestation")
            && said.contains("  Error: no matching signatures")
            && said.contains("verified by its SHA-256 checksum"),
        "{said}"
    );
    // So does a missing bundle.
    forge.drop_file(&bundle);
    let to = forge.path().join("no-bundle");
    let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        stderr_of(&out).contains("note: no attestation bundle at")
            && stderr_of(&out).contains("verified by its SHA-256 checksum"),
        "{out:?}"
    );
    // And with neither a verifier nor a checksum root, nothing installs.
    let said =
        refused(&forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &same_origin));
    assert!(said.contains("shares the mirror's origin"), "{said}");
}

#[test]
fn install_sh_picks_each_released_target_and_refuses_an_unreleased_host() {
    let forge = Forge::new();
    let host = |uname_s: &str, uname_m: &str, translated: &str| {
        let stubs = forge
            .path()
            .join(format!("host-{uname_s}-{uname_m}-{translated}"));
        stub(
            &stubs,
            "uname",
            &format!("case \"$1\" in -s) echo {uname_s} ;; *) echo {uname_m} ;; esac"),
        );
        stub(&stubs, "sysctl", &format!("echo {translated}"));
        forge.install_with(&[], Some(&stubs), &[])
    };
    // Each target asks for its own archive (none is served here, so the
    // download names it). Under Rosetta, the Apple Silicon build.
    for (s, m, translated, archive) in [
        ("Linux", "aarch64", "0", "aarch64-unknown-linux-gnu.tar.gz"),
        ("Darwin", "arm64", "0", "aarch64-apple-darwin.tar.gz"),
        ("Darwin", "x86_64", "1", "aarch64-apple-darwin.tar.gz"),
        (
            "MINGW64_NT-10.0",
            "x86_64",
            "0",
            "x86_64-pc-windows-msvc.zip",
        ),
    ] {
        let said = refused(&host(s, m, translated));
        assert!(
            said.contains(&format!("{}-{archive}", forge.tag)) && said.contains("download failed"),
            "{s}/{m}: {said}"
        );
    }
    for (s, m, says) in [
        ("Plan9", "x86_64", "unsupported operating system: Plan9"),
        ("Linux", "mips", "unsupported architecture: mips"),
        ("Darwin", "x86_64", "Intel macOS (x86_64) is not released"),
        (
            "MINGW64_NT-10.0",
            "aarch64",
            "no prebuilt Windows binary for aarch64",
        ),
    ] {
        let said = refused(&host(s, m, "0"));
        assert!(
            said.contains(says) && said.contains("pip install llmlint-test-cli"),
            "{s}/{m}: {said}"
        );
    }
    let stubs = forge.path().join("no-uname");
    stub(&stubs, "uname", "exit 1");
    let said = refused(&forge.install_with(&[], Some(&stubs), &[]));
    assert!(
        said.contains("uname -s could not name the operating system"),
        "{said}"
    );
}

/// With no curl, wget downloads; with neither, the run says to install one.
/// A host without wget (stock macOS) has no fallback to prove, so that half
/// asks only where wget is installed.
#[test]
fn install_sh_falls_back_to_wget_and_needs_a_downloader() {
    let forge = Forge::new();
    let without_curl: Vec<&str> = TOOLS.iter().copied().filter(|t| *t != "curl").collect();
    let sh = |path: &Path, to: &Path| {
        Command::new("sh")
            .arg(forge.root.join("llmlint-test/install.sh"))
            .args(["--to", to.to_str().unwrap()])
            .env_clear()
            .env("PATH", path)
            .env("HOME", forge.path())
            .env("TMPDIR", forge.path())
            .env(
                "LLMLINT_TEST_RELEASES_URL",
                format!("{}/releases", forge.mirror),
            )
            .env(
                "LLMLINT_TEST_RELEASE_BASE_URL",
                format!("{}/mirror", forge.mirror),
            )
            .env(
                "LLMLINT_TEST_CHECKSUM_BASE_URL",
                format!("{}/sums", forge.sums),
            )
            .output()
            .unwrap()
    };
    let none = tool_dir(forge.path(), "no-downloader", &without_curl);
    let said = refused(&sh(&none, &forge.path().join("none")));
    assert!(
        said.contains("need curl or wget to download; install either"),
        "{said}"
    );

    let has_wget = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|d| d.join("wget").is_file());
    if !has_wget {
        return;
    }
    let mut tools = without_curl.clone();
    tools.push("wget");
    let wget_only = tool_dir(forge.path(), "wget-tools", &tools);
    let to = forge.path().join("bin");
    installed(&forge, &sh(&wget_only, &to), &to, "its SHA-256 checksum");
}
