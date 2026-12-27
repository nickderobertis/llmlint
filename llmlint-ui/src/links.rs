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
use serde::ser::SerializeStruct;
use serde::Serialize;

use crate::process;

/// How long an answer waits for its links.
const PATIENCE: Duration = Duration::from_millis(100);

/// How long a batch may take in all.
const BATCH: Duration = Duration::from_secs(5);

/// What is kept, and for how long.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// How long links stay unavailable once they were found to be.
    rest: Duration,
    /// The addresses kept. Past it all are let go, to be asked for again.
    kept: usize,
}

const LIMITS: Limits = Limits {
    rest: Duration::from_secs(60),
    kept: 100_000,
};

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Links {
    Ready,
    /// No answer has had any yet, and the first are being made.
    Pending,
    Unavailable {
        /// Why, as a sentence for a person.
        reason: String,
        versions: Versions,
    },
}

/// The version of the program behind the links, where there is one to tell about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions {
    /// The onevcs found.
    pub found: Option<String>,
    /// The onevcs needed.
    pub needs: Option<String>,
}

impl Links {
    pub fn state(&self) -> LinkState {
        match self {
            Links::Ready => LinkState::Ready,
            Links::Pending => LinkState::Pending,
            Links::Unavailable { .. } => LinkState::Unavailable,
        }
    }
}

/// `{state, reason, found, needs}`, every member always there.
impl Serialize for Links {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (reason, versions) = match self {
            Links::Unavailable { reason, versions } => (Some(reason), versions.clone()),
            _ => (None, Versions::default()),
        };
        let mut links = serializer.serialize_struct("Links", 4)?;
        links.serialize_field("state", &self.state())?;
        links.serialize_field("reason", &reason)?;
        links.serialize_field("found", &versions.found)?;
        links.serialize_field("needs", &versions.needs)?;
        links.end()
    }
}

/// What a resolver says of the program behind it, once it gave nothing.
pub(crate) trait Program: LinkResolver + Send + Sync {
    fn versions(&self) -> Versions;
}

/// A resolver of the caller's own, with no program to tell about.
pub(crate) struct Given<R>(pub R);

impl<R: LinkResolver> LinkResolver for Given<R> {
    fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
        self.0.resolve(requests)
    }
}

impl<R: LinkResolver + Send + Sync> Program for Given<R> {
    fn versions(&self) -> Versions {
        Versions::default()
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
    fn versions(&self) -> Versions {
        Versions {
            found: version(&self.program()),
            needs: Some(MIN_ONEVCS.to_string()),
        }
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
    limits: Limits,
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
    /// How long that holds.
    rest: Duration,
}

struct Failed {
    at: Instant,
    reason: String,
    versions: Versions,
}

impl Held {
    /// Why links are unavailable now.
    fn failure(&self) -> Option<&Failed> {
        self.failed
            .as_ref()
            .filter(|why| why.at.elapsed() < self.rest)
    }

    fn missing<'a>(&'a self, wanted: &'a [LinkRequest]) -> impl Iterator<Item = &'a LinkRequest> {
        wanted.iter().filter(|one| !self.known.contains_key(one))
    }
}

impl LinkMaker {
    pub fn new(program: Box<dyn Program>) -> Arc<Self> {
        Self::within(program, LIMITS)
    }

    fn within(program: Box<dyn Program>, limits: Limits) -> Arc<Self> {
        Arc::new(LinkMaker {
            program,
            held: Mutex::new(Held {
                rest: limits.rest,
                ..Held::default()
            }),
            changed: Condvar::new(),
            limits,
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
                    if held.known.len() + urls.len() > maker.limits.kept {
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
                versions: Versions::default(),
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
            Some(why) => Links::Unavailable {
                reason: why.reason.clone(),
                versions: why.versions.clone(),
            },
            None if held.answered => Links::Ready,
            None => Links::Pending,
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Makes links but the first `fails` times it is asked.
    struct Recovering {
        fails: usize,
        asked: Arc<AtomicUsize>,
    }

    impl LinkResolver for Recovering {
        fn resolve(&self, requests: &[LinkRequest]) -> Result<Vec<Option<Url>>, LinksUnavailable> {
            match self.asked.fetch_add(1, Ordering::SeqCst) < self.fails {
                true => Err(LinksUnavailable("not yet".to_string())),
                false => Ok(vec![
                    Url::try_from(ADDRESS.to_string()).ok();
                    requests.len()
                ]),
            }
        }
    }

    const ADDRESS: &str = "https://code.example.com/x";

    fn commit(digit: char) -> LinkRequest {
        LinkRequest::Commit {
            repository: "github.com/acme/shop".to_string().try_into().unwrap(),
            commit: digit.to_string().repeat(40).try_into().unwrap(),
        }
    }

    /// A maker over a resolver that fails `fails` times, and how often that was asked.
    fn maker(fails: usize, limits: Limits) -> (Arc<LinkMaker>, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let recovering = Recovering {
            fails,
            asked: Arc::clone(&asked),
        };
        (
            LinkMaker::within(Box::new(Given(recovering)), limits),
            asked,
        )
    }

    fn settled(maker: &Arc<LinkMaker>, wanted: &[LinkRequest]) -> (Vec<Option<Url>>, LinkState) {
        loop {
            let taken = maker.take(wanted);
            if taken.1 != LinkState::Pending {
                return taken;
            }
        }
    }

    #[test]
    fn links_are_tried_again_once_their_rest_is_over_and_not_before() {
        let resting = Limits {
            rest: Duration::from_secs(3600),
            ..LIMITS
        };
        let (maker, asked) = self::maker(1, resting);
        for _ in 0..3 {
            assert_eq!(settled(&maker, &[commit('a')]).1, LinkState::Unavailable);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        let over = Limits {
            rest: Duration::ZERO,
            ..LIMITS
        };
        let (maker, asked) = self::maker(1, over);
        let made = std::iter::repeat_with(|| settled(&maker, &[commit('a')]))
            .find(|(_, state)| *state == LinkState::Ready);
        assert!(made.unwrap().0[0].is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(maker.standing(), Links::Ready);
    }

    #[test]
    fn addresses_let_go_to_make_room_are_made_again() {
        let few = Limits { kept: 2, ..LIMITS };
        let (maker, asked) = self::maker(0, few);
        for wanted in [['a', 'b'], ['c', 'd'], ['a', 'b']] {
            let (urls, state) = settled(&maker, &wanted.map(commit));
            assert_eq!(state, LinkState::Ready);
            assert!(urls.iter().all(Option::is_some));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 3, "the first two were let go");
        settled(&maker, &['a', 'b'].map(commit));
        assert_eq!(
            asked.load(Ordering::SeqCst),
            3,
            "what is kept is not asked for"
        );
    }
}
