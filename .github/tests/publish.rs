//! Journeys over the release workflows' registry publishing. The crate publish
//! step runs for real — its `run:` text, read from release.yml, under bash in a
//! scratch checkout — against a stand-in crates.io on 127.0.0.1 and a stand-in
//! `cargo` that records whether it was asked to publish (a test cannot publish
//! to the real registry). Each workflow's verify-pypi steps run the same way,
//! with the real pip in a fresh venv, against a stand-in package index on
//! 127.0.0.1. Unix-only, like the scripts.
#![cfg(unix)]

// llmlint: ignore-file[e2e_not_mocked] the real publish and verify steps run under bash with the real curl and pip; a test cannot publish to crates.io or PyPI, so only the registry and the package index (local HTTP stand-ins), `cargo publish` (a stand-in recording its call) and the wheel's executables (stand-ins printing their version) are stood in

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

// llmlint: ignore-block[shell_test_tiers_stay_split] these journeys are offline (the index is a stand-in on 127.0.0.1) and run the runner's own python3 and the pip its venv bundles, as the crate journeys above run the host's curl; the task's merge-path check for the shared verify-pypi step is this file under ci-workflows' test, beside the workflows whose steps it reads

const PYPI_VERSION: &str = "9.9.9";

/// A workflow's verify-pypi: its distribution, the tag a release of
/// `PYPI_VERSION` carries, and the executables its wheel installs.
struct Verify {
    workflow: &'static str,
    dist: &'static str,
    tag: String,
    executables: &'static [&'static str],
}

fn verifies() -> [Verify; 2] {
    [
        Verify {
            workflow: "release.yml",
            dist: "llmlint-cli",
            tag: format!("v{PYPI_VERSION}"),
            executables: &["llmlint"],
        },
        // llmlint-test-cli brings llmlint and oneharness, whose versions its
        // smoke test runs too.
        Verify {
            workflow: "release-llmlint-test.yml",
            dist: "llmlint-test-cli",
            tag: format!("llmlint-test-v{PYPI_VERSION}"),
            executables: &["llmlint-test", "llmlint", "oneharness"],
        },
    ]
}

