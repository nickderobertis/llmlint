//! The one place llmlint-test starts a process: the `llmlint` it tests and the
//! `oneharness` its judge runs through, each a binary the settings name. Git is
//! never spawned here or anywhere else in the package: how git and a code host
//! behave is known only to onevcs's `history` module (committed tests hold it).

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

/// Run `program` with `args` in `cwd` to completion, its stdin empty.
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
    run_with_stdin(what, program, args, cwd, env, Stdio::null())
}

/// [`run`], with a stdin of the caller's.
pub fn run_with_stdin<S: AsRef<OsStr>>(
    what: Program,
    program: &str,
    args: &[S],
    cwd: &Path,
    env: &[(&str, &OsStr)],
    stdin: Stdio,
) -> Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(stdin)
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

    /// Every source file of the package and of its budget measurer, with its
    /// text.
    fn sources() -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut dirs = ["src", "budgets/src"]
            .map(|dir| Path::new(MANIFEST_DIR).join(dir))
            .to_vec();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("list the sources") {
                let path = entry.expect("list the sources").path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    let name = path.strip_prefix(MANIFEST_DIR).expect("in the package");
                    let name = name.to_string_lossy().replace('\\', "/");
                    out.push((name, std::fs::read_to_string(&path).expect("read source")));
                }
            }
        }
        out.sort();
        assert!(
            ["src/process.rs", "budgets/src/main.rs"]
                .iter()
                .all(|expected| out.iter().any(|(name, _)| name == expected)),
            "both source trees were read"
        );
        out
    }

    /// No source starts a process except this module and the budget measurer
    /// (which times the llmlint-test it is given), and none names git as a
    /// program.
    #[test]
    fn only_this_module_and_the_budget_measurer_start_processes_and_no_source_names_git_as_one() {
        let (spawn, program) = (["Command", "::new"].concat(), ["\"gi", "t\""].concat());
        for (name, text) in sources() {
            // The probes above are built so this file's own text never matches.
            if !["src/process.rs", "budgets/src/main.rs"].contains(&name.as_str()) {
                assert!(!text.contains(&spawn), "{name} starts a process");
            }
            assert!(!text.contains(&program), "{name} names git as a program");
        }
    }

    /// What no source may hold, as (what it is, its pattern): each is something
    /// onevcs's `history` module answers. Each pattern is written so that its
    /// own text here does not match it.
    const GIT_KNOWLEDGE: [(&str, &str); 4] = [
        (
            "a git command",
            r"\bgi[t] +(?:-|(?:add|apply|branch|cat-file|checkout|clone|commit|config|diff|fetch|init|log|ls-files|ls-remote|merge|merge-base|pull|push|rebase|remote|reset|restore|rev-list|rev-parse|show|stash|status|submodule|switch|tag|update-ref|worktree)\b)",
        ),
        ("the repository's own directory", r"\.gi[t]\b"),
        ("a host's or git's ref path", r"\bref[s]/"),
        (
            "a gitignore matcher",
            r"\bignor[e]::|\bWalkBuilde[r]\b|\bGitignor[e]",
        ),
    ];

    #[test]
    fn no_source_holds_git_knowledge() {
        for (what, pattern) in GIT_KNOWLEDGE {
            let pattern = regex::Regex::new(pattern).expect("a pattern");
            for (name, text) in sources() {
                let found = pattern.find(&text).map(|found| found.as_str());
                assert_eq!(found, None, "{name} names {what}: ask onevcs instead");
            }
        }
    }

    /// The patterns catch what each names, so a clean tree means something.
    #[test]
    fn the_git_knowledge_patterns_catch_what_they_name() {
        let samples: [&[String]; 4] = [
            &[
                ["run `git", " fetch --unshallow`"].concat(),
                ["`git", " -C dir`"].concat(),
            ],
            &[["dir.join(\".gi", "t\")"].concat()],
            &[["ref", "s/heads/main"].concat()],
            &[
                ["ignore", "::Walk::new(root)"].concat(),
                ["Walk", "Builder::new(root)"].concat(),
            ],
        ];
        for ((what, pattern), samples) in GIT_KNOWLEDGE.iter().zip(samples) {
            let pattern = regex::Regex::new(pattern).expect("a pattern");
            for sample in samples {
                assert!(pattern.is_match(sample), "{what}: {sample}");
            }
        }
        // What a source may still say: what git ignores, in prose.
        let prose = "a file `.gitignore` excludes, which git does not list";
        for (what, pattern) in GIT_KNOWLEDGE {
            let pattern = regex::Regex::new(pattern).expect("a pattern");
            assert!(!pattern.is_match(prose), "{what}");
        }
    }

    /// The package reaches a git library (git2, libgit2, gix) only through
    /// onevcs, and the `ignore` crate (a gitignore walker) only through llmlint, whose
    /// lint walks with it, read from its lockfile's dependency graph.
    #[test]
    fn git_libraries_are_reached_only_through_onevcs_and_ignore_only_through_llmlint() {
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
        // Everything reached from llmlint-test, stopping at `boundary`.
        let reached = |boundary: &str| {
            let mut seen = BTreeSet::new();
            let mut stack = vec!["llmlint-test".to_string()];
            while let Some(name) = stack.pop() {
                if seen.insert(name.clone()) && name != boundary {
                    stack.extend(graph.get(&name).cloned().unwrap_or_default());
                }
            }
            seen
        };
        let short_of_onevcs = reached("onevcs");
        assert!(
            short_of_onevcs.contains("onevcs"),
            "llmlint-test depends on onevcs"
        );
        for name in &short_of_onevcs {
            assert!(
                !is_git(name),
                "llmlint-test reaches git library {name} other than through onevcs"
            );
        }
        // onebudgetspec-core, the budget measurer's, holds it in this lockfile.
        assert!(graph.contains_key("ignore"), "the lockfile names `ignore`");
        assert!(
            !reached("llmlint").contains("ignore"),
            "llmlint-test reaches the `ignore` crate other than through llmlint"
        );
    }
}
