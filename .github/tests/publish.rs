//! Journeys over release.yml's registry publishing. The crate publish step runs
//! for real — its `run:` text, read from release.yml, under bash in a scratch
//! checkout — against a stand-in crates.io on 127.0.0.1 and a stand-in `cargo`
//! that records whether it was asked to publish (a test cannot publish to the
//! real registry). Unix-only, like the script.
#![cfg(unix)]

// llmlint: ignore-file[e2e_not_mocked] the real publish step runs under bash with the real curl; a test cannot publish to crates.io, so only the registry (a local HTTP stand-in) and `cargo publish` (a stand-in recording its call) are stood in

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate lives one level below the repository root")
        .to_path_buf()
}

fn release() -> serde_json::Value {
    serde_saphyr::from_str(
        &fs::read_to_string(repo_root().join(".github/workflows/release.yml")).unwrap(),
    )
    .unwrap()
}

/// The publish-crate job's step that publishes: the one whose env carries the
/// registry token.
fn publish_step() -> serde_json::Value {
    release()["jobs"]["publish-crate"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["env"]["CARGO_REGISTRY_TOKEN"].is_string())
        .expect("release.yml's publish-crate job has a step given CARGO_REGISTRY_TOKEN")
        .clone()
}

/// A stand-in crates.io answering every request with `status`, recording each
/// request line.
fn registry(status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&requests);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let text = String::from_utf8_lossy(&request);
            log.lock()
                .unwrap()
                .push(text.lines().next().unwrap_or_default().to_string());
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
        }
    });
    (url, requests)
}

struct Run {
    output: Output,
    /// Each `cargo` invocation the step made, one per line.
    cargo: String,
}

/// Run release.yml's publish step in a scratch checkout (the real script and
/// manifest), with `registry` as crates.io and a `cargo` that exits
/// `cargo_exit`.
fn publish(registry: &str, cargo_exit: u8) -> Run {
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml")).unwrap();
    publish_manifest(registry, cargo_exit, Some(&manifest))
}

/// As `publish`, with `manifest` as the checkout's Cargo.toml (`None`: absent).
fn publish_manifest(registry: &str, cargo_exit: u8, manifest: Option<&str>) -> Run {
    publish_with(registry, cargo_exit, manifest, &[])
}

/// As `publish_manifest`, with `extra` added to the step's environment.
fn publish_with(
    registry: &str,
    cargo_exit: u8,
    manifest: Option<&str>,
    extra: &[(&str, &str)],
) -> Run {
    let dir = TempDir::new().unwrap();
    let root = repo_root();
    fs::create_dir_all(dir.path().join(".github/scripts")).unwrap();
    fs::copy(
        root.join(".github/scripts/publish-crate.sh"),
        dir.path().join(".github/scripts/publish-crate.sh"),
    )
    .unwrap();
    if let Some(manifest) = manifest {
        fs::write(dir.path().join("Cargo.toml"), manifest).unwrap();
    }
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let calls = dir.path().join("cargo-calls");
    fs::write(
        bin.join("cargo"),
        format!(
            "#!/bin/sh\necho \"cargo $*\" >> '{}'\nexit {cargo_exit}\n",
            calls.display()
        ),
    )
    .unwrap();
    fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    let step = publish_step();
    let mut cmd = Command::new("bash");
    cmd.args(["-e", "-c", step["run"].as_str().unwrap()])
        .current_dir(dir.path())
        .env_clear()
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("HOME", dir.path())
        .env("CARGO_REGISTRY_TOKEN", "stand-in-token")
        .env("CRATES_IO_URL", registry)
        .envs(extra.iter().copied());
    if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
        cmd.env("BASH_ENV", snippet);
    }
    let output = cmd.output().unwrap();
    Run {
        output,
        cargo: fs::read_to_string(&calls).unwrap_or_default(),
    }
}

fn version() -> String {
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(repo_root().join("Cargo.toml")).unwrap()).unwrap();
    manifest["package"]["version"].as_str().unwrap().to_string()
}

fn stderr(run: &Run) -> String {
    String::from_utf8_lossy(&run.output.stderr).into_owned()
}

#[test]
fn the_publish_step_reads_the_registry_token_from_the_secret() {
    assert_eq!(
        publish_step()["env"]["CARGO_REGISTRY_TOKEN"],
        "${{ secrets.CARGO_REGISTRY_TOKEN }}"
    );
}

#[test]
fn a_version_the_registry_lacks_is_published_once() {
    let (url, requests) = registry(404);
    let run = publish(&url, 0);
    assert!(run.output.status.success(), "{}", stderr(&run));
    assert_eq!(run.cargo, "cargo publish --locked\n");
    assert_eq!(
        *requests.lock().unwrap(),
        [format!("GET /api/v1/crates/llmlint/{} HTTP/1.1", version())]
    );
}

