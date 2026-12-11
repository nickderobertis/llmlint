//! `llmlint-test/install.sh`, the release-archive installer, run for real (as
//! `curl … | sh` runs it) against a release list and release assets served
//! over HTTP from this process: the archive release-llmlint-test.yml
//! publishes for this host, packed around the freshly built llmlint-test.
//! Only the forge is stood in, and, where a journey is about the host, the
//! `uname`, `sysctl` and Sigstore verifiers the installer asks. The list holds
//! newer llmlint releases and an older llmlint-test one, listed first, so only
//! a script that picks the newest llmlint-test release itself installs
//! anything.

// llmlint: ignore-file[e2e_not_mocked] the real install.sh runs under the host's sh with the host's curl, tar, awk and hash tools against a real HTTP server on localhost; a test cannot own the host's OS and CPU or whether Rosetta translates it (`uname`, `sysctl`), nor hold a Sigstore bundle signed by release-llmlint-test.yml's OIDC identity (`cosign`, `sigstore`, `gh`), so only those are stood in, each verifier accepting only the exact arguments the installer must pass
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
        self.install_on(&path, args, env)
    }

    /// install.sh with `args` on exactly `path`, wired to this forge, with
    /// `env` set over the wiring.
    fn install_on(&self, path: &std::ffi::OsStr, args: &[&str], env: &[(&str, &str)]) -> Output {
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
fn install_sh_reads_the_list_as_json_and_refuses_one_that_is_not_a_list_of_releases() {
    let forge = Forge::new();
    // GitHub's API may answer on one line, after whitespace, at a URL with a
    // query: every release on it counts, and only a release's own
    // `tag_name`, never one nested in another field.
    let compact = format!(
        "\n  [{{\"tag_name\":\"v10.0.0\",\"draft\":false,\"id\":-1.5e3,\"author\":{{\"tag_name\":\"llmlint-test-v99.9.9\"}},\"assets\":[]}},{{\"name\":\"a \\\"quoted\\\" [name]\",\"tag_name\":\"{}\"}},{{\"tag_name\":\"llmlint-test-v0.0.9\",\"body\":null}}]  \n",
        forge.tag
    );
    forge.put("/releases?per_page=100", compact.as_bytes());
    let to = forge.path().join("bin");
    let list = format!("{}/releases?per_page=100", forge.mirror);
    let out = forge.install_with(
        &["--to", to.to_str().unwrap()],
        None,
        &[("LLMLINT_TEST_RELEASES_URL", &list)],
    );
    installed(&forge, &out, &to, "its SHA-256 checksum");

    let tag = &forge.tag;
    for (body, says) in [
        (
            format!("{{\"message\": \"Not Found\", \"tag_name\": \"{tag}\"}}"),
            "it is not a JSON array",
        ),
        ("<html>rate limited</html>".to_string(), "it holds an unexpected \"<\""),
        (
            format!("[{{\"tag_name\": \"{tag}\"}}, {{\"tag_name\": \"v1"),
            "a string is cut off",
        ),
        (format!("[{{\"tag_name\": \"{tag}\"}},"), "it is cut off"),
        (format!("[\"{tag}\"]"), "an entry is not a release object"),
        (format!("[{{\"tag_name\" \"{tag}\"}}]"), "a value is out of place"),
        (format!("[{{\"tag_name\": \"{tag}\"]"), "a bracket does not match"),
        (format!("[{{\"tag_name\": \"{tag}\"}}] []"), "there is text after the list"),
        ("".to_string(), "it is empty"),
    ] {
        forge.put("/releases", body.as_bytes());
        let said = refused(&forge.install(&forge.path().join("not-a-list")));
        assert!(
            said.contains(&format!("is not a JSON array of releases ({says})"))
                && said.contains("--version <tag>"),
            "{body}: {said}"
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

/// A stand-in Sigstore verifier `name` vouching only when called with exactly
/// the arguments install.sh must pass for this release (`stem`), and only for
/// the bundle the forge served.
fn verifier(dir: &Path, name: &str, stem: &str) {
    // `None` is the downloaded bundle, `Some("")` the downloaded archive, any
    // other `Some` that argument exactly.
    let bundle = None;
    let archive = Some("");
    let args: Vec<Option<&str>> = match name {
        "cosign" => vec![
            Some("verify-blob-attestation"),
            Some("--new-bundle-format"),
            Some("--bundle"),
            bundle,
            Some("--type"),
            Some("https://slsa.dev/provenance/v1"),
            Some("--certificate-oidc-issuer"),
            Some("https://token.actions.githubusercontent.com"),
            Some("--certificate-identity-regexp"),
            Some(r"^https://github.com/nickderobertis/llmlint/\.github/workflows/release-llmlint-test\.yml@"),
            archive,
        ],
        "sigstore" => vec![
            Some("verify"),
            Some("github"),
            Some("--bundle"),
            bundle,
            Some("--offline"),
            Some("--repository"),
            Some("nickderobertis/llmlint"),
            archive,
        ],
        "gh" => vec![
            Some("attestation"),
            Some("verify"),
            archive,
            Some("--bundle"),
            bundle,
            Some("--repo"),
            Some("nickderobertis/llmlint"),
        ],
        other => panic!("no verifier {other}"),
    };
    let mut body = format!(
        "bad() {{ echo \"unexpected arguments: $*\" >&2; exit 1; }}\n[ $# -eq {} ] || bad \"$@\"\n",
        args.len()
    );
    for (i, arg) in args.iter().enumerate() {
        let at = format!("${{{}}}", i + 1);
        body += &match arg {
            None => format!(
                "case \"{at}\" in */'{stem}.tar.gz.sigstore.json') ;; *) bad \"$@\" ;; esac\n\
                 [ \"$(cat \"{at}\")\" = '{BUNDLE}' ] || {{ echo 'not the served bundle' >&2; exit 1; }}\n"
            ),
            Some("") => format!("case \"{at}\" in */'{stem}.tar.gz') ;; *) bad \"$@\" ;; esac\n"),
            Some(exact) => format!("[ \"{at}\" = '{exact}' ] || bad \"$@\"\n"),
        };
    }
    stub(dir, name, &body);
}

const BUNDLE: &str = "{\"stand-in\": \"bundle\"}";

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
        said.contains("no Sigstore verifier is installed, and the only checksum shares the mirror's origin")
            && said.contains("Install a verifier"),
        "{said}"
    );
    assert!(!to.join("llmlint-test").exists());

    // Each verifier that vouches is enough, even then.
    forge.put(&bundle, BUNDLE.as_bytes());
    for name in ["cosign", "sigstore", "gh"] {
        let stubs = forge.path().join(format!("stubs-{name}"));
        verifier(&stubs, name, &forge.stem);
        let to = forge.path().join(format!("by-{name}"));
        let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &same_origin);
        installed(
            &forge,
            &out,
            &to,
            &format!("its Sigstore provenance ({name})"),
        );
    }

    // A verifier that cannot vouch: the checksum root decides, and the one
    // line says why.
    let stubs = forge.path().join("stubs-failing");
    stub(
        &stubs,
        "cosign",
        "echo 'Error: no matching signatures' >&2; exit 1",
    );
    let to = forge.path().join("by-checksum");
    let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &[]);
    installed(
        &forge,
        &out,
        &to,
        "its SHA-256 checksum, as no installed Sigstore verifier vouched for the attestation",
    );
    // With no checksum root, the verifier's own output and the refusal.
    let said = refused(&forge.install_with(
        &["--to", forge.path().join("unverified").to_str().unwrap()],
        Some(&stubs),
        &same_origin,
    ));
    assert!(
        said.contains("  Error: no matching signatures\n")
            && said.contains("no installed Sigstore verifier vouched for the attestation, and the only checksum shares the mirror's origin"),
        "{said}"
    );
    // So does a missing bundle.
    forge.drop_file(&bundle);
    let to = forge.path().join("no-bundle");
    let out = forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &[]);
    installed(
        &forge,
        &out,
        &to,
        &format!(
            "its SHA-256 checksum, as the release has no attestation bundle at {}{bundle}",
            forge.mirror
        ),
    );
    // And with neither a verifier's word nor a checksum root, nothing installs.
    let said =
        refused(&forge.install_with(&["--to", to.to_str().unwrap()], Some(&stubs), &same_origin));
    assert!(
        said.contains("has no attestation bundle at") && said.contains("shares the mirror's origin"),
        "{said}"
    );
}

