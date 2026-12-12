//! `scripts/install.sh --package llmlint-test`, the release-archive installer,
//! run for real (as `curl … | sh` runs it) against a served repository's tags,
//! which the real `git ls-remote` lists, and release assets served over HTTP
//! from this process: the archive release-llmlint-test.yml publishes for this
//! host, packed around the freshly built llmlint-test. The repository holds
//! newer llmlint releases and older llmlint-test ones, so only a script that
//! picks the newest llmlint-test release itself installs it. No Sigstore
//! verifier is on PATH, so the checksum root decides.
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
const TOOLS: [&str; 21] = [
    "sh",
    "uname",
    "sysctl",
    "curl",
    "git",
    "sed",
    "awk",
    "grep",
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

/// A directory linking each host tool in `tools` the host has.
fn tool_dir(bin: &Path, tools: &[&str]) -> PathBuf {
    std::fs::create_dir_all(bin).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in tools {
        if let Some(found) = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
        {
            std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
        }
    }
    bin.to_path_buf()
}

/// `git` in `dir`, with no inherited repository selection (a hook's
/// `GIT_DIR`, say) leaking in.
fn git(dir: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&name);
        }
    }
    let out = cmd
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// A bare repository at `dir` whose tags are exactly `tags`, all on one
/// commit, served to the installer as a `file://` URL.
fn tagged_repo(dir: &Path, tags: &[&str]) -> String {
    let work = dir.with_extension("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q"]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "release"]);
    for tag in tags {
        git(&work, &["tag", tag]);
    }
    git(
        &work,
        &["clone", "-q", "--bare", ".", dir.to_str().unwrap()],
    );
    format!("file://{}", dir.display())
}

/// One forge serving the newest llmlint-test release for this host: the
/// repository its tags are listed from, the archive under `/mirror` on one
/// origin, its checksum under `/sums` on another.
struct Forge {
    dir: tempfile::TempDir,
    root: PathBuf,
    tag: String,
    stem: String,
    files: Files,
    repo: String,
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

