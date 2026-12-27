//! Running one program for one answer, and ending it with everything it started: when
//! its time is up, when it says too much, and when this process ends.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use llmlint::discovery::{end_running, ProgramTree};
use llmlint::history::documents::ToolVersion;

/// How often a program that has not ended is looked at.
const LOOK: Duration = Duration::from_millis(2);

/// The most a program may say, in bytes.
const MOST: u64 = 256_000_000;

/// The programs running now, and whether they are to end.
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static ENDING: AtomicBool = AtomicBool::new(false);

/// What a program that ended by itself said.
pub(crate) struct Said {
    pub succeeded: bool,
    pub output: Vec<u8>,
    pub errors: String,
}

#[derive(Debug)]
pub(crate) enum NotRun {
    NotStarted(io::Error),
    TimedOut,
    /// It said more than it may, or this process is ending.
    Ended,
}

/// The value of an environment variable that says something.
pub(crate) fn variable(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// Run `command` to its end, or end it and all it started once `within` is over.
pub(crate) fn run(command: &mut Command, within: Duration) -> Result<Said, NotRun> {
    run_saying(command, within, MOST)
}

/// The same, for a program that may say no more than `most` bytes.
fn run_saying(command: &mut Command, within: Duration, most: u64) -> Result<Said, NotRun> {
    let deadline = Instant::now() + within;
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let counted = Counted::new();
    let mut tree = ProgramTree::start(command).map_err(NotRun::NotStarted)?;
    let (_, output) = tree.pipes();
    let output = collect(output, most);
    let errors = collect(tree.errors(), most);
    let mut said = None;
    while !tree.first_has_ended() {
        let ending = ENDING.load(Ordering::Relaxed);
        if ending || Instant::now() >= deadline {
            end_all_of(tree);
            return Err(if ending {
                NotRun::Ended
            } else {
                NotRun::TimedOut
            });
        }
        if said.is_some() {
            thread::sleep(LOOK);
            continue;
        }
        match output.recv_timeout(LOOK) {
            Ok(text) if text.len() as u64 > most => {
                end_all_of(tree);
                return Err(NotRun::Ended);
            }
            Ok(text) => said = Some(text),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(LOOK),
        }
    }
    let succeeded = tree.end();
    drop(counted);
    // What it wrote is all written; a process that left its tree can hold a pipe open.
    let rest = |from: Receiver<Vec<u8>>| from.recv_timeout(Duration::from_secs(5));
    let output = match said {
        Some(said) => said,
        None => rest(output).map_err(|_| NotRun::TimedOut)?,
    };
    if output.len() as u64 > most {
        return Err(NotRun::Ended);
    }
    Ok(Said {
        succeeded,
        output,
        errors: String::from_utf8_lossy(&rest(errors).unwrap_or_default()).into_owned(),
    })
}

/// The version `program --version` ends with, where it gives one within `within`.
pub(crate) fn version(program: &Path, within: Duration) -> Option<ToolVersion> {
    let mut command = Command::new(program);
    command.arg("--version").stdin(Stdio::null());
    let said = run(&mut command, within)
        .ok()
        .filter(|said| said.succeeded)?;
    let text = String::from_utf8(said.output).ok()?;
    ToolVersion::try_from(text.split_whitespace().next_back()?.to_string()).ok()
}

/// Everything `from` gives, read apart so that a full pipe never stops its program.
fn collect(from: Option<impl Read + Send + 'static>, most: u64) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    if let Some(from) = from {
        thread::spawn(move || {
            let mut said = Vec::new();
            let _ = from.take(most + 1).read_to_end(&mut said);
            let _ = send.send(said);
        });
    }
    receive
}

/// Counts a program as running until it is dropped.
struct Counted;

impl Counted {
    fn new() -> Self {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// End every program an API of this process started, and start none after: for a server
/// that is about to end. Without it one may run until its own limit is over.
pub fn end_programs() {
    ENDING.store(true, Ordering::Relaxed);
    let until = Instant::now() + Duration::from_secs(2);
    while RUNNING.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        thread::sleep(LOOK);
    }
    end_running();
}

/// End a program that did not end by itself, and what it started in groups of their own,
/// as llmlint-test starts a discovery plugin.
fn end_all_of(tree: ProgramTree) {
    let started = started_by(tree.id());
    drop(tree);
    end_each(&started);
}

/// Every process `first` started and theirs, but not itself.
#[cfg(unix)]
fn started_by(first: u32) -> Vec<u32> {
    let mut found = children(first);
    let mut at = 0;
    while let Some(next) = found.get(at) {
        let more = children(*next);
        found.extend(more);
        at += 1;
    }
    found
}

#[cfg(target_os = "linux")]
fn children(of: u32) -> Vec<u32> {
    let threads = std::fs::read_dir(format!("/proc/{of}/task"));
    let lists = threads.into_iter().flatten().flatten();
    lists
        .filter_map(|thread| std::fs::read_to_string(thread.path().join("children")).ok())
        .flat_map(|list| {
            let ids = list.split_whitespace().filter_map(|id| id.parse().ok());
            ids.collect::<Vec<u32>>()
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn children(of: u32) -> Vec<u32> {
    let mut ids = [0 as libc::pid_t; 1024];
    // SAFETY: the buffer is as long as is said, and outlives the call.
    let count = unsafe {
        libc::proc_listchildpids(
            of as libc::pid_t,
            ids.as_mut_ptr().cast(),
            std::mem::size_of_val(&ids) as libc::c_int,
        )
    };
    let count = usize::try_from(count).unwrap_or(0).min(ids.len());
    ids[..count].iter().map(|id| *id as u32).collect()
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn children(_: u32) -> Vec<u32> {
    Vec::new()
}

#[cfg(unix)]
fn end_each(started: &[u32]) {
    use rustix::process::{kill_process, Pid, Signal};
    for id in started {
        if let Some(pid) = Pid::from_raw(*id as i32) {
            // One already ended with its group is no longer there.
            let _ = kill_process(pid, Signal::KILL);
        }
    }
}

/// A job holds everything started in it, whatever group that is in.
#[cfg(windows)]
fn started_by(_: u32) -> Vec<u32> {
    Vec::new()
}

#[cfg(windows)]
fn end_each(_: &[u32]) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str, most: u64) -> Result<Said, NotRun> {
        let mut command = Command::new("sh");
        command.args(["-c", script]).stdin(Stdio::null());
        run_saying(&mut command, Duration::from_secs(20), most)
    }

    #[test]
    fn a_program_that_says_too_much_is_ended_and_one_that_says_enough_is_heard() {
        let said = shell("echo out; echo why >&2; exit 3", 100).unwrap();
        assert!(!said.succeeded);
        assert_eq!(
            (said.output, said.errors),
            (b"out\n".to_vec(), "why\n".to_string())
        );
        // Whether it goes on for ever or has already ended.
        for script in ["yes", "echo a line of more than ten"] {
            assert!(matches!(shell(script, 10), Err(NotRun::Ended)), "{script}");
        }
    }
}
