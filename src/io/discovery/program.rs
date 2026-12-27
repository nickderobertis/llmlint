//! One request to one program: what it is started with, and what ends it.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use super::tree::ProgramTree;
use crate::discovery::{
    starting_directory, DiscoveryPlugin, DiscoveryReason, Unread, VariableName,
};

/// How often a program that has not ended is looked at.
const LOOK: Duration = Duration::from_millis(5);

/// How long an answer already written may take to be read once its program ended.
const DRAIN: Duration = Duration::from_secs(5);

/// The caller's variables every program sees: where programs and the user's own
/// files are, and the locale.
const SHARED: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_ADDRESS",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_IDENTIFICATION",
    "LC_MEASUREMENT",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NAME",
    "LC_NUMERIC",
    "LC_PAPER",
    "LC_TELEPHONE",
    "LC_TIME",
];

/// What Windows programs cannot start or find their files without.
#[cfg(windows)]
const SYSTEM: &[&str] = &[
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
];
#[cfg(not(windows))]
const SYSTEM: &[&str] = &[];

fn shared(name: &str) -> bool {
    let is = |known: &&str| match cfg!(windows) {
        true => known.eq_ignore_ascii_case(name),
        false => **known == *name,
    };
    SHARED.iter().chain(SYSTEM).any(is)
}

/// The environment `plugin` is started with, or the variables it lacks.
fn environment(plugin: &DiscoveryPlugin) -> Result<Vec<(OsString, OsString)>, Unread> {
    let mut environment: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| name.to_str().is_some_and(shared))
        .collect();
    let mut missing_env = Vec::new();
    for name in &plugin.env {
        match std::env::var_os(name) {
            Some(value) => environment.push((name.into(), value)),
            None => missing_env.extend(VariableName::try_from(name.clone())),
        }
    }
    match missing_env.is_empty() {
        true => Ok(environment),
        false => Err(Unread {
            missing_env,
            ..DiscoveryReason::Config.into()
        }),
    }
}

/// What `plugin`'s program writes when given `request`. It and everything it
/// started are gone when this returns.
pub(crate) fn ask(
    plugin: &DiscoveryPlugin,
    request: String,
    within: Duration,
    most: usize,
) -> Result<Vec<u8>, Unread> {
    let deadline = Instant::now() + within;
    let environment = environment(plugin)?;
    let (program, arguments) = plugin
        .command
        .split_first()
        .ok_or(DiscoveryReason::NotStarted)?;
    let directory = starting_directory().ok_or(DiscoveryReason::NotStarted)?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .envs(environment)
        .current_dir(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // It may hold a credential, so nobody is shown it.
        .stderr(Stdio::null());
    let mut tree = ProgramTree::start(&mut command).map_err(|_| DiscoveryReason::NotStarted)?;
    let (stdin, stdout) = tree.pipes();

    // Neither thread is joined: a process that escaped the tree can hold a pipe open.
    if let Some(mut stdin) = stdin {
        // A program may answer without reading.
        thread::spawn(move || stdin.write_all(request.as_bytes()));
    }
    let (send, receive) = mpsc::channel();
    if let Some(stdout) = stdout {
        thread::spawn(move || {
            let mut said = Vec::new();
            let read = stdout.take(most as u64 + 1).read_to_end(&mut said);
            let _ = send.send(read.map(|_| said));
        });
    }

    let mut said = None;
    while !tree.first_has_ended() {
        if Instant::now() >= deadline {
            return Err(DiscoveryReason::TimedOut.into());
        }
        if said.is_some() {
            thread::sleep(LOOK);
            continue;
        }
        match receive.recv_timeout(LOOK) {
            Ok(Ok(read)) if read.len() > most => {
                return Err(DiscoveryReason::InvalidAnswer.into());
            }
            Ok(read) => said = Some(read),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(LOOK),
        }
    }
    if !tree.end() {
        return Err(DiscoveryReason::Crashed.into());
    }
    let said = match said {
        Some(said) => said,
        None => receive
            .recv_timeout(DRAIN)
            .map_err(|_| DiscoveryReason::TimedOut)?,
    };
    let said = said.map_err(|_| DiscoveryReason::Crashed)?;
    match said.len() {
        0 => Err(DiscoveryReason::Crashed.into()),
        length if length > most => Err(DiscoveryReason::InvalidAnswer.into()),
        _ => Ok(said),
    }
}