/// A stand-in package index. Its JSON API (`/pypi/<dist>/<version>/json`)
/// lists `PYPI_VERSION` from the start, as PyPI's did on v0.4.19; its simple
/// index (`/simple/<dist>/`, what pip reads) lists only an older release for
/// the first `hidden_for` requests, then `PYPI_VERSION` too (never, with
/// `usize::MAX`). Records each request line.
struct Index {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn index(dist: &'static str, wheel: (String, Vec<u8>), hidden_for: usize) -> Index {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&requests);
    thread::spawn(move || {
        let (file, bytes) = wheel;
        let mut simple = 0usize;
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
            let line = String::from_utf8_lossy(&request)
                .lines()
                .next()
                .unwrap_or_default()
                .to_string();
            log.lock().unwrap().push(line.clone());
            let path = line.split(' ').nth(1).unwrap_or_default();
            let (status, kind, body): (u16, &str, Vec<u8>) = if path
                == format!("/pypi/{dist}/{PYPI_VERSION}/json")
            {
                let json =
                    format!("{{\"info\":{{\"name\":\"{dist}\",\"version\":\"{PYPI_VERSION}\"}}}}");
                (200, "application/json", json.into_bytes())
            } else if path == format!("/simple/{dist}/") {
                simple += 1;
                let old = file.replace(PYPI_VERSION, "0.0.1");
                let mut links = format!("<a href=\"/files/{old}\">{old}</a>\n");
                if simple > hidden_for {
                    links.push_str(&format!("<a href=\"/files/{file}\">{file}</a>\n"));
                }
                let html = format!("<!DOCTYPE html><html><body>\n{links}</body></html>\n");
                (200, "text/html", html.into_bytes())
            } else if path == format!("/files/{file}") {
                (200, "application/octet-stream", bytes.clone())
            } else {
                (404, "text/plain", b"not found".to_vec())
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    Index { url, requests }
}

impl Index {
    fn simple_requests(&self) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains(" /simple/"))
            .count()
    }
}

/// A fresh venv in `dir`, as setup-python leaves a runner: a `pip` and nothing
/// of the dist installed.
fn venv(dir: &Path) -> PathBuf {
    let venv = dir.join("venv");
    let made = Command::new("python3")
        .args(["-m", "venv"])
        .arg(&venv)
        .output()
        .expect("python3 runs");
    assert!(made.status.success(), "python3 -m venv: {made:?}");
    venv.join("bin")
}

/// A wheel of `dist` at `PYPI_VERSION` installing `executables`, each a
/// stand-in that records its call in $STANDIN_LOG and prints
/// `<name> PYPI_VERSION` for `--version`. Built by the venv's own Python, as a
/// wheel is a zip of the dist-info and its scripts. `requires` names one
/// dependency it declares, if any.
fn wheel(
    python_bin: &Path,
    dir: &Path,
    dist: &str,
    executables: &[&str],
    requires: Option<&str>,
) -> (String, Vec<u8>) {
    let name = dist.replace('-', "_");
    let file = format!("{name}-{PYPI_VERSION}-py3-none-any.whl");
    let script = r##"
import sys, zipfile
out, name, dist, version, requires, *executables = sys.argv[1:]
info = f"{name}-{version}.dist-info"
requirement = f"Requires-Dist: {requires}\n" if requires else ""
files = {
    f"{info}/METADATA": f"Metadata-Version: 2.1\nName: {dist}\nVersion: {version}\n{requirement}",
    f"{info}/WHEEL": "Wheel-Version: 1.0\nGenerator: publish.rs\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
}
for exe in executables:
    files[f"{name}-{version}.data/scripts/{exe}"] = (
        "#!/bin/sh\n"
        f'echo "{exe} $*" >> "$STANDIN_LOG"\n'
        f'if [ "$1" = --version ]; then echo "{exe} {version}"; fi\n'
    )
record = "".join(f"{path},,\n" for path in files) + f"{info}/RECORD,,\n"
with zipfile.ZipFile(out, "w") as whl:
    for path, text in files.items():
        # Executable, as maturin records a script's mode.
        entry = zipfile.ZipInfo(path)
        entry.external_attr = 0o100755 << 16
        whl.writestr(entry, text)
    whl.writestr(f"{info}/RECORD", record)
"##;
    let path = dir.join(&file);
    let built = Command::new(python_bin.join("python"))
        .arg("-c")
        .arg(script)
        .arg(&path)
        .args([&name, dist, PYPI_VERSION, requires.unwrap_or_default()])
        .args(executables)
        .output()
        .unwrap();
    assert!(built.status.success(), "building {file}: {built:?}");
    (file, fs::read(&path).unwrap())
}

struct Verified {
    /// The last step run: the first to fail, else the last.
    output: Output,
    /// Every step's stdout, in order.
    stdout: String,
    /// Every call the wheel's stand-in executables recorded.
    ran: String,
}

/// Run `workflow`'s verify-pypi steps in order, as GitHub runs each `run:`
/// (bash, `-eo pipefail`), stopping at the first that fails, in a scratch
/// checkout holding the real .github/scripts, with pip on PATH from a fresh
/// venv and reading `index`.
fn verify_pypi(
    verify: &Verify,
    index: &Index,
    dir: &Path,
    bin: &Path,
    extra: &[(&str, &str)],
) -> Verified {
    let doc: serde_json::Value = serde_saphyr::from_str(
        &fs::read_to_string(repo_root().join(".github/workflows").join(verify.workflow)).unwrap(),
    )
    .unwrap();
    let checkout = dir.join("checkout");
    fs::create_dir_all(checkout.join(".github")).unwrap();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(repo_root().join(".github/scripts"))
        .arg(checkout.join(".github/scripts"))
        .status()
        .unwrap();
    assert!(copied.success());
    let log = dir.join("standin.log");
    let mut output = None;
    let mut stdout = String::new();
    for step in doc["jobs"]["verify-pypi"]["steps"].as_array().unwrap() {
        let Some(run) = step["run"].as_str() else {
            continue;
        };
        let mut cmd = Command::new("bash");
        cmd.args(["--noprofile", "--norc", "-eo", "pipefail", "-c", run])
            .current_dir(&checkout)
            .env_clear()
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("HOME", dir)
            .env("TMPDIR", dir)
            .env("GITHUB_REF_NAME", &verify.tag)
            .env("STANDIN_LOG", &log)
            .env("PIP_INDEX_URL", format!("{}/simple/", index.url))
            .env("PIP_CONFIG_FILE", "/dev/null")
            .env("PYPI_WAIT_DELAY", "0")
            .envs(extra.iter().copied());
        if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
            cmd.env("BASH_ENV", snippet);
        }
        let ran = cmd.output().unwrap();
        stdout.push_str(&String::from_utf8_lossy(&ran.stdout));
        let failed = !ran.status.success();
        output = Some(ran);
        if failed {
            break;
        }
    }
    Verified {
        output: output.expect("verify-pypi has run steps"),
        stdout,
        ran: fs::read_to_string(&log).unwrap_or_default(),
    }
}

#[test]
fn both_verify_pypi_jobs_wait_for_pip_to_resolve_a_version_the_json_api_already_lists() {
    for verify in verifies() {
        let dir = TempDir::new().unwrap();
        let bin = venv(dir.path());
        let wheel = wheel(&bin, dir.path(), verify.dist, verify.executables, None);
        // Hidden from pip's index for two resolutions: the old JSON-API wait
        // would have gone straight on, and pip would have failed.
        let index = index(verify.dist, wheel, 2);
        let run = verify_pypi(
            &verify,
            &index,
            dir.path(),
            &bin,
            &[("PYPI_WAIT_ATTEMPTS", "5")],
        );
        let stdout = &run.stdout;
        assert!(
            run.output.status.success(),
            "{}: {stdout}\n{}",
            verify.workflow,
            String::from_utf8_lossy(&run.output.stderr)
        );
        let spec = format!("{}=={PYPI_VERSION}", verify.dist);
        assert!(
            index.simple_requests() >= 3,
            "{}: pip asked the simple index {} times, so it never waited out the two that hid {spec}",
            verify.workflow,
            index.simple_requests()
        );
        assert!(
            stdout.contains(&format!(
                "installed {spec} from PyPI (pip resolved it on attempt 3)"
            )),
            "{}: {stdout}",
            verify.workflow
        );
        assert!(
            !index
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("/json")),
            "{}: the wait asks pip, never the JSON API",
            verify.workflow
        );
        for exe in verify.executables {
            assert!(
                run.ran.contains(&format!("{exe} --version\n")),
                "{}: {exe} --version never ran: {}",
                verify.workflow,
                run.ran
            );
        }
    }
}