/// One origin however it is spelled: host case and a default port do not make
/// a mirror's own checksum a second root. Refused before any download, so no
/// server need answer on these origins.
#[test]
fn install_sh_compares_origins_as_origins_and_refuses_malformed_urls() {
    let forge = Forge::new();
    for (mirror, sums) in [
        ("http://127.0.0.1:80/mirror", "http://127.0.0.1/sums"),
        ("https://Mirror.Example.COM/a", "https://mirror.example.com:443/b"),
    ] {
        let said = refused(&forge.install_with(
            &["--base-url", mirror],
            None,
            &[("LLMLINT_TEST_CHECKSUM_BASE_URL", sums)],
        ));
        assert!(
            said.contains("the only checksum shares the mirror's origin"),
            "{mirror} / {sums}: {said}"
        );
    }
    // Reading an origin needs tr; without it the run says so.
    let no_tr: Vec<&str> = TOOLS.iter().copied().filter(|t| *t != "tr").collect();
    let path = tool_dir(forge.path(), "no-tr", &no_tr);
    let said = refused(&forge.install_on(path.as_os_str(), &[], &[]));
    assert!(said.contains("check that tr is installed"), "{said}");

    for (setting, url, says) in [
        ("--base-url", "http://user:secret@127.0.0.1/m", "naming a host and an optional numeric port, without credentials"),
        ("--base-url", "http:///m", "naming a host"),
        ("--base-url", "http://127.0.0.1:8x/m", "an optional numeric port"),
        ("--base-url", "http://127.0.0.1/m?x=1", "takes no query or fragment"),
        ("--base-url", "http://127.0.0.1/m#x", "takes no query or fragment"),
        ("--base-url", "http://127.0.0.1/a b", "without spaces or backslashes"),
        ("LLMLINT_TEST_CHECKSUM_BASE_URL", "https://@x.example/s", "without credentials"),
        ("LLMLINT_TEST_RELEASES_URL", "ftp://x.example/releases", "must be an http:// or https:// URL"),
        ("LLMLINT_TEST_RELEASES_URL", "https://?per_page=100", "naming a host"),
    ] {
        let out = if setting == "--base-url" {
            forge.install_with(&["--base-url", url], None, &[])
        } else {
            forge.install_with(&[], None, &[(setting, url)])
        };
        let said = refused(&out);
        assert!(said.contains(&format!("not '{url}'")) && said.contains(says), "{url}: {said}");
    }
}

