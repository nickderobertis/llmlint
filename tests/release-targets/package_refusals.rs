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
    package_in(&repo_root(), args, tag, path)
}

/// package.sh with `args` and `tag`, run from `root`, on `path`.
fn package_in(root: &Path, args: &[&str], tag: &str, path: &Path) -> Output {
    Command::new(host_tool("bash"))
        .arg(repo_root().join("llmlint-test/release/package.sh"))
        .args(args)
        .current_dir(root)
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
    // Canonical, as the script reports it (macOS's /var is /private/var).
    let file = fs::canonicalize(dir.path()).unwrap().join("a-file");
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

/// The maturin stand-in. `pep517 write-dist-info` writes the METADATA
/// maturin would for `--manifest-path`: its version is the manifest's, or
/// `spelling` (maturin's PEP 440 form of a prerelease) when the scenario
/// gives one; under `dist_info: "none"` it writes none, under `"fails"` it
/// fails. `build` writes the wheels `scenario.json` beside it lists into its
/// `--out`, each a zip of the named entries (`@compiled` the cargo
/// stand-in's binary, `@other` some other bytes), then exits `exit`.
const MATURIN: &str = r#"
import json, pathlib, sys, tomllib, zipfile
here = pathlib.Path(sys.argv[0]).resolve().parent
scenario = json.loads((here / 'scenario.json').read_text())
arg = lambda name: sys.argv[sys.argv.index(name) + 1]
if sys.argv[1:3] == ['pep517', 'write-dist-info']:
    if scenario.get('dist_info') == 'fails':
        sys.exit('maturin: cannot read the manifest')
    if scenario.get('dist_info') != 'none':
        version = scenario.get('spelling') or tomllib.loads(pathlib.Path(arg('--manifest-path')).read_text())['package']['version']
        meta = pathlib.Path(arg('--metadata-directory')) / f'llmlint_test_cli-{version}.dist-info'
        meta.mkdir(parents=True)
        (meta / 'METADATA').write_text(f'Metadata-Version: 2.1\nName: llmlint-test-cli\nVersion: {version}\n')
    sys.exit(0)
out = pathlib.Path(arg('--out'))
out.mkdir(parents=True, exist_ok=True)
for wheel in scenario['wheels']:
    with zipfile.ZipFile(out / wheel['file'], 'w') as z:
        for name, body in wheel['entries'].items():
            if body == '@compiled':
                body = pathlib.Path(scenario['compiled']).read_bytes()
            elif body == '@other':
                body = b'another build'
            z.writestr(name, body)
if scenario['exit']:
    print('maturin: build failed', file=sys.stderr)
sys.exit(scenario['exit'])
"#;

/// A PATH of python3, a cargo whose metadata names a target directory holding
/// a compiled llmlint-test, and a maturin writing `wheels` and exiting
/// `exit`: what package.sh reads, with the build itself stood in.
fn stood_in_build(dir: &Path, wheels: &serde_json::Value, exit: i32) -> PathBuf {
    stood_in_build_with(dir, wheels, exit, serde_json::json!({}))
}

/// [`stood_in_build`] with the scenario's other settings (`spelling`,
/// `dist_info`) from `more`.
fn stood_in_build_with(
    dir: &Path,
    wheels: &serde_json::Value,
    exit: i32,
    more: serde_json::Value,
) -> PathBuf {
    let bin = python_only(dir);
    let target_dir = dir.join("target");
    let compiled = target_dir.join("x86_64-unknown-linux-gnu/release/llmlint-test");
    fs::create_dir_all(compiled.parent().unwrap()).unwrap();
    fs::write(&compiled, "the compiled llmlint-test").unwrap();
    let cargo = bin.join("cargo");
    fs::write(
        &cargo,
        format!(
            "#!/bin/sh\necho '{}'\n",
            serde_json::json!({ "target_directory": target_dir })
        ),
    )
    .unwrap();
    let maturin = bin.join("maturin");
    fs::write(
        &maturin,
        format!("#!{}\n{MATURIN}", host_tool("python3").display()),
    )
    .unwrap();
    for tool in [&cargo, &maturin] {
        fs::set_permissions(tool, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(bin.join("scenario.json"), {
        let mut scenario =
            serde_json::json!({ "wheels": wheels, "exit": exit, "compiled": compiled });
        scenario
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        scenario.to_string()
    })
    .unwrap();
    bin
}

/// The wheel maturin builds from llmlint-test's manifests: its file name and
/// entries, which each case below changes one thing in.
fn good_wheel() -> (String, serde_json::Map<String, serde_json::Value>) {
    let tag = release_tag();
    let version = tag.trim_start_matches("llmlint-test-v").to_string();
    let pyproject: toml::Value = toml::from_str(
        &fs::read_to_string(repo_root().join("llmlint-test/pyproject.toml")).unwrap(),
    )
    .unwrap();
    let requires: String = pyproject["project"]["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| format!("Requires-Dist: {}\n", d.as_str().unwrap()))
        .collect();
    let mut entries = serde_json::Map::new();
    entries.insert(
        format!("llmlint_test_cli-{version}.data/scripts/llmlint-test"),
        "@compiled".into(),
    );
    entries.insert(
        format!("llmlint_test_cli-{version}.dist-info/METADATA"),
        format!("Metadata-Version: 2.1\nName: llmlint-test-cli\nVersion: {version}\n{requires}")
            .into(),
    );
    (
        format!("llmlint_test_cli-{version}-py3-none-linux_x86_64.whl"),
        entries,
    )
}

/// What maturin built is checked before anything is published: a wheel
/// matching the manifests is copied to OUT beside the archive, and each way a
/// wheel can differ from them (how many wheels, its executable, METADATA,
/// name, file name, version, dependencies or binary) is refused in one line
/// naming the next step, with nothing copied. A failed maturin build stops
/// with its own output and the step that failed.
#[test]
fn package_sh_refuses_a_wheel_that_is_not_the_manifests() {
    let tag = release_tag();
    let version = tag.trim_start_matches("llmlint-test-v").to_string();
    let target = "x86_64-unknown-linux-gnu";
    let (file, entries) = good_wheel();
    let wheel = |file: &str, entries: &serde_json::Map<String, serde_json::Value>| serde_json::json!({ "file": file, "entries": entries });
    let edited = |find: &str, replace: &str| {
        let mut e = entries.clone();
        for v in e.values_mut() {
            if let Some(s) = v.as_str() {
                *v = s.replace(find, replace).into();
            }
        }
        e
    };
    let without = |suffix: &str| {
        let mut e = entries.clone();
        e.retain(|k, _| !k.ends_with(suffix));
        e
    };
    let mut other_binary = entries.clone();
    for v in other_binary.values_mut() {
        if v == "@compiled" {
            *v = "@other".into();
        }
    }
    let other_file = file.replace("llmlint_test_cli-", "other_cli-");
    let other_version = file.replace(&version, "9.9.9");

    // The manifests' wheel is checked, then copied beside the archive.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let path = stood_in_build(dir.path(), &serde_json::json!([wheel(&file, &entries)]), 0);
    let built = package(&[out.to_str().unwrap(), target], &tag, &path);
    assert!(built.status.success(), "{built:?}");
    let stem = format!("{tag}-{target}");
    let mut wrote: Vec<String> = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    wrote.sort();
    let mut expected = [
        file.clone(),
        format!("{stem}.sha256"),
        format!("{stem}.tar.gz"),
    ];
    expected.sort();
    assert_eq!(wrote, expected);

    for (case, wheels, says) in [
        (
            "no wheel",
            serde_json::json!([]),
            "maturin left 0 wheels, not one".to_string(),
        ),
        (
            "two wheels",
            serde_json::json!([wheel(&file, &entries), wheel(&other_file, &entries)]),
            "maturin left 2 wheels, not one".to_string(),
        ),
        (
            "no executable",
            serde_json::json!([wheel(&file, &without("/scripts/llmlint-test"))]),
            "the wheel must install exactly one llmlint-test executable, found []".to_string(),
        ),
        (
            "no METADATA",
            serde_json::json!([wheel(&file, &without("/METADATA"))]),
            "the wheel must hold one METADATA, found []".to_string(),
        ),
        (
            "another name",
            serde_json::json!([wheel(
                &file,
                &edited("Name: llmlint-test-cli", "Name: other-cli")
            )]),
            "the wheel is other-cli, not llmlint-test-cli".to_string(),
        ),
        (
            "another file name",
            serde_json::json!([wheel(&other_file, &entries)]),
            format!("the wheel file {other_file} does not name llmlint-test-cli"),
        ),
        (
            "another version in METADATA",
            serde_json::json!([wheel(
                &file,
                &edited(&format!("Version: {version}"), "Version: 9.9.9")
            )]),
            format!("declares version 9.9.9, not {version}, maturin's spelling of llmlint-test/Cargo.toml's {version}"),
        ),
        (
            "another version in its file name",
            serde_json::json!([wheel(&other_version, &entries)]),
            format!("the wheel {other_version} declares version {version}, not"),
        ),
        (
            "other dependencies",
            serde_json::json!([wheel(
                &file,
                &edited("Requires-Dist: llmlint-cli", "Requires-Dist: other")
            )]),
            "the wheel requires ['other".to_string(),
        ),
        (
            "another binary",
            serde_json::json!([wheel(&file, &other_binary)]),
            "the archive and the wheel do not carry the one compiled binary".to_string(),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let path = stood_in_build(dir.path(), &wheels, 0);
        let said = refused(&package(&[out.to_str().unwrap(), target], &tag, &path));
        assert!(said.contains(&says), "{case}: {said}");
        assert!(
            !fs::read_dir(&out).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".whl")),
            "{case}: no wheel is copied to OUT"
        );
    }

    // A failed build: maturin's own output, then which step failed.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let path = stood_in_build(dir.path(), &serde_json::json!([]), 1);
    let failed = package(&[out.to_str().unwrap(), target], &tag, &path);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(
        said.starts_with("maturin: build failed\n")
            && said.ends_with(&format!(
                "llmlint-test package: maturin build for {target} failed (above); fix it and rerun\n"
            )),
        "{said}"
    );

    // maturin cannot spell the manifest's version: its output, then the step.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let path = stood_in_build_with(
        dir.path(),
        &serde_json::json!([wheel(&file, &entries)]),
        0,
        serde_json::json!({ "dist_info": "fails" }),
    );
    let failed = package(&[out.to_str().unwrap(), target], &tag, &path);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(
        said.starts_with("maturin: cannot read the manifest\n")
            && said.ends_with(&format!(
                "llmlint-test package: maturin pep517 write-dist-info for {target} failed (above); fix it and rerun\n"
            )),
        "{said}"
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let path = stood_in_build_with(
        dir.path(),
        &serde_json::json!([wheel(&file, &entries)]),
        0,
        serde_json::json!({ "dist_info": "none" }),
    );
    let said = refused(&package(&[out.to_str().unwrap(), target], &tag, &path));
    assert!(
        said.contains("maturin wrote 0 METADATA for llmlint-test/Cargo.toml, not one"),
        "{said}"
    );
}

/// A prerelease manifest packages: the wheel's version is maturin's PEP 440
/// spelling of it (0.9.0-rc.1 is 0.9.0rc1), which package.sh takes from
/// maturin rather than restating, and a wheel declaring any other version is
/// refused naming both.
#[test]
fn package_sh_holds_a_prereleases_wheel_to_maturins_spelling_of_its_version() {
    let target = "x86_64-unknown-linux-gnu";
    let released = release_tag()
        .trim_start_matches("llmlint-test-v")
        .to_string();
    let (file, entries) = good_wheel();
    let respelled = |to: &str| {
        let entries: serde_json::Map<_, _> = entries
            .iter()
            .map(|(k, v)| {
                let v = match v.as_str() {
                    Some(t) => t
                        .replace(&format!("Version: {released}"), &format!("Version: {to}"))
                        .into(),
                    None => v.clone(),
                };
                (k.replace(&released, to), v)
            })
            .collect();
        serde_json::json!([{ "file": file.replace(&released, to), "entries": entries }])
    };

    // A checkout whose manifest is the prerelease 0.9.0-rc.1.
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("checkout");
    fs::create_dir_all(checkout.join("llmlint-test")).unwrap();
    let manifest = fs::read_to_string(repo_root().join("llmlint-test/Cargo.toml")).unwrap();
    fs::write(
        checkout.join("llmlint-test/Cargo.toml"),
        manifest.replacen(
            &format!("version = \"{released}\""),
            "version = \"0.9.0-rc.1\"",
            1,
        ),
    )
    .unwrap();
    fs::copy(
        repo_root().join("llmlint-test/pyproject.toml"),
        checkout.join("llmlint-test/pyproject.toml"),
    )
    .unwrap();
    // What the archive packs beside the binary; their text is not under test.
    for file in [
        "llmlint-test/README.md",
        "llmlint-test/CHANGELOG.md",
        "LICENSE",
    ] {
        fs::write(checkout.join(file), file).unwrap();
    }
    let tag = "llmlint-test-v0.9.0-rc.1";

    let out = dir.path().join("out");
    let path = stood_in_build_with(
        &dir.path().join("rc"),
        &respelled("0.9.0rc1"),
        0,
        serde_json::json!({ "spelling": "0.9.0rc1" }),
    );
    let built = package_in(&checkout, &[out.to_str().unwrap(), target], tag, &path);
    assert!(built.status.success(), "{built:?}");
    assert!(out.join(file.replace(&released, "0.9.0rc1")).is_file());

    let out = dir.path().join("refused");
    let path = stood_in_build_with(
        &dir.path().join("other"),
        &respelled("0.9.0"),
        0,
        serde_json::json!({ "spelling": "0.9.0rc1" }),
    );
    let said = refused(&package_in(
        &checkout,
        &[out.to_str().unwrap(), target],
        tag,
        &path,
    ));
    assert!(
        said.contains(
            "declares version 0.9.0, not 0.9.0rc1, maturin's spelling of llmlint-test/Cargo.toml's 0.9.0-rc.1"
        ),
        "{said}"
    );
}