#[test]
fn a_version_pip_never_resolves_fails_after_the_bound_naming_it() {
    let verify = verifies().into_iter().next().unwrap();
    let dir = TempDir::new().unwrap();
    let bin = venv(dir.path());
    let wheel = wheel(&bin, dir.path(), verify.dist, verify.executables, None);
    let index = index(verify.dist, wheel, usize::MAX);
    let run = verify_pypi(
        &verify,
        &index,
        dir.path(),
        &bin,
        &[("PYPI_WAIT_ATTEMPTS", "3")],
    );
    assert!(!run.output.status.success(), "{:?}", run.output);
    let stderr = String::from_utf8_lossy(&run.output.stderr);
    assert!(
        stderr.contains(&format!(
            "pip could not resolve llmlint-cli=={PYPI_VERSION} after 3 attempts"
        )),
        "{stderr}"
    );
    assert_eq!(index.simple_requests(), 3, "one resolution per attempt");
    assert_eq!(run.ran, "", "nothing was installed or smoke-tested");
}

#[test]
fn an_unbounded_or_malformed_wait_is_refused_before_pip_is_asked() {
    let verify = verifies().into_iter().next().unwrap();
    let dir = TempDir::new().unwrap();
    // No pip needed: the step must refuse before running it.
    let index = index(verify.dist, (String::from("x.whl"), Vec::new()), 0);
    for (name, value, message) in [
        (
            "PYPI_WAIT_ATTEMPTS",
            "0",
            "PYPI_WAIT_ATTEMPTS='0' is not a whole number from 1",
        ),
        (
            "PYPI_WAIT_ATTEMPTS",
            "forever",
            "PYPI_WAIT_ATTEMPTS='forever' is not a whole number",
        ),
        (
            "PYPI_WAIT_DELAY",
            "-1",
            "PYPI_WAIT_DELAY='-1' is not a whole number of seconds",
        ),
    ] {
        let run = verify_pypi(&verify, &index, dir.path(), dir.path(), &[(name, value)]);
        assert_eq!(run.output.status.code(), Some(2), "{name}={value}");
        let stderr = String::from_utf8_lossy(&run.output.stderr);
        assert!(stderr.contains(message), "{name}={value}: {stderr}");
    }
    assert!(index.requests.lock().unwrap().is_empty());
}

