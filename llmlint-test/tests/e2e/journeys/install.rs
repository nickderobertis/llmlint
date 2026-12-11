//! `scripts/install.sh --package llmlint-test`, the release-archive installer,
//! run for real (as `curl … | sh` runs it) against a release list and release
//! assets served over HTTP from this process: the archive
//! release-llmlint-test.yml publishes for this host, packed around the freshly
//! built llmlint-test. The list holds a full first page of newer llmlint
//! releases, then older llmlint-test ones, listed first, so only a script that
//! reads every page and picks the newest llmlint-test release itself installs
//! it. No Sigstore verifier is on PATH,
//! so the checksum root decides.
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

/// The host tools the installer uses. No Sigstore verifier (cosign,
/// sigstore, gh) is among them, so the checksum root decides.
const TOOLS: [&str; 22] = [
    "sh",
    "uname",
    "sysctl",
    "curl",
    "sed",
    "awk",
    "grep",
    "tr",
    "expr",
    "mktemp",
    "mkdir",
    "rm",
    "tar",
    "gzip",
    "find",
    "install",
    "cp",
    "chmod",
    "basename",
    "sha256sum",
    "shasum",
    "openssl",
];

/// A directory linking each host tool in `TOOLS` the host has.
fn tool_dir(dir: &Path) -> PathBuf {
    let bin = dir.join("tools");
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in TOOLS {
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

/// The paths the installer reads the release list's pages from, under its API
/// URL.
const LIST: &str = "/api/releases?per_page=100&page=1";
const PAGE_2: &str = "/api/releases?per_page=100&page=2";

/// One forge serving the newest llmlint-test release for this host: the
/// archive under `/mirror` on one origin, its checksum under `/sums` on
/// another.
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
            // A full page of newer llmlint releases, then more of them and
            // older llmlint-test ones listed before the newest llmlint-test
            // release; a prerelease is passed over.
            let newer: Vec<String> = (0..100).map(|n| format!("v11.0.{n}")).collect();
            let newer: Vec<&str> = newer.iter().map(String::as_str).collect();
            served.insert(LIST.into(), release_list(&newer));
            served.insert(
                PAGE_2.into(),
                release_list(&[
                    "v9.9.9",
                    "llmlint-test-v0.0.1",
                    "llmlint-test-v99.0.0-rc.1",
                    "v10.0.0",
                    &tag,
                    "llmlint-test-v0.0.9",
                    "llmlint-test-v0.0.10",
                ]),
            );
            served.insert(
                format!("/mirror/{tag}/{stem}.tar.gz"),
                std::fs::read(&archive).unwrap(),
            );
            served.insert(format!("/sums/{tag}/{stem}.sha256"), sum.stdout);
        }
        // Two listeners: two origins, so the checksum root is independent of
        // the archive's mirror.
        let mirror = serve(files.clone());
        let sums = serve(files.clone());
        let tools = tool_dir(dir.path());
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

    /// Stop serving `path`: a request for it answers 404.
    fn drop_path(&self, path: &str) -> Vec<u8> {
        self.files.lock().unwrap().remove(path).unwrap()
    }

    fn put(&self, path: &str, body: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(path.into(), body.to_vec());
    }

    /// install.sh with `args` into `to`, wired to this forge, on a PATH of
    /// only the host tools it uses.
    fn install(&self, to: &Path, args: &[&str]) -> Output {
        Command::new("sh")
            .arg(self.root.join("scripts/install.sh"))
            .args(["--to", to.to_str().unwrap()])
            .args(args)
            .env_clear()
            .env("PATH", &self.tools)
            .env("HOME", self.path())
            .env("TMPDIR", self.path())
            .env("LLMLINT_API_URL", format!("{}/api", self.mirror))
            .env(
                "LLMLINT_RELEASE_BASE_URL",
                format!("{}/mirror", self.mirror),
            )
            .env("LLMLINT_CHECKSUM_BASE_URL", format!("{}/sums", self.sums))
            .output()
            .unwrap()
    }
}

fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

/// A refused install exits 1 and installs nothing into `to`.
fn refused(out: &Output, to: &Path) -> String {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(!to.join("llmlint-test").exists(), "{out:?}");
    stderr_of(out)
}