        // Newer llmlint releases, older llmlint-test ones (0.0.10 above 0.0.9
        // by number, not text) and a newer llmlint-test prerelease, which is
        // passed over.
        let repo = tagged_repo(
            &dir.path().join("releases.git"),
            &[
                "v9.9.9",
                "v11.0.0",
                "v100.0.0",
                "llmlint-test-v0.0.1",
                "llmlint-test-v99.0.0-rc.1",
                &tag,
                "llmlint-test-v0.0.9",
                "llmlint-test-v0.0.10",
            ],
        );
        let files: Files = Arc::default();
        {
            let mut served = files.lock().unwrap();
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
        let tools = tool_dir(&dir.path().join("tools"), &TOOLS);
        Forge {
            dir,
            root,
            tag,
            stem,
            files,
            repo,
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

    /// install.sh with `args` into `to`, wired to this forge, on a PATH of
    /// only the host tools it uses.
    fn install(&self, to: &Path, args: &[&str]) -> Output {
        self.install_from(&self.repo, &self.tools, to, args)
    }

    /// install.sh listing the tags of `repo`, on a PATH of only `tools`.
    fn install_from(&self, repo: &str, tools: &Path, to: &Path, args: &[&str]) -> Output {
        Command::new("sh")
            .arg(self.root.join("scripts/install.sh"))
            .args(["--to", to.to_str().unwrap()])
            .args(args)
            .env_clear()
            .env("PATH", tools)
            .env("HOME", self.path())
            .env("TMPDIR", self.path())
            .env("LLMLINT_GIT_URL", repo)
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
            "installed llmlint-test {} to {}/llmlint-test; llmlint-test runs llmlint and \
             oneharness: install them with 'pip install llmlint-cli'.\n",
            forge.tag,
            to.display()
        )) && said.contains("checksum OK."),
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

    // A listing with any line that is not `<sha>TAB refs/tags/llmlint-test-v
    // <semver>` is refused whole, though it names a good release too. That
    // includes a number longer than 9 digits, which the shell's integer
    // comparison could not order: refusing it keeps an older release from
    // being chosen over it.
    for bad in [
        "llmlint-test-v01.0.0",
        "llmlint-test-v1.0",
        "llmlint-test-vnext",
        "llmlint-test-v99999999999999999999.0.0",
        "llmlint-test-v1.0.1000000000",
    ] {
        let repo = tagged_repo(
            &forge.path().join(format!("{bad}.git")),
            &[&forge.tag, "v99.0.0", bad],
        );
        let to = forge.path().join("malformed");
        let said = refused(
            &forge.install_from(&repo, &forge.tools, &to, &["--package", "llmlint-test"]),
            &to,
        );
        assert!(
            said.contains("git ls-remote listed a line that is not")
                && said.contains(&format!("refs/tags/{bad};"))
                && said.contains("--version llmlint-test-vX.Y.Z"),
            "{bad}: {said}"
        );
    }

    // A repository that cannot be listed, or holds no llmlint-test release,
    // says so, and how to pick one.
    let missing = format!("file://{}", forge.path().join("missing.git").display());
    let to = forge.path().join("unlisted");
    let said = refused(
        &forge.install_from(&missing, &forge.tools, &to, &["--package", "llmlint-test"]),
        &to,
    );
    assert!(
        said.contains(&format!("could not list the tags of {missing}")),
        "{said}"
    );
    // Only llmlint's releases: git lists no llmlint-test tag at all.
    let repo = tagged_repo(
        &forge.path().join("llmlint-releases.git"),
        &["v9.9.9", "v10.0.0"],
    );
    let to = forge.path().join("unlisted-package");
    let said = refused(
        &forge.install_from(&repo, &forge.tools, &to, &["--package", "llmlint-test"]),
        &to,
    );
    assert!(
        said.contains("has no llmlint-test-vX.Y.Z release tag")
            && said.contains("--version llmlint-test-vX.Y.Z"),
        "{said}"
    );
    // Only a prerelease: listed, then passed over.
    let repo = tagged_repo(
        &forge.path().join("llmlint-only.git"),
        &["v9.9.9", "v10.0.0", "llmlint-test-v1.0.0-rc.1"],
    );
    let to = forge.path().join("none");
    let said = refused(
        &forge.install_from(&repo, &forge.tools, &to, &["--package", "llmlint-test"]),
        &to,
    );
    assert!(
        said.contains("has no llmlint-test-vX.Y.Z release tag")
            && said.contains("--version llmlint-test-vX.Y.Z"),
        "{said}"
    );

    // Without git the newest release cannot be found: the refusal names how
    // to install git or pin the release, and a pinned release installs
    // without it.
    let no_git: Vec<&str> = TOOLS.into_iter().filter(|t| *t != "git").collect();
    let tools = tool_dir(&forge.path().join("no-git"), &no_git);
    let to = forge.path().join("gitless");
    let said = refused(
        &forge.install_from(&forge.repo, &tools, &to, &["--package", "llmlint-test"]),
        &to,
    );
    assert!(
        said.contains("need git to find the newest llmlint-test release: install git")
            && said.contains("--version llmlint-test-vX.Y.Z"),
        "{said}"
    );
    let out = forge.install_from(
        &forge.repo,
        &tools,
        &to,
        &["--package", "llmlint-test", "--version", &forge.tag],
    );
    assert!(
        out.status.success() && to.join("llmlint-test").is_file(),
        "{out:?}"
    );

    // A pinned release that is not the package's own tag, by the grammar the
    // listing is held to, is refused before anything is downloaded: it would
    // name the download URLs and the temporary files, so a path in it must
    // never reach them.
    for bad in [
        "../../escape",
        "llmlint-test-v1.0.0/../../escape",
        &format!("{}/..", forge.tag),
        "v1.0.0",
        "llmlint-test-v1.0.1000000000",
        "llmlint-test-v1.0.0-",
        "llmlint-test-v1.0.0+",
        "llmlint-test-v1.0.0-..",
        "llmlint-test-v1.0.0+build+extra",
    ] {
        let to = forge.path().join("pinned");
        let said = refused(
            &forge.install(&to, &["--package", "llmlint-test", "--version", bad]),
            &to,
        );
        assert!(
            said.contains(&format!("'{bad}' is not a llmlint-test release tag"))
                && said.contains("--version llmlint-test-vX.Y.Z")
                && !said.contains("downloading"),
            "{bad}: {said}"
        );
    }

    // An unknown package is refused.
    let to = forge.path().join("unknown");
    let said = refused(&forge.install(&to, &["--package", "llmlint-tests"]), &to);
    assert!(
        said.contains("unknown package: llmlint-tests (llmlint or llmlint-test)"),
        "{said}"
    );
}