#[test]
fn a_version_the_registry_already_holds_is_not_published_again() {
    let (url, _requests) = registry(200);
    let run = publish(&url, 0);
    assert!(run.output.status.success(), "{}", stderr(&run));
    assert_eq!(run.cargo, "", "the step must not publish a version again");
    assert!(
        String::from_utf8_lossy(&run.output.stdout).contains("already on crates.io"),
        "{:?}",
        run.output
    );
}

#[test]
fn a_registry_error_fails_the_step_without_publishing() {
    for status in [500, 403, 429] {
        let (url, _requests) = registry(status);
        let run = publish(&url, 0);
        assert!(!run.output.status.success(), "{status}: {:?}", run.output);
        assert!(
            stderr(&run).contains(&format!("answered HTTP {status}")),
            "{status}: {}",
            stderr(&run)
        );
        assert_eq!(run.cargo, "", "{status}");
    }
    // Nothing listening: the registry cannot be read at all.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let run = publish(&format!("http://127.0.0.1:{port}"), 0);
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(stderr(&run).contains("could not read"), "{}", stderr(&run));
    assert_eq!(run.cargo, "");
}

#[test]
fn a_failed_publish_fails_the_step() {
    let (url, _requests) = registry(404);
    let run = publish(&url, 101);
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert_eq!(run.cargo, "cargo publish --locked\n");
    assert!(
        stderr(&run).contains("cargo publish of llmlint"),
        "{}",
        stderr(&run)
    );
}

#[test]
fn a_malformed_registry_override_fails_before_any_request() {
    let run = publish("http://user:secret@127.0.0.1:9", 0);
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(
        stderr(&run).contains("is not a bare http(s)://host[:port] origin"),
        "{}",
        stderr(&run)
    );
    assert_eq!(run.cargo, "");
}

#[test]
fn a_missing_or_malformed_version_fails_before_any_request() {
    let (url, requests) = registry(404);
    let run = publish_manifest(&url, 0, None);
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(
        stderr(&run).contains("cannot read ./Cargo.toml"),
        "{}",
        stderr(&run)
    );

    let manifest = fs::read_to_string(repo_root().join("Cargo.toml")).unwrap();
    let bad = manifest.replacen(
        &format!("version = \"{}\"", version()),
        "version = \"1.0/../../owners\"",
        1,
    );
    assert_ne!(bad, manifest);
    let run = publish_manifest(&url, 0, Some(&bad));
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(
        stderr(&run).contains("'1.0/../../owners' is not a semver version"),
        "{}",
        stderr(&run)
    );
    assert_eq!(run.cargo, "");

    // Nor is a leading zero in a number, core or prerelease.
    for bad_version in ["01.2.3", "1.2.3-01"] {
        let bad = manifest.replacen(
            &format!("version = \"{}\"", version()),
            &format!("version = \"{bad_version}\""),
            1,
        );
        let run = publish_manifest(&url, 0, Some(&bad));
        assert!(
            stderr(&run).contains(&format!("'{bad_version}' is not a semver version")),
            "{}",
            stderr(&run)
        );
    }
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn the_registry_is_asked_after_the_manifests_own_package_name() {
    let (url, requests) = registry(200);
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml"))
        .unwrap()
        .replacen("name = \"llmlint\"", "name = \"llmlint-renamed\"", 1);
    let run = publish_manifest(&url, 0, Some(&manifest));
    assert!(run.output.status.success(), "{}", stderr(&run));
    assert_eq!(
        *requests.lock().unwrap(),
        [format!(
            "GET /api/v1/crates/llmlint-renamed/{} HTTP/1.1",
            version()
        )]
    );
}

#[test]
fn a_malformed_package_name_fails_before_any_request() {
    let (url, requests) = registry(200);
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml"))
        .unwrap()
        .replacen("name = \"llmlint\"", "name = \"../owners\"", 1);
    let run = publish_manifest(&url, 0, Some(&manifest));
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(
        stderr(&run).contains("'../owners' is not a crate name"),
        "{}",
        stderr(&run)
    );
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_step_that_cannot_make_its_scratch_file_fails_before_any_request() {
    let (url, requests) = registry(404);
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml")).unwrap();
    let run = publish_with(&url, 0, Some(&manifest), &[("TMPDIR", "/nonexistent/tmp")]);
    assert!(!run.output.status.success(), "{:?}", run.output);
    assert!(
        stderr(&run).contains("check that TMPDIR is writable"),
        "{}",
        stderr(&run)
    );
    assert_eq!(run.cargo, "");
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn the_pypi_publish_skips_files_pypi_already_holds() {
    let steps = release()["jobs"]["publish-pypi"]["steps"].clone();
    let publish = steps
        .as_array()
        .unwrap()
        .iter()
        .find(|s| {
            s["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("pypa/gh-action-pypi-publish@"))
        })
        .expect("publish-pypi publishes with pypa/gh-action-pypi-publish");
    assert_eq!(
        publish["with"]["skip-existing"],
        serde_json::Value::Bool(true),
        "a re-run after a successful PyPI publish must skip the wheels already uploaded"
    );
}