#[test]
fn install_sh_installs_the_newest_llmlint_test_release_and_refuses_a_bad_checksum() {
    let forge = Forge::new();
    let to = forge.path().join("bin");
    let out = forge.install(&to, &["--package", "llmlint-test"]);
    assert!(out.status.success(), "{out:?}");
    let said = stderr_of(&out);
    eprintln!("$ install.sh --package llmlint-test\n{said}");
    assert!(
        said.contains(&format!(
            "installed llmlint-test {} to {}/llmlint-test",
            forge.tag,
            to.display()
        )) && said.contains("checksum OK.")
            && said.contains("install them with 'pip install llmlint-cli'"),
        "{said}"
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

    // A checksum that does not match the archive is refused.
    let good =
        forge.files.lock().unwrap()[&format!("/sums/{}/{}.sha256", forge.tag, forge.stem)].clone();
    forge.put(
        &format!("/sums/{}/{}.sha256", forge.tag, forge.stem),
        format!("{}  {}.tar.gz\n", "0".repeat(64), forge.stem).as_bytes(),
    );
    let to = forge.path().join("tampered");
    let said = refused(&forge.install(&to, &["--package=llmlint-test"]), &to);
    eprintln!("$ install.sh --package=llmlint-test (checksum tampered)\n{said}");
    assert!(
        said.contains(&format!("checksum mismatch for {}.tar.gz", forge.stem)),
        "{said}"
    );
    forge.put(&format!("/sums/{}/{}.sha256", forge.tag, forge.stem), &good);

    // A release-list page that fails to download refuses the install,
    // whether it is the first page or one after a page that was read.
    for page in [PAGE_2, LIST] {
        let body = forge.drop_path(page);
        let to = forge.path().join("unlisted");
        let said = refused(&forge.install(&to, &["--package", "llmlint-test"]), &to);
        assert!(
            said.contains("could not query the release list"),
            "{page}: {said}"
        );
        forge.put(page, &body);
    }

    // A page that answers but is not a release list (an error object, a
    // cut-off body, an entry without a tag) is refused too, rather than read
    // as a short last page that ends the list early.
    for page in [PAGE_2, LIST] {
        for bad in [
            &b"{\"message\": \"API rate limit exceeded\"}\n"[..],
            &release_list(&["v1.0.0", "llmlint-test-v0.0.1"])[..40],
            &b"[\n  {\n    \"url\": \"https://api.github.com/x\"\n  }\n]\n"[..],
        ] {
            let body = forge.drop_path(page);
            forge.put(page, bad);
            let to = forge.path().join("malformed");
            let said = refused(&forge.install(&to, &["--package", "llmlint-test"]), &to);
            assert!(
                said.contains(&format!(
                    "page {} of the release list is not a release list",
                    if page == LIST { 1 } else { 2 }
                )) && said.contains("--version <tag>"),
                "{page}: {said}"
            );
            forge.put(page, &body);
        }
    }

    // A list printed on one line is read release by release, as a
    // pretty-printed one is.
    let body = forge.drop_path(LIST);
    let one_line: Vec<u8> = body.iter().copied().filter(|b| *b != b'\n').collect();
    forge.put(LIST, &one_line);
    let to = forge.path().join("minified");
    let out = forge.install(&to, &["--package", "llmlint-test"]);
    assert!(
        stderr_of(&out).contains(&format!("installed llmlint-test {}", forge.tag)),
        "{out:?}"
    );
    forge.put(LIST, &body);

    // A list with no llmlint-test release says so, and how to pick one.
    forge.put(
        LIST,
        &release_list(&["v9.9.9", "v10.0.0", "llmlint-test-v1.0.0-rc.1"]),
    );
    let to = forge.path().join("none");
    let said = refused(&forge.install(&to, &["--package", "llmlint-test"]), &to);
    assert!(
        said.contains("names no llmlint-test-vX.Y.Z release") && said.contains("--version <tag>"),
        "{said}"
    );

    // A pinned release needs no list; an unknown package is refused.
    let to = forge.path().join("pinned");
    let out = forge.install(&to, &["--package", "llmlint-test", "--version", &forge.tag]);
    assert!(
        out.status.success() && to.join("llmlint-test").is_file(),
        "{out:?}"
    );
    let to = forge.path().join("unknown");
    let said = refused(&forge.install(&to, &["--package", "llmlint-tests"]), &to);
    assert!(
        said.contains("unknown package: llmlint-tests (llmlint or llmlint-test)"),
        "{said}"
    );
}
