//! llmlint-test's binary journeys, driving the freshly built binaries the Nx
//! `test` target builds first (`llmlint-test:build`, `llmlint:build`,
//! `llmlint-mock-oneharness:build`) in real git repositories.

mod support;

mod journeys;

use std::process::Command;

use support::built;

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
}

#[test]
fn a_bad_command_line_is_a_usage_error() {
    for args in [&[][..], &["lint"][..], &["schema", "nope"][..]] {
        let out = Command::new(built("llmlint-test"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--help"),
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
