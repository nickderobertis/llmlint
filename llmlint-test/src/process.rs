//! The one place llmlint-test starts a process: the `llmlint` it tests and the
//! `oneharness` its judge runs through, each a binary the settings name. Git is
//! never spawned here or anywhere else in the package; every git read goes
//! through onevcs's `history` module (a committed test holds both).

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::{Error, Program, Result};

/// What a finished process printed, and how it ended.
#[derive(Debug, Clone)]
pub struct Output {
    /// Its exit code, `None` when a signal ended it.
    pub code: Option<i32>,
    /// Everything it wrote to stdout.
    pub stdout: String,
    /// Everything it wrote to stderr.
    pub stderr: String,
}

/// Run `program` with `args` in `cwd` to completion, its stdin closed.
///
/// `what` names the program in the error a failed spawn becomes (for instance
/// "llmlint", so the message says which setting names the binary).
pub fn run<S: AsRef<OsStr>>(
    what: Program,
    program: &str,
    args: &[S],
    cwd: &Path,
    env: &[(&str, &OsStr)],
) -> Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().map_err(|error| Error::Spawn {
        what,
        program: program.to_string(),
        reason: error.to_string(),
    })?;
    // Stdout is the report read back, so it must be the text printed; stderr
    // is only ever quoted to a person, so a stray byte there is shown as `�`.
    let stdout = String::from_utf8(output.stdout).map_err(|e| Error::Output {
        what,
        program: program.to_string(),
        reason: e.to_string(),
    })?;
    Ok(Output {
        code: output.status.code(),
        stdout,
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

    /// Every source file of the package, with its text.
    fn sources() -> Vec<(String, String)> {
        let dir = Path::new(MANIFEST_DIR).join("src");
        let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
            .expect("read src/")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "rs"))
            .map(|p| {
                let name = p.file_name().expect("name").to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&p).expect("read source"))
            })
            .collect();
        out.sort();
        out
    }

    /// No source starts a process except this module, and nothing names git as
    /// a program: every git read goes through onevcs.
    #[test]
    fn no_source_spawns_git_or_any_process_outside_this_module() {
        let (spawn, program) = (["Command", "::new"].concat(), ["\"gi", "t\""].concat());
        for (name, text) in sources() {
            // The probes above are built so this file's own text never matches.
            if name != "process.rs" {
                assert!(!text.contains(&spawn), "src/{name} starts a process");
            }
            assert!(
                !text.contains(&program),
                "src/{name} names git as a program"
            );
        }
    }

    /// The package reaches a git library (git2, libgit2, gix) only through
    /// onevcs, read from its lockfile's dependency graph.
    #[test]
    fn git_libraries_are_reached_only_through_onevcs() {
        let lock = std::fs::read_to_string(Path::new(MANIFEST_DIR).join("Cargo.lock"))
            .expect("read Cargo.lock");
        let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut current = String::new();
        let mut in_deps = false;
        for line in lock.lines() {
            let line = line.trim();
            if let Some(name) = line.strip_prefix("name = \"") {
                current = name.trim_end_matches('"').to_string();
                graph.entry(current.clone()).or_default();
                in_deps = false;
            } else if line.starts_with("dependencies = [") {
                in_deps = true;
            } else if in_deps && line == "]" {
                in_deps = false;
            } else if in_deps {
                let dep = line.trim_matches(|c| c == '"' || c == ',');
                let dep = dep.split_whitespace().next().unwrap_or(dep);
                graph
                    .get_mut(&current)
                    .expect("package")
                    .push(dep.to_string());
            }
        }
        let is_git = |name: &str| {
            name == "git2" || name == "libgit2-sys" || name == "gix" || name.starts_with("gix-")
        };
        assert!(
            graph.keys().any(|n| is_git(n)),
            "the lockfile holds no git library, so this test proves nothing"
        );
        let mut seen = BTreeSet::new();
        let mut stack = vec!["llmlint-test".to_string()];
        while let Some(name) = stack.pop() {
            if !seen.insert(name.clone()) || name == "onevcs" {
                continue;
            }
            assert!(
                !is_git(&name),
                "llmlint-test reaches git library {name} other than through onevcs"
            );
            stack.extend(graph.get(&name).cloned().unwrap_or_default());
        }
        assert!(seen.contains("onevcs"), "llmlint-test depends on onevcs");
    }
}
