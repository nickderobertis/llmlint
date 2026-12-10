//! llmlint-test's binary journeys, driving the freshly built binaries the Nx
//! `test` target builds first (`llmlint-test:build`, `llmlint:build`,
//! `llmlint-mock-oneharness:build`).

use std::path::PathBuf;
use std::process::Command;

/// A binary in the target directory this test was built into
/// (`<target>/debug/deps/<test>` -> `<target>/debug/<name>`).
fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary knows its own path");
    let dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("a test binary sits in <target>/<profile>/deps");
    let bin = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        bin.is_file(),
        "{} is not built; run `bash scripts/nx run llmlint-test-e2e:test`, which builds it first",
        bin.display()
    );
    bin
}

/// llmlint-test's own version, read from its manifest (this crate's
/// `CARGO_PKG_VERSION` is the test crate's, not the binary's).
fn package_version() -> &'static str {
    include_str!("../../Cargo.toml")
        .lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("llmlint-test/Cargo.toml declares its version")
}

#[test]
fn version_prints_the_name_and_version() {
    let out = Command::new(built("llmlint-test"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("llmlint-test {}\n", package_version())
    );
    assert!(out.stderr.is_empty(), "{out:?}");
}

#[test]
fn anything_but_version_is_a_usage_error_naming_what_works() {
    for args in [&[][..], &["lint"][..], &["--version", "extra"][..]] {
        let out = Command::new(built("llmlint-test"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("llmlint-test --version"),
            "{args:?}: {out:?}"
        );
    }
}

#[test]
fn the_llmlint_binary_it_drives_and_the_mock_harness_are_built() {
    for name in ["llmlint", "llmlint-mock-oneharness"] {
        let out = Command::new(built(name)).arg("--version").output().unwrap();
        assert!(out.status.success(), "{name}: {out:?}");
    }
}
