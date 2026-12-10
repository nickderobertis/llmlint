//! Drift gate between the release assets `.github/workflows/release.yml`
//! publishes and the ones `scripts/install.sh` downloads. The installer builds
//! each name itself (it runs on a user's machine, with nothing of the release
//! workflow to read), so this holds the two to each other: for every released
//! target, the archive, its `.sha256` and its Sigstore bundle the installer asks
//! for are exactly the ones the release publishes.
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
    template
        .replace("${{ github.ref_name }}", TAG)
        .replace("${{ matrix.target }}", target)
        .replace("${{ matrix.ext }}", ext)
        .replace("${GITHUB_REF_NAME}", TAG)
        .replace("$GITHUB_REF_NAME", TAG)
        .replace("$bin", "llmlint")
        .replace("$tag", TAG)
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
    // Every asset downloads (as stand-in bytes), and each URL is recorded.
    write_exe(
        &bin.join("curl"),
        &format!(
            "#!/bin/sh\nout=\nwhile [ $# -gt 1 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\n\
             echo \"$1\" >>'{}'\n[ -z \"$out\" ] || echo stand-in >\"$out\"\n",
            fetched.display()
        ),
    );
    write_exe(&bin.join("cosign"), "#!/bin/sh\nexit 1\n");
    let out = Command::new("/bin/sh")
        .arg(repo_root().join("scripts/install.sh"))
        .env_clear()
        .env("PATH", &bin)
        .env("HOME", dir.path())
        .env("LLMLINT_VERSION", TAG)
        .env("LLMLINT_INSTALL_DIR", dir.path().join("installed"))
        .output()
        .unwrap();
    // The stand-in archive cannot match its stand-in checksum, so the run stops
    // there, having asked for all three.
    assert_eq!(out.status.code(), Some(1), "{os}/{arch}: {out:?}");
    let urls = fs::read_to_string(&fetched).unwrap_or_default();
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
    Assets {
        archive: names
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("{os}/{arch}: install.sh fetched nothing: {out:?}")),
        checksum: pick(".sha256"),
        bundle: pick(".sigstore.json"),
    }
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
