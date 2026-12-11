//! Drift gate between the release assets `.github/workflows/release.yml`
//! publishes and the ones `scripts/install.sh` downloads, and between
//! `release-llmlint-test.yml`'s and the ones it downloads with `--package
//! llmlint-test`. The installer builds each name itself (it runs on a user's machine, with nothing of the
//! release workflow to read), so this holds the two to each other: for every
//! released target, the archive, its `.sha256` and its Sigstore bundle the
//! installer asks for are exactly the ones the release publishes, and a host
//! of no released target is refused. The installer also restates
//! llmlint-test's tag prefix and signing workflow, held here to release-plz's tag and the
//! workflow that attests.
//!
//! The release side is read from the workflow and the scripts it runs, with the
//! tag and target substituted; the installer side is what the real install.sh
//! fetches on a host whose `uname` reports that target. Unix-only: install.sh is
//! a POSIX sh script.
#![cfg(unix)]

// llmlint: ignore-file[e2e_not_mocked] the real install.sh runs under /bin/sh; a test cannot own the host's OS and CPU or GitHub's release server, so only `uname`, `curl` (serving stand-in bytes and recording each URL) and a `cosign` that verifies nothing (so the installer goes on to fetch the checksum) are stood in

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const TAG: &str = "v9.9.9";
const TEST_TAG: &str = "llmlint-test-v9.9.9";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate lives two levels below the repository root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("reading {rel}: {e}"))
}

/// One release asset set: archive, checksum and Sigstore bundle file names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Assets {
    archive: String,
    checksum: String,
    bundle: String,
}

/// Substitute the workflow's and the scripts' spellings of the tag, target and
/// archive extension.
fn expand(template: &str, target: &str, ext: &str) -> String {
    expand_for(template, TAG, target, ext)
}

fn expand_for(template: &str, tag: &str, target: &str, ext: &str) -> String {
    template
        .replace("${{ github.ref_name }}", tag)
        .replace("${{ matrix.target }}", target)
        .replace("${{ matrix.ext }}", ext)
        .replace("${GITHUB_REF_NAME}", tag)
        .replace("$GITHUB_REF_NAME", tag)
        .replace("$bin", "llmlint")
        .replace("$tag", tag)
        .replace("$target", target)
}

/// The one file name in `text` (a word, less any leading path) that starts with
/// `prefix` and ends with `suffix`.
fn captured(text: &str, origin: &str, prefix: &str, suffix: &str) -> String {
    let found: Vec<&str> = text
        .split(['"', ' ', '\n'])
        .filter_map(|word| word.rsplit('/').next())
        .filter(|word| word.starts_with(prefix) && word.ends_with(suffix))
        .collect();
    let distinct: BTreeSet<&str> = found.iter().copied().collect();
    assert_eq!(
        distinct.len(),
        1,
        "{origin} names exactly one `{prefix}…{suffix}` file: {found:?}"
    );
    distinct.into_iter().next().unwrap().to_string()
}

