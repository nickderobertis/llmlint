//! `llmlint-test/install.sh`, the release-archive installer, run for real (as
//! `curl … | sh` runs it) against a release list and release assets served
//! over HTTP from this process: the archive release-llmlint-test.yml
//! publishes for this host, packed around the freshly built llmlint-test.
//! Only the forge is stood in. The list holds newer llmlint releases and an
//! older llmlint-test one, listed first, so only a script that picks the
//! newest llmlint-test release itself installs anything.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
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

/// A directory holding only the host tools the installer uses, so no
/// Sigstore verifier (cosign, sigstore, gh) is found and the checksum root
/// decides, as on a host without one.
fn tool_path(dir: &Path) -> PathBuf {
    let bin = dir.join("tools");
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in [
        "sh",
        "uname",
        "curl",
        "sed",
        "awk",
        "mktemp",
        "mkdir",
        "rm",
        "tar",
        "gzip",
        "cp",
        "chmod",
        "basename",
        "sha256sum",
        "shasum",
        "openssl",
        "cat",
    ] {
        if let Some(found) = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
        {
            std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
        }
    }
    bin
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

#[test]
fn install_sh_installs_the_newest_llmlint_test_release_and_refuses_a_bad_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let tag = format!("llmlint-test-v{}", package_version());
    let target = host_target();
    let stem = format!("{tag}-{target}");

    // The archive release-llmlint-test.yml packs: the binary and the docs at
    // its root, its checksum file named by the archive's stem.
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
    let archive_arg = archive.to_str().unwrap();
    run(
        "tar",
        &[
            "-czf",
            archive_arg,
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
        // Newer llmlint releases, and an older llmlint-test one, listed before
        // the newest llmlint-test release; a prerelease is passed over.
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
    }
    let origin = serve(files.clone());
    let tools = tool_path(dir.path());
    let install = |to: &Path| {
        Command::new("sh")
            .arg(root.join("llmlint-test/install.sh"))
            .args(["--to", to.to_str().unwrap()])
            .env_clear()
            .env("PATH", &tools)
            .env("HOME", dir.path())
            .env("TMPDIR", dir.path())
            .env("LLMLINT_TEST_RELEASES_URL", format!("{origin}/releases"))
            .env("LLMLINT_TEST_RELEASE_BASE_URL", format!("{origin}/mirror"))
            .env("LLMLINT_TEST_CHECKSUM_BASE_URL", format!("{origin}/sums"))
            .output()
            .unwrap()
    };

    let installed = dir.path().join("bin");
    let out = install(&installed);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{out:?}");
    assert!(
        said.contains(&format!("installed llmlint-test {tag}")) && said.contains("checksum OK"),
        "{said}"
    );
    assert!(
        said.contains("pip install llmlint-cli"),
        "it says what else to install: {said}"
    );
    let binary = installed.join("llmlint-test");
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
    files.lock().unwrap().insert(
        format!("/sums/{tag}/{stem}.sha256"),
        format!("{}  {stem}.tar.gz\n", "0".repeat(64)).into_bytes(),
    );
    let refused_to = dir.path().join("refused");
    let out = install(&refused_to);
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said.contains(&format!("checksum mismatch for {stem}.tar.gz"))
            && said.contains("nothing was installed"),
        "{said}"
    );
    assert!(!refused_to.join("llmlint-test").exists());

    // A list with no llmlint-test release names that, and how to pick one.
    files
        .lock()
        .unwrap()
        .insert("/releases".into(), release_list(&["v9.9.9", "v10.0.0"]));
    let out = install(&dir.path().join("none"));
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        said.contains("names no llmlint-test-vX.Y.Z release") && said.contains("--version <tag>"),
        "{said}"
    );
}
