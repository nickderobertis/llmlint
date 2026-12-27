//! The [`LinkResolver`] that asks `onevcs link`, one process for a whole answer.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::discovery::ProgramTree;
use crate::history::documents::Url;
use crate::history::links::{LinkRequest, LinkResolver, LinksUnavailable};
use crate::history::MIN_ONEVCS;

/// How long one answer waits for its links.
const TIMEOUT: Duration = Duration::from_secs(5);

/// How often an onevcs that has not ended is looked at.
const LOOK: Duration = Duration::from_millis(2);

/// The version of what `onevcs link` reads and prints.
const WIRE_VERSION: u64 = 1;

/// Asks the `onevcs` on `PATH`, or another.
#[derive(Debug, Clone)]
pub struct Onevcs {
    bin: PathBuf,
}

impl Default for Onevcs {
    fn default() -> Self {
        Onevcs::at("onevcs")
    }
}

#[derive(Deserialize)]
struct Answers {
    schema_version: u64,
    answers: Vec<Answer>,
}

#[derive(Deserialize)]
struct Answer {
    url: Option<Url>,
}

impl Onevcs {
    pub fn at(bin: impl Into<PathBuf>) -> Self {
        Onevcs { bin: bin.into() }
    }

    /// One address, or none, for each of `requests`.
    fn ask(&self, requests: Vec<Value>) -> std::result::Result<Vec<Option<Url>>, String> {
        let count = requests.len();
        let asked = json!({"schema_version": WIRE_VERSION, "requests": requests}).to_string();
        let started = Instant::now();
        let mut command = Command::new(&self.bin);
        command
            .arg("link")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut tree = ProgramTree::start(&mut command).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "onevcs is not on PATH".to_string(),
            _ => format!("onevcs could not be started ({e})"),
        })?;
        let (stdin, stdout) = tree.pipes();
        let mut stdin = stdin.ok_or("onevcs took no input")?;
        let mut stdout = stdout.ok_or("onevcs gave no output")?;
        // Neither thread is joined: a process that escaped the tree can hold a pipe
        // open past the time an answer waits.
        thread::spawn(move || stdin.write_all(asked.as_bytes()));
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut said = Vec::new();
            let _ = stdout.read_to_end(&mut said);
            let _ = send.send(said);
        });
        let late = || format!("onevcs did not answer within {} seconds", TIMEOUT.as_secs());
        while !tree.first_has_ended() {
            if started.elapsed() >= TIMEOUT {
                return Err(late());
            }
            thread::sleep(LOOK);
        }
        if !tree.end() {
            return Err("this onevcs could not answer `onevcs link`".to_string());
        }
        let left = TIMEOUT.saturating_sub(started.elapsed());
        let said = receive.recv_timeout(left).map_err(|_| late())?;
        let answers: Answers = serde_json::from_slice(&said)
            .ok()
            .filter(|a: &Answers| a.schema_version == WIRE_VERSION && a.answers.len() == count)
            .ok_or("this onevcs answered `onevcs link` with something else")?;
        Ok(answers.answers.into_iter().map(|a| a.url).collect())
    }
}

impl LinkResolver for Onevcs {
    fn resolve(
        &self,
        requests: &[LinkRequest],
    ) -> std::result::Result<Vec<Option<Url>>, LinksUnavailable> {
        self.ask(requests.iter().map(wire).collect())
            .map_err(|why| {
                LinksUnavailable(format!("{why}; links need onevcs {MIN_ONEVCS} or later"))
            })
    }
}

fn wire(request: &LinkRequest) -> Value {
    match request {
        LinkRequest::File {
            repository,
            revision,
            path,
            line,
        } => {
            let mut file = json!({
                "kind": "file", "repository": repository, "revision": revision, "path": path,
            });
            if let Some(line) = line {
                file["lines"] = json!([line, line]);
            }
            file
        }
        LinkRequest::Commit { repository, commit } => {
            json!({"kind": "commit", "repository": repository, "commit": commit})
        }
        LinkRequest::Compare {
            repository,
            base,
            head,
        } => json!({"kind": "compare", "repository": repository, "base": base, "head": head}),
    }
}
