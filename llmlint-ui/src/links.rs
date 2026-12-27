//! An answer's links, which its rows never wait for: every address one answer needs is
//! asked for in one batch, the answer takes what is there after [`PATIENCE`], and the
//! batch goes on and is kept for the next ask.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use llmlint::history::documents::Url;
use llmlint::history::links::{LinkRequest, LinkResolver, LinksUnavailable};
use llmlint::history::MIN_ONEVCS;
use llmlint::io::onevcs::Onevcs;
use serde::Serialize;

use crate::process;

/// How long an answer waits for its links.
const PATIENCE: Duration = Duration::from_millis(100);

/// How long a batch may take in all.
const BATCH: Duration = Duration::from_secs(5);

/// How long links stay unavailable once they were found to be.
const REST: Duration = Duration::from_secs(60);

/// The addresses kept. Past it all are let go, to be asked for again.
const MOST_KEPT: usize = 100_000;

/// The variable naming the onevcs to ask.
pub(crate) const VARIABLE: &str = "LLMLINT_UI_ONEVCS";

/// Whether an answer's links are all there: its `Llmlint-Links` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    Ready,
    /// They are being made; ask again.
    Pending,
    Unavailable,
}

impl LinkState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            LinkState::Ready => "ready",
            LinkState::Pending => "pending",
            LinkState::Unavailable => "unavailable",
        }
    }
}

/// Whether links can be made, and what would make them where not: `GET /links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Links {
    pub state: LinkState,
    /// Why not, as a sentence for a person.
    pub reason: Option<String>,
    /// The onevcs found.
    pub found: Option<String>,
    /// The onevcs needed.
    pub needs: Option<String>,
}

/// What a resolver says of the program behind it, once it gave nothing.
pub(crate) trait Program: LinkResolver + Send + Sync {
    /// The version found and the one needed.
    fn versions(&self) -> (Option<String>, Option<String>);
}

/// A resolver of the caller's own, with no program to tell about.
pub(crate) struct Given<R>(pub R);

impl<R: LinkResolver> LinkResolver for Given<R> {
    fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
        self.0.resolve(requests)
    }
}

impl<R: LinkResolver + Send + Sync> Program for Given<R> {
    fn versions(&self) -> (Option<String>, Option<String>) {
        (None, None)
    }
}

/// The installed onevcs, looked for again by each batch: the one given, else the one
/// [`VARIABLE`] names, else the one beside this program, else the one on `PATH`.
pub(crate) struct Installed {
    pub given: Option<PathBuf>,
}

impl Installed {
    /// The one somebody named.
    fn named(&self) -> Option<PathBuf> {
        let given = self.given.clone();
        given.or_else(|| process::variable(VARIABLE).map(PathBuf::from))
    }

    fn program(&self) -> PathBuf {
        let name = format!("onevcs{}", std::env::consts::EXE_SUFFIX);
        self.named()
            .or_else(|| {
                let beside = std::env::current_exe().ok()?.with_file_name(name);
                beside.is_file().then_some(beside)
            })
            .unwrap_or_else(|| PathBuf::from("onevcs"))
    }
}

impl LinkResolver for Installed {
    fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
        if let Some(named) = self.named().filter(|named| !named.is_file()) {
            let why = format!("there is no onevcs at {}", named.display());
            return Err(LinksUnavailable(why));
        }
        Onevcs::at(self.program()).resolve(requests).map_err(|why| {
            // The version is told apart from the reason here.
            let needed = format!("; links need onevcs {MIN_ONEVCS} or later");
            LinksUnavailable(why.0.trim_end_matches(&needed).to_string())
        })
    }
}

impl Program for Installed {
    fn versions(&self) -> (Option<String>, Option<String>) {
        (version(&self.program()), Some(MIN_ONEVCS.to_string()))
    }
}

/// What `program --version` ends with.
fn version(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version").stdin(Stdio::null());
    let said = process::run(&mut command, Duration::from_secs(2)).ok()?;
    let text = String::from_utf8(said.output).ok()?;
    let version = text.split_whitespace().next_back()?;
    (said.succeeded && version.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| version.to_string())
}

/// Every address made so far, and the batches making more.
pub(crate) struct LinkMaker {
    program: Box<dyn Program>,
    held: Mutex<Held>,
    changed: Condvar,
}

#[derive(Default)]
struct Held {
    known: HashMap<LinkRequest, Option<Url>>,
    /// When the batch making each address began.
    asked: HashMap<LinkRequest, Instant>,
    /// What waits for the first batch, so that a program that makes no links is found
    /// out by one start however many answers want some.
    waiting: HashSet<LinkRequest>,
    /// The batches being made.
    running: usize,
    /// Whether any batch was ever answered.
    answered: bool,
    failed: Option<Failed>,
}

struct Failed {
    at: Instant,
    reason: String,
    versions: (Option<String>, Option<String>),
}

impl Held {
    /// Why links are unavailable now.
    fn failure(&self) -> Option<&Failed> {
        self.failed.as_ref().filter(|why| why.at.elapsed() < REST)
    }