#[test]
fn malformed_arguments_are_refused_before_pip_is_asked() {
    let dir = TempDir::new().unwrap();
    let script = repo_root().join(".github/scripts/pypi-install.sh");
    for (args, message) in [
        (
            &[][..],
            "usage: bash .github/scripts/pypi-install.sh DIST VERSION",
        ),
        (&["llmlint-cli"][..], "usage: bash"),
        (
            &["../owners", PYPI_VERSION][..],
            "'../owners' is not a distribution name",
        ),
        (
            &["llmlint-cli", "latest"][..],
            "'latest' is not a MAJOR.MINOR.PATCH release version",
        ),
        (
            &["llmlint-cli", "1..2"][..],
            "'1..2' is not a MAJOR.MINOR.PATCH release version",
        ),
        (
            &["llmlint-cli", "1.2.3garbage"][..],
            "'1.2.3garbage' is not a MAJOR.MINOR.PATCH release version",
        ),
        (
            &["llmlint-cli", "01.2.3"][..],
            "'01.2.3' is not a MAJOR.MINOR.PATCH release version",
        ),
    ] {
        // A `pip` that records any call, so a refusal is seen to precede it.
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let calls = dir.path().join("pip-calls");
        fs::write(
            bin.join("pip"),
            format!("#!/bin/sh\necho \"pip $*\" >> '{}'\n", calls.display()),
        )
        .unwrap();
        fs::set_permissions(bin.join("pip"), fs::Permissions::from_mode(0o755)).unwrap();
        let mut cmd = Command::new("bash");
        cmd.arg(&script).args(args).env_clear().env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        );
        if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
            cmd.env("BASH_ENV", snippet);
        }
        let run = cmd.output().unwrap();
        assert_eq!(run.status.code(), Some(2), "{args:?}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
        assert!(!calls.exists(), "{args:?}: pip ran");
    }
}

#[test]
fn a_resolved_version_pip_cannot_install_fails_naming_it() {
    let verify = verifies().into_iter().next().unwrap();
    let dir = TempDir::new().unwrap();
    let bin = venv(dir.path());
    // The wait resolves the version alone (--no-deps); the install then needs a
    // dependency the index does not have.
    let wheel = wheel(
        &bin,
        dir.path(),
        verify.dist,
        verify.executables,
        Some("llmlint-missing-dependency"),
    );
    let index = index(verify.dist, wheel, 0);
    let run = verify_pypi(&verify, &index, dir.path(), &bin, &[]);
    assert_eq!(run.output.status.code(), Some(1), "{:?}", run.output);
    let stderr = String::from_utf8_lossy(&run.output.stderr);
    assert!(
        stderr.contains(&format!(
            "pip resolved llmlint-cli=={PYPI_VERSION} but could not install it"
        )),
        "{stderr}"
    );
    assert!(stderr.contains("llmlint-missing-dependency"), "{stderr}");
    assert_eq!(run.ran, "", "nothing was smoke-tested");
}
// llmlint: ignore-end[shell_test_tiers_stay_split]