/// The checksum root must answer a digest, and any one of the hash tools a
/// host may have computes the archive's.
#[test]
fn install_sh_needs_a_checksum_digest_and_hashes_with_whichever_tool_the_host_has() {
    let forge = Forge::new();
    let sum = format!("/sums/{}/{}.sha256", forge.tag, forge.stem);
    let served = forge.files.lock().unwrap()[&sum].clone();
    let on_host = |tool: &str| {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .any(|d| d.join(tool).is_file())
    };
    // Each tool alone: the one the host lacks is skipped (stock macOS has no
    // sha256sum, a minimal Linux no shasum).
    for tool in ["sha256sum", "shasum", "openssl"] {
        if !on_host(tool) {
            continue;
        }
        let only: Vec<&str> = TOOLS
            .iter()
            .copied()
            .filter(|t| !["sha256sum", "shasum", "openssl"].contains(t) || t == &tool)
            .collect();
        let path = tool_dir(forge.path(), &format!("only-{tool}"), &only);
        let to = forge.path().join(format!("by-{tool}"));
        let out = forge.install_on(path.as_os_str(), &["--to", to.to_str().unwrap()], &[]);
        installed(&forge, &out, &to, "its SHA-256 checksum");
    }
    let none: Vec<&str> = TOOLS
        .iter()
        .copied()
        .filter(|t| !["sha256sum", "shasum", "openssl"].contains(t))
        .collect();
    let path = tool_dir(forge.path(), "no-hash", &none);
    let said = refused(&forge.install_on(path.as_os_str(), &[], &[]));
    assert!(
        said.contains("no SHA-256 tool (need sha256sum, shasum, or openssl); install one"),
        "{said}"
    );

    for body in [&b""[..], b"\n", b"not-a-digest  archive.tar.gz\n"] {
        forge.put(&sum, body);
        let said = refused(&forge.install(&forge.path().join("no-digest")));
        assert!(
            said.contains("holds no SHA-256 digest") && said.contains("--version <tag>"),
            "{body:?}: {said}"
        );
    }
    forge.drop_file(&sum);
    let said = refused(&forge.install(&forge.path().join("no-sum")));
    assert!(
        said.contains("checksum download failed from the trust root") && said.contains("LLMLINT_TEST_CHECKSUM_BASE_URL"),
        "{said}"
    );
    forge.put(&sum, &served);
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