/// What release.yml publishes, per target.
fn published() -> BTreeMap<String, Assets> {
    let release: serde_json::Value =
        serde_saphyr::from_str(&read(".github/workflows/release.yml")).unwrap();
    let jobs = &release["jobs"];
    let mut out = BTreeMap::new();

    // The upload matrix: taiki-e/upload-rust-binary-action names the archive
    // from its `archive` input plus the platform's extension, and with `checksum:
    // sha256` names the checksum by replacing that extension with `.sha256`; the
    // attestation step signs the archive under the same name, and the next step
    // publishes the bundle.
    let upload = &jobs["upload"];
    let steps = upload["steps"].as_array().unwrap();
    let action = steps
        .iter()
        .find(|s| {
            s["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("taiki-e/upload-rust-binary-action@"))
        })
        .expect("release.yml's upload job builds with upload-rust-binary-action");
    assert_eq!(action["with"]["checksum"], "sha256");
    let stem = action["with"]["archive"].as_str().unwrap();
    let attested = steps
        .iter()
        .find_map(|s| s["with"]["subject-path"].as_str())
        .expect("release.yml's upload job attests the archive");
    let bundle_step = steps
        .iter()
        .find_map(|s| s["run"].as_str().filter(|r| r.contains(".sigstore.json")))
        .expect("release.yml's upload job publishes the bundle");
    for entry in upload["strategy"]["matrix"]["include"].as_array().unwrap() {
        let target = entry["target"].as_str().unwrap();
        let ext = entry["ext"].as_str().unwrap();
        let archive = expand(attested, target, ext);
        assert_eq!(
            archive,
            format!("{}.{ext}", expand(stem, target, ext)),
            "the attested archive is the one the action uploads"
        );
        let bundle = captured(
            &expand(bundle_step, target, ext),
            "upload's bundle step",
            "llmlint-",
            ".sigstore.json",
        );
        out.insert(
            target.to_string(),
            Assets {
                archive,
                checksum: format!("{}.sha256", expand(stem, target, ext)),
                bundle,
            },
        );
    }

    // The Mac release job: scripts/release-darwin.sh packs the one Apple target
    // through scripts/release-packages.sh, and the job stages its bundle;
    // upload-darwin publishes all of dist/.
    let darwin = read("scripts/release-darwin.sh");
    let target = "aarch64-apple-darwin";
    assert!(
        darwin.contains(&format!("scripts/release-packages.sh \"$out\" {target}")),
        "{darwin}"
    );
    let packages = expand(&read("scripts/release-packages.sh"), target, "tar.gz");
    let stage = jobs["darwin"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|s| s["run"].as_str().filter(|r| r.contains(".sigstore.json")))
        .expect("release.yml's darwin job stages the bundle");
    out.insert(
        target.to_string(),
        Assets {
            archive: captured(&packages, "release-packages.sh", "llmlint-", ".tar.gz"),
            checksum: captured(&packages, "release-packages.sh", "llmlint-", ".sha256"),
            bundle: captured(
                &expand(stage, target, "tar.gz"),
                "darwin's staging step",
                "llmlint-",
                ".sigstore.json",
            ),
        },
    );
    out
}

fn write_exe(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// The `uname -s` / `uname -m` of a host each released target installs on.
fn host_of(target: &str) -> (&'static str, &'static str) {
    match target {
        "x86_64-unknown-linux-gnu" => ("Linux", "x86_64"),
        "aarch64-unknown-linux-gnu" => ("Linux", "aarch64"),
        "aarch64-apple-darwin" => ("Darwin", "arm64"),
        "x86_64-pc-windows-msvc" => ("MINGW64_NT-10.0", "x86_64"),
        other => panic!("released target {other} has no host here; add the uname it reports"),
    }
}

/// What the real install.sh downloads on a host reporting `os`/`arch`.
fn downloaded(os: &str, arch: &str) -> Assets {
    let (out, assets) = fetched_by(&[("LLMLINT_VERSION", TAG)], os, arch);
    // The stand-in archive cannot match its stand-in checksum, so the run stops
    // there, having asked for all three.
    assert_eq!(out.status.code(), Some(1), "{os}/{arch}: {out:?}");
    assets.unwrap_or_else(|| panic!("{os}/{arch}: install.sh fetched nothing: {out:?}"))
}

/// Run scripts/install.sh on a host reporting `os`/`arch`, with `env`: its
/// output, and the assets it asked for, if any.
fn fetched_by(
    env: &[(&str, &str)],
    os: &str,
    arch: &str,
) -> (std::process::Output, Option<Assets>) {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["mktemp", "rm", "awk", "sha256sum", "basename", "mkdir"] {
        if let Some(real) = on_path(tool) {
            std::os::unix::fs::symlink(real, bin.join(tool)).unwrap();
        }
    }
    write_exe(
        &bin.join("uname"),
        &format!("#!/bin/sh\ncase \"$1\" in -s) echo {os} ;; *) echo {arch} ;; esac\n"),
    );
    let fetched = dir.path().join("fetched");
    write_exe(
        &bin.join("curl"),
        &format!(
            "#!/bin/sh\nout=\nwhile [ $# -gt 1 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\n\
             echo \"$1\" >>'{}'\n[ -z \"$out\" ] || echo stand-in >\"$out\"\n",
            fetched.display()
        ),
    );
    write_exe(&bin.join("cosign"), "#!/bin/sh\nexit 1\n");
    let mut cmd = Command::new("/bin/sh");
    cmd.arg(repo_root().join("scripts/install.sh"))
        .env_clear()
        .env("PATH", &bin)
        .env("HOME", dir.path())
        .env("LLMLINT_INSTALL_DIR", dir.path().join("installed"));
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let urls = fs::read_to_string(&fetched).unwrap_or_default();
    if urls.is_empty() {
        return (out, None);
    }
    let names: Vec<String> = urls
        .lines()
        .map(|u| u.rsplit('/').next().unwrap().to_string())
        .collect();
    let pick = |suffix: &str| -> String {
        let hits: Vec<&String> = names.iter().filter(|n| n.ends_with(suffix)).collect();
        assert_eq!(
            hits.len(),
            1,
            "{os}/{arch}: one `{suffix}` download in {urls}"
        );
        hits[0].clone()
    };
    let assets = Assets {
        archive: names[0].clone(),
        checksum: pick(".sha256"),
        bundle: pick(".sigstore.json"),
    };
    (out, Some(assets))
}

#[test]
fn install_sh_downloads_exactly_the_assets_release_yml_publishes_for_every_target() {
    let published = published();
    assert_eq!(
        published.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "aarch64-apple-darwin",
            "aarch64-unknown-linux-gnu",
            "x86_64-pc-windows-msvc",
            "x86_64-unknown-linux-gnu",
        ],
        "a released target was added or dropped: give it a host in host_of"
    );
    for (target, assets) in &published {
        let (os, arch) = host_of(target);
        assert_eq!(
            &downloaded(os, arch),
            assets,
            "{target}: install.sh's downloads differ from what release.yml publishes"
        );
    }
}

/// What release-llmlint-test.yml publishes, per target: its upload matrix,
/// named as release.yml's is, and the Darwin archive
/// llmlint-test/release/package.sh packs.
fn published_llmlint_test() -> BTreeMap<String, Assets> {
    let release: serde_json::Value =
        serde_saphyr::from_str(&read(".github/workflows/release-llmlint-test.yml")).unwrap();
    let jobs = &release["jobs"];
    let mut out = BTreeMap::new();
    let upload = &jobs["upload"];
    let steps = upload["steps"].as_array().unwrap();
    let action = steps
        .iter()
        .find(|s| {
            s["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("taiki-e/upload-rust-binary-action@"))
        })
        .expect("release-llmlint-test.yml's upload job builds with upload-rust-binary-action");
    assert_eq!(action["with"]["checksum"], "sha256");
    let stem = action["with"]["archive"].as_str().unwrap();
    let attested = steps
        .iter()
        .find_map(|s| s["with"]["subject-path"].as_str())
        .expect("release-llmlint-test.yml's upload job attests the archive");
    let bundle_step = steps
        .iter()
        .find_map(|s| s["run"].as_str().filter(|r| r.contains(".sigstore.json")))
        .expect("release-llmlint-test.yml's upload job publishes the bundle");
    for entry in upload["strategy"]["matrix"]["include"].as_array().unwrap() {
        let target = entry["target"].as_str().unwrap();
        let ext = entry["ext"].as_str().unwrap();
        let archive = expand_for(attested, TEST_TAG, target, ext);
        let stem = expand_for(stem, TEST_TAG, target, ext);
        assert_eq!(
            archive,
            format!("{stem}.{ext}"),
            "the attested archive is the one the action uploads"
        );
        let bundle = captured(
            &expand_for(bundle_step, TEST_TAG, target, ext),
            "upload's bundle step",
            "llmlint-test-",
            ".sigstore.json",
        );
        out.insert(
            target.to_string(),
            Assets {
                archive,
                checksum: format!("{stem}.sha256"),
                bundle,
            },
        );
    }

    // The Mac job: package.sh names the archive and checksum by the tag and
    // target it is given, and the job stages the bundle beside them.
    let target = "aarch64-apple-darwin";
    let darwin = &jobs["darwin"]["steps"];
    let steps = darwin.as_array().unwrap();
    assert!(
        steps.iter().any(|s| {
            s["run"].as_str().is_some_and(|r| {
                r.contains(&format!("llmlint-test/release/package.sh dist {target}"))
            })
        }),
        "release-llmlint-test.yml's darwin job packs {target} with package.sh"
    );
    let package = read("llmlint-test/release/package.sh");
    for line in [
        "stem = f'{tag}-{target}'",
        "archive = out / f'{stem}.tar.gz'",
        "(out / f'{stem}.sha256')",
    ] {
        assert!(
            package.contains(line),
            "package.sh names its assets with `{line}`"
        );
    }
    let stage = steps
        .iter()
        .find_map(|s| s["run"].as_str().filter(|r| r.contains(".sigstore.json")))
        .expect("release-llmlint-test.yml's darwin job stages the bundle");
    out.insert(
        target.to_string(),
        Assets {
            archive: format!("{TEST_TAG}-{target}.tar.gz"),
            checksum: format!("{TEST_TAG}-{target}.sha256"),
            bundle: captured(
                &expand_for(stage, TEST_TAG, target, "tar.gz"),
                "darwin's staging step",
                "llmlint-test-",
                ".sigstore.json",
            ),
        },
    );
    out
}

/// A `NAME="value"` assignment in the installer's `package)` arm.
fn assigned(script: &str, package: &str, name: &str) -> String {
    script
        .lines()
        .skip_while(|l| l.trim() != format!("{package})"))
        .take_while(|l| l.trim() != ";;")
        .find_map(|l| l.trim().strip_prefix(&format!("{name}=\"")))
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or_else(|| panic!("the installer assigns {name} for {package}"))
        .to_string()
}

#[test]
fn llmlint_test_install_sh_downloads_exactly_what_its_release_publishes_for_every_target() {
    let releases = published_llmlint_test();
    assert_eq!(
        releases.keys().cloned().collect::<Vec<_>>(),
        published().into_keys().collect::<Vec<_>>(),
        "llmlint-test ships exactly llmlint's targets"
    );
    for (target, assets) in &releases {
        let (os, arch) = host_of(target);
        let (out, fetched) = fetched_by(
            &[
                ("LLMLINT_PACKAGE", "llmlint-test"),
                ("LLMLINT_VERSION", TEST_TAG),
            ],
            os,
            arch,
        );
        assert_eq!(out.status.code(), Some(1), "{target}: {out:?}");
        assert_eq!(
            fetched.as_ref(),
            Some(assets),
            "{target}: install.sh --package llmlint-test's downloads differ from what \
             release-llmlint-test.yml publishes: {out:?}"
        );
    }
    // A host of no released target is refused before any download.
    for (os, arch) in [
        ("Linux", "riscv64"),
        ("Darwin", "x86_64"),
        ("FreeBSD", "amd64"),
    ] {
        let (out, fetched) = fetched_by(
            &[
                ("LLMLINT_PACKAGE", "llmlint-test"),
                ("LLMLINT_VERSION", TEST_TAG),
            ],
            os,
            arch,
        );
        assert_eq!(out.status.code(), Some(1), "{os}/{arch}: {out:?}");
        assert!(fetched.is_none(), "{os}/{arch} is not released: {out:?}");
    }

    // The tag prefix is release-plz's tag for llmlint-test, and the signing
    // identity the workflow file that attests the archives.
    let script = read("scripts/install.sh");
    let plz: toml::Value = toml::from_str(&read("llmlint-test/release-plz.toml")).unwrap();
    // Its workspace's tag (llmlint-test is the one package it releases).
    let tag_name = plz["workspace"]
        .get("git_tag_name")
        .and_then(toml::Value::as_str)
        .expect("llmlint-test/release-plz.toml names llmlint-test's tag");
    assert_eq!(
        format!(
            "{}{{{{ version }}}}",
            assigned(&script, "llmlint-test", "TAG_PREFIX")
        ),
        tag_name,
        "install.sh's TAG_PREFIX is release-plz's tag for llmlint-test"
    );
    let identity = assigned(&script, "llmlint-test", "PROVENANCE_IDENTITY_RE");
    let workflow = identity
        .strip_prefix("^https://github.com/${REPO}/\\\\.github/workflows/")
        .and_then(|w| w.strip_suffix('@'))
        .map(|w| w.replace("\\\\.", "."))
        .unwrap_or_else(|| panic!("an identity naming one workflow file: {identity}"));
    assert_eq!(workflow, "release-llmlint-test.yml");
    let attests = read(&format!(".github/workflows/{workflow}"));
    assert!(
        attests.contains("actions/attest-build-provenance@"),
        "{workflow} attests what install.sh verifies"
    );
}
