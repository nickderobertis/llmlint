//! `llmlint-test/release/package.sh`'s refusals, run for real: each stops
//! before building anything, with one line naming what is wrong and what to
//! do. The build itself is the llmlint-test-packaging journey's.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate lives two levels below the repository root")
        .to_path_buf()
}

/// The tag package.sh requires: `llmlint-test-v` and the manifest's version.
fn release_tag() -> String {
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(repo_root().join("llmlint-test/Cargo.toml")).unwrap())
            .unwrap();
    format!(
        "llmlint-test-v{}",
        manifest["package"]["version"].as_str().unwrap()
    )
}

/// Where `name` is on this process's PATH.
fn host_tool(name: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| panic!("{name} is on PATH"))
}

/// A PATH holding the host's python3 and nothing else, so no cargo or
/// maturin is found.
fn python_only(dir: &Path) -> PathBuf {
    let python = host_tool("python3");
    let bin = dir.join("python-only");
    fs::create_dir_all(&bin).unwrap();
    let shim = bin.join("python3");
    fs::write(
        &shim,
        format!("#!/bin/sh\nexec '{}' \"$@\"\n", python.display()),
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// package.sh with `args` and `tag`, from the repository root, on `path`.
fn package(args: &[&str], tag: &str, path: &Path) -> Output {
    Command::new(host_tool("bash"))
        .arg("llmlint-test/release/package.sh")
        .args(args)
        .current_dir(repo_root())
        .env_clear()
        .env("PATH", path)
        .env("GITHUB_REF_NAME", tag)
        .output()
        .unwrap()
}

/// The one line a refusal printed, with its exit status 1.
fn refused(out: &Output) -> String {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(said.lines().count(), 1, "one line: {said}");
    assert!(said.starts_with("llmlint-test package: "), "{said}");
    said
}

#[test]
fn package_sh_refuses_what_it_cannot_build_naming_the_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = python_only(dir.path());
    let out = dir.path().join("out");
    let out = out.to_str().unwrap();
    let tag = release_tag();
    let target = "x86_64-unknown-linux-gnu";

    let said = refused(&package(&[out], &tag, &path));
    assert!(
        said.contains("usage: bash llmlint-test/release/package.sh OUT TARGET"),
        "{said}"
    );

    let said = refused(&package(&[out, "x86_64-pc-windows-msvc"], &tag, &path));
    assert!(
        said.contains("unsupported target x86_64-pc-windows-msvc; use aarch64-apple-darwin"),
        "{said}"
    );

    let said = refused(&package(&[out, target], "v9.9.9", &path));
    assert!(
        said.contains(&format!(
            "GITHUB_REF_NAME is 'v9.9.9', not the release tag {tag}; set it"
        )),
        "{said}"
    );

    // OUT under a regular file cannot be created: the path, and what to check.
    let file = dir.path().join("a-file");
    fs::write(&file, "").unwrap();
    let under_file = file.join("out");
    let said = refused(&package(
        &[under_file.to_str().unwrap(), target],
        &tag,
        &path,
    ));
    assert!(
        said.contains(&format!("at {}", under_file.display()))
            && said.contains("OUT is writable, then rerun"),
        "{said}"
    );

    // With no cargo on PATH: which tool, and how to install it.
    let said = refused(&package(&[out, target], &tag, &path));
    assert!(
        said.contains("cargo is not installed; install the toolchain rust-toolchain.toml pins"),
        "{said}"
    );

    // With no python3 at all, the shell says so before handing over.
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let said = refused(&package(&[out, target], &tag, &empty));
    assert!(
        said.contains("Python 3 is missing; install Python 3.11"),
        "{said}"
    );

    // A python3 older than 3.11 has no tomllib: the shell names its version
    // and the upgrade, rather than a traceback.
    let old = dir.path().join("old-python");
    fs::create_dir_all(&old).unwrap();
    let shim = old.join("python3");
    fs::write(
        &shim,
        "#!/bin/sh\ncase \"$1\" in -V) echo 'Python 3.10.12' ;; -c) exit 1 ;; *) exit 9 ;; esac\n",
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    let said = refused(&package(&[out, target], &tag, &old));
    assert!(
        said.contains("python3 is Python 3.10.12, older than the 3.11 this needs")
            && said.contains("install Python 3.11 or newer and rerun"),
        "{said}"
    );
}