    fn missing<'a>(&'a self, wanted: &'a [LinkRequest]) -> impl Iterator<Item = &'a LinkRequest> {
        wanted.iter().filter(|one| !self.known.contains_key(one))
    }
}

impl LinkMaker {
    pub fn new(program: Box<dyn Program>) -> Arc<Self> {
        Arc::new(LinkMaker {
            program,
            held: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask for `wanted` in one batch of its own.
    fn begin(self: &Arc<Self>, held: &mut Held, wanted: Vec<LinkRequest>) {
        let now = Instant::now();
        held.running += 1;
        held.asked
            .extend(wanted.iter().map(|one| (one.clone(), now)));
        let maker = Arc::clone(self);
        thread::spawn(move || {
            let made = maker.program.resolve(&wanted);
            let made = match made {
                Ok(urls) if urls.len() == wanted.len() => Ok(urls),
                Ok(urls) => Err(format!(
                    "{} addresses were asked for and {} came back",
                    wanted.len(),
                    urls.len()
                )),
                Err(LinksUnavailable(why)) => Err(why),
            };
            // Asked before anybody is told, so that they are told all of it at once.
            let made = made.map_err(|reason| (reason, maker.program.versions()));
            let mut held = maker.held();
            held.running = held.running.saturating_sub(1);
            for one in &wanted {
                held.asked.remove(one);
            }
            match made {
                Ok(urls) => {
                    if held.known.len() + urls.len() > MOST_KEPT {
                        held.known.clear();
                    }
                    held.known.extend(wanted.into_iter().zip(urls));
                    held.answered = true;
                    held.failed = None;
                    let waiting = std::mem::take(&mut held.waiting);
                    let left = waiting
                        .into_iter()
                        .filter(|one| !held.known.contains_key(one));
                    let left: Vec<LinkRequest> = left.collect();
                    if !left.is_empty() {
                        maker.begin(&mut held, left);
                    }
                }
                Err((reason, versions)) => {
                    held.waiting.clear();
                    held.failed = Some(Failed {
                        at: Instant::now(),
                        reason,
                        versions,
                    });
                }
            }
            maker.changed.notify_all();
        });
    }

    /// The address of each of `wanted` that is there by the time an answer goes out.
    fn take(self: &Arc<Self>, wanted: &[LinkRequest]) -> (Vec<Option<Url>>, LinkState) {
        let until = Instant::now() + PATIENCE;
        let mut held = self.held();
        self.give_up_on_late(&mut held);
        if held.failure().is_none() {
            let new: Vec<LinkRequest> = held
                .missing(wanted)
                .filter(|one| !held.asked.contains_key(one))
                .cloned()
                .collect();
            match held.answered || held.running == 0 {
                _ if new.is_empty() => {}
                true => self.begin(&mut held, new),
                false => held.waiting.extend(new),
            }
        }
        let state = loop {
            if held.missing(wanted).next().is_none() {
                break LinkState::Ready;
            }
            if held.failure().is_some() {
                break LinkState::Unavailable;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break LinkState::Pending;
            }
            let woken = self.changed.wait_timeout(held, left);
            held = woken.unwrap_or_else(PoisonError::into_inner).0;
        };
        let urls = wanted.iter().map(|one| held.known.get(one).cloned()?);
        (urls.collect(), state)
    }

    /// A resolver that never came back is one that cannot make links.
    fn give_up_on_late(&self, held: &mut Held) {
        // Its own limit ends onevcs first, whose reason is the better one.
        let late = |at: &Instant| at.elapsed() > BATCH + Duration::from_secs(3);
        if held.asked.values().any(late) {
            held.asked.retain(|_, at| !late(at));
            held.running = 0;
            held.waiting.clear();
            held.failed = Some(Failed {
                at: Instant::now(),
                reason: format!("no links were made within {} seconds", BATCH.as_secs()),
                versions: (None, None),
            });
        }
    }

    /// Whether links can be made, found out now where no answer has yet.
    pub fn standing(self: &Arc<Self>) -> Links {
        let until = Instant::now() + BATCH;
        let mut held = self.held();
        self.give_up_on_late(&mut held);
        if held.failure().is_none() && !held.answered && held.running == 0 {
            self.begin(&mut held, Vec::new());
        }
        while held.failure().is_none() && !held.answered {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let woken = self.changed.wait_timeout(held, left);
            held = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        match held.failure() {
            Some(why) => Links {
                state: LinkState::Unavailable,
                reason: Some(why.reason.clone()),
                found: why.versions.0.clone(),
                needs: why.versions.1.clone(),
            },
            None => Links {
                state: match held.answered {
                    true => LinkState::Ready,
                    false => LinkState::Pending,
                },
                reason: None,
                found: None,
                needs: None,
            },
        }
    }
}

/// One answer's part in it: the resolver llmlint is given, and how its links stood.
pub(crate) struct Asking {
    pub maker: Arc<LinkMaker>,
    pub state: Arc<Mutex<LinkState>>,
}

impl LinkResolver for Asking {
    fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
        let (urls, state) = self.maker.take(requests);
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
        Ok(urls)
    }
}