// llmlint: ignore-block[shell_test_tiers_stay_split] offline as the crate journeys above are: the registry is a stand-in on 127.0.0.1, `cargo` records its call, and the host's own curl is what the step runs; the release tests are this file's by the task's merge-path check
/// The UI's crate is published from the folder build-ui laid out, at the version stamped
/// there: a rerun of a release that published it does nothing, one that did not completes
/// it, and what goes wrong fails the job.
#[test]
fn the_uis_crate_is_published_once_from_what_was_laid_out() {
    let steps = release()["jobs"]["publish-ui-crate"]["steps"].clone();
    let steps = steps.as_array().unwrap();
    let step = steps
        .iter()
        .find(|s| s["env"]["CARGO_REGISTRY_TOKEN"].is_string())
        .expect("publish-ui-crate has a step given CARGO_REGISTRY_TOKEN");
    let publish = |status: u16, cargo_exit: u8| {
        let (url, requests) = registry(status);
        let dir = TempDir::new().unwrap();
        let checkout = dir.path().join("checkout");
        let temp = dir.path().join("temp");
        let bin = dir.path().join("bin");
        for folder in [
            &checkout.join(".github/scripts"),
            &checkout.join("ui-crate"),
            &temp,
            &bin,
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        let script = ".github/scripts/publish-crate.sh";
        fs::copy(repo_root().join(script), checkout.join(script)).unwrap();
        fs::write(checkout.join("rust-toolchain.toml"), "").unwrap();
        let manifest = "[package]\nname = \"llmlint-ui\"\nversion = \"9.9.9\"\n";
        fs::write(checkout.join("ui-crate/Cargo.toml"), manifest).unwrap();
        let calls = dir.path().join("cargo-calls");
        let cargo = format!(
            "#!/bin/sh\necho \"$1 in $(basename \"$PWD\")\" >> '{}'\n[ \"$1\" = metadata ] || exit {cargo_exit}\n",
            calls.display()
        );
        fs::write(bin.join("cargo"), cargo).unwrap();
        fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        let mut command = Command::new("bash");
        command
            .args(["-eo", "pipefail", "-c", step["run"].as_str().unwrap()])
            .current_dir(&checkout)
            .env_clear()
            .env("PATH", format!("{}:{path}", bin.display()))
            .env("HOME", dir.path())
            .env("GITHUB_WORKSPACE", &checkout)
            .env("RUNNER_TEMP", &temp)
            .env("CARGO_REGISTRY_TOKEN", "stand-in-token")
            .env("CRATES_IO_URL", &url);
        if let Some(snippet) = std::env::var_os("SHCOV_BASH_ENV") {
            command.env("BASH_ENV", snippet);
        }
        let out = command.output().unwrap();
        let asked = requests.lock().unwrap().clone();
        let calls = fs::read_to_string(&calls).unwrap_or_default();
        (out, calls, asked)
    };
    let (lacking, calls, asked) = publish(404, 0);
    assert!(lacking.status.success(), "{lacking:?}");
    assert_eq!(calls, "metadata in ui-crate\npublish in ui-crate\n");
    assert_eq!(asked, ["GET /api/v1/crates/llmlint-ui/9.9.9 HTTP/1.1"]);
    let (held, calls, _) = publish(200, 0);
    assert!(held.status.success(), "{held:?}");
    assert_eq!(
        calls, "metadata in ui-crate\n",
        "a rerun publishes nothing again"
    );
    for (status, cargo_exit) in [(500, 0), (404, 101)] {
        let (failed, ..) = publish(status, cargo_exit);
        assert!(
            !failed.status.success(),
            "{status} {cargo_exit}: {failed:?}"
        );
    }
}
// llmlint: ignore-end[shell_test_tiers_stay_split]
