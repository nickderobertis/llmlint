//! Where this machine's suite runs are kept, and the only code that knows how:
//!
//! ```text
//! lint/                     llmlint's own history of the lint runs
//! discovery/                what discovery plugins gave, kept by llmlint's module
//! suites/form.json          the layout's number, and the llmlint-test that reads it
//! suites/lock               held by whoever writes
//! suites/latest             the last moment a suite run was stamped with
//! suites/partial/           files being written, each moved into place whole
//! suites/running/ID.json    a suite run not finished yet, held by whoever runs it
//! suites/records/ID.json.gz one suite run whole
//! suites/index/ID.json      a summary of it, derived from the record
//! suites/removing/ID.json.gz a record whose suite run is being removed
//! ```
//!
//! A suite run exists while its record is in `records/`, so one move puts it into
//! every answer and another takes it out. Suite runs share no file, so each one's
//! disk is its own. Change the layout so that an older llmlint-test would misread
//! it, and [`FORM`] goes up.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::clock;
use super::origin::{Home, Recorded, Summary};
use super::private_files::{
    files_in, pack, private_directory, private_options, remove, tree_size, unpack,
};
use super::query::{PruneSuites, RepositorySelector, SessionId};
use crate::documents::{
    patterned, Directory, DiscoveredBy, PruneMode, RepositoryId, RunId, Source, SuiteId, Timestamp,
    ToolVersion, Url,
};
use crate::error::{Error, IoAction, Result};
use crate::names::{CaseName, RuleName};

/// How far back a clock may step (a host correcting it does) and suite runs still be
/// stamped in the order they began.
const CLOCK_STEP: Duration = Duration::from_secs(5);

/// The number of the layout this llmlint-test reads and writes.
const FORM: u64 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Form {
    form: u64,
    /// The llmlint-test that wrote it, which can therefore read it.
    llmlint_test: ToolVersion,
}

/// One suite run as its file holds it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub recorded: Recorded,
    /// Every rule in force in the real checkout.
    pub checkout: Vec<CheckoutRule>,
    /// The sessions each case's lint run was judged in, and their records.
    pub sessions: BTreeMap<CaseName, Vec<SessionId>>,
    /// The disk its lint runs alone took when they were recorded, by which the
    /// disk all of them take is shared out.
    pub lint_bytes: u64,
}

/// A rule as `llmlint rules --all` gave it in the real checkout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CheckoutRule {
    pub id: crate::documents::RuleId,
    pub name: RuleName,
    pub source: Source,
    pub line: Option<u64>,
    #[serde(default)]
    pub url: Option<Url>,
    #[serde(default)]
    pub overrides: Vec<RuleOverride>,
}

patterned!(
    /// The name of a rule's field, as a config spells it.
    FieldName,
    r"^[a-z]+(?:_[a-z]+)*$"
);

/// One field a config changed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RuleOverride {
    pub field: FieldName,
    pub source: Source,
    pub line: Option<u64>,
    #[serde(default)]
    pub url: Option<Url>,
}

/// A record's entry in the index.
#[derive(Debug, Serialize, Deserialize)]
struct Indexed {
    summary: Summary,
    lint_runs: u64,
    lint_bytes: u64,
    /// The record's size, by which one that changed since is known.
    record_bytes: u64,
}

/// What is known of a suite run while it runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Started {
    pub id: SuiteId,
    pub started: Timestamp,
    pub repository: Option<RepositoryId>,
    pub directory: Option<Directory>,
}

/// A suite run being recorded. As long as the file is held, by this process or an
/// llmlint it started, nothing takes the suite run for one that was killed.
#[derive(Debug)]
pub(crate) struct Running {
    pub facts: Started,
    path: PathBuf,
    held: File,
}

impl Running {
    /// What an llmlint gets for its stdin: nothing to read, and a share of the hold
    /// on the suite run, since one can outlive a killed llmlint-test and still
    /// record its lint run.
    pub fn stdin(&self) -> std::process::Stdio {
        // Windows would refuse to read a held file through another process.
        #[cfg(unix)]
        if let Ok(shared) = self.held.try_clone() {
            return shared.into();
        }
        std::process::Stdio::null()
    }
}

/// llmlint's own history of the lint runs, as removing them needs it.
pub(crate) trait LintRuns {
    /// Every lint run of suite run `suite`, by its label.
    fn of_suite(&self, suite: &SuiteId) -> Result<BTreeSet<RunId>>;

    /// Remove `runs`, or count them: how many were there, and their bytes.
    fn remove(&self, runs: &BTreeSet<RunId>, mode: PruneMode) -> Result<Removed>;
}

/// What was removed, or would be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Removed {
    pub runs: u64,
    pub bytes: u64,
}

/// A suite run with files on disk, listed or not.
struct Present {
    repository: Option<RepositoryId>,
    started: Option<Timestamp>,
    own_bytes: u64,
    lint_weight: u64,
}

/// The disk suite runs take.
pub(crate) struct Sizes {
    pub total: u64,
    pub lint: u64,
    pub suites: u64,
    pub oldest: Option<Timestamp>,
    pub newest: Option<Timestamp>,
    /// Each repository's suite runs, and its share of `total`.
    pub repositories: BTreeMap<Option<RepositoryId>, (u64, u64)>,
}

/// One history directory.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    directory: PathBuf,
}

/// An id that is also a safe file name, so that none asked for leads out of the
/// store.
fn is_file_name(id: &SuiteId) -> bool {
    let text = id.as_str();
    !text.starts_with('.')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn id_of(name: &str, suffix: &str) -> Option<SuiteId> {
    let id = SuiteId::try_from(name.strip_suffix(suffix)?.to_string()).ok()?;
    is_file_name(&id).then_some(id)
}

const RECORD: &str = ".json.gz";
const PLAIN: &str = ".json";

impl Store {
    /// The history in `directory`, which need not exist yet. Refused, and left as it
    /// is, when a newer llmlint-test keeps it in a layout this one cannot read.
    pub fn open(directory: PathBuf) -> Result<Store> {
        let store = Store { directory };
        store.check_form()?;
        Ok(store)
    }

    fn check_form(&self) -> Result<()> {
        let path = self.at("form.json");
        let refused = |reason: String| Error::File {
            path: path.clone(),
            reason,
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(())
            }
            Err(e) => return Err(Error::io(IoAction::Read, &path, e)),
        };
        let form: Form = serde_json::from_str(&text).map_err(|e| {
            refused(format!(
                "it does not say which llmlint-test wrote the history beside it ({e}); restore \
                 it, or choose another `history.dir`"
            ))
        })?;
        if form.form > FORM {
            return Err(refused(format!(
                "the history beside it is kept in a form llmlint-test {} and later read, and \
                 this is llmlint-test {}; upgrade llmlint-test, or choose another `history.dir`",
                form.llmlint_test.as_str(),
                crate::VERSION
            )));
        }
        Ok(())
    }

    /// The history directory.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// llmlint's own history of the lint runs.
    pub fn lint_directory(&self) -> PathBuf {
        self.directory.join("lint")
    }

    /// What discovery plugins gave, which is no suite run of this machine.
    pub fn discovery_directory(&self) -> PathBuf {
        self.directory.join("discovery")
    }

    /// Whether suite run `id` has a record here, a damaged one or one being removed too.
    pub fn holds(&self, id: &SuiteId) -> bool {
        let there = |directory| self.file(directory, id, RECORD).is_file();
        is_file_name(id) && (there("records") || there("removing"))
    }

    fn at(&self, name: &str) -> PathBuf {
        self.directory.join("suites").join(name)
    }

    fn file(&self, directory: &str, id: &SuiteId, suffix: &str) -> PathBuf {
        self.at(directory).join(format!("{}{suffix}", id.as_str()))
    }

    fn ids(&self, directory: &str, suffix: &str) -> Result<BTreeMap<SuiteId, u64>> {
        Ok(files_in(&self.at(directory))?
            .into_iter()
            .filter_map(|(name, size)| Some((id_of(&name, suffix)?, size)))
            .collect())
    }

    /// Make the store ready to write, and hold it against every other writer until
    /// the file returned is dropped.
    fn prepare(&self) -> Result<File> {
        private_directory(&self.at(""))?;
        let path = self.at("lock");
        let lock = private_options()
            .create(true)
            // Windows refuses to lock a file opened only to append.
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|e| Error::io(IoAction::Write, &path, e))?;
        match lock.lock() {
            Ok(()) => {}
            // A filesystem with no locks still keeps the suite run: each file is moved
            // into place whole. No journey has one, since mounting it needs root;
            // llmlint's own store was shown so with an injected `flock` error.
            Err(e) if e.kind() == ErrorKind::Unsupported => {}
            Err(e) => return Err(Error::io(IoAction::Write, &path, e)),
        }
        // Another llmlint-test may have moved the store on before it was held.
        self.check_form()?;
        for name in ["partial", "running", "records", "index", "removing"] {
            private_directory(&self.at(name))?;
        }
        if !self.at("form.json").exists() {
            let form = Form {
                form: FORM,
                llmlint_test: super::own_version(),
            };
            self.write(&self.at("form.json"), &json(&self.at("form.json"), &form)?)?;
        }
        Ok(lock)
    }

    /// Write a file whole: under a name of its own first, then moved into place.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let failed = |e| Error::io(IoAction::Write, path, e);
        let mut partial = path.file_name().unwrap_or_default().to_os_string();
        partial.push(format!(".{}", std::process::id()));
        let partial = self.at("partial").join(partial);
        let mut file = private_options()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&partial)
            .map_err(failed)?;
        file.write_all(bytes).map_err(failed)?;
        drop(file);
        fs::rename(&partial, path).map_err(|e| {
            // Nobody else may write here for long, to clear it away.
            let _ = fs::remove_file(&partial);
            failed(e)
        })
    }

    /// Say that a suite run began at `at`, before its first lint run.
    pub fn begin(
        &self,
        at: SystemTime,
        repository: Option<RepositoryId>,
        directory: Option<Directory>,
    ) -> Result<Running> {
        let _lock = self.prepare()?;
        let at = self.stamp(at)?;
        self.hold(Started {
            id: clock::new_id(at)?,
            started: clock::timestamp(at),
            repository,
            directory,
        })
    }

    /// Say that the suite run `facts` describe has begun, which was run elsewhere.
    pub fn begin_as(&self, facts: Started) -> Result<Running> {
        if !is_file_name(&facts.id) {
            return Err(Error::Usage(format!(
                "a suite run cannot be kept under the id {:?}: only letters, digits, `-`, `_` and \
                 `.`, not first, can name its files",
                facts.id.as_str()
            )));
        }
        let _lock = self.prepare()?;
        self.hold(facts)
    }

    /// The moment to give a suite run that began at `at`: just after the last one
    /// stamped where the clock stepped back since, so that a limit never takes the
    /// newest for an older one.
    fn stamp(&self, at: SystemTime) -> Result<SystemTime> {
        let path = self.at("latest");
        let last = fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.parse().ok())
            .and_then(|nanos| SystemTime::UNIX_EPOCH.checked_add(Duration::from_nanos(nanos)));
        let at = match last {
            Some(last) if last.duration_since(at).is_ok_and(|by| by < CLOCK_STEP) => {
                last + Duration::from_micros(1)
            }
            _ => at,
        };
        let since = at
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        self.write(&path, since.as_nanos().to_string().as_bytes())?;
        Ok(at)
    }

    fn hold(&self, facts: Started) -> Result<Running> {
        let path = self.file("running", &facts.id, PLAIN);
        let failed = |e| Error::io(IoAction::Write, &path, e);
        let mut held = private_options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(failed)?;
        match held.lock() {
            Err(e) if e.kind() != ErrorKind::Unsupported => return Err(failed(e)),
            _ => {}
        }
        held.write_all(&json(&path, &facts)?).map_err(failed)?;
        Ok(Running { facts, path, held })
    }

    /// Stop holding a suite run, which is kept by now or recorded no lint run.
    pub fn forget(&self, running: Running) -> Result<()> {
        let Running { path, held, .. } = running;
        // Windows removes no file that is open.
        drop(held);
        remove(&path)
    }

    /// Keep a finished suite run.
    pub fn finish(&self, running: Running, record: &Record) -> Result<()> {
        let _lock = self.prepare()?;
        let id = &running.facts.id;
        let path = self.file("records", id, RECORD);
        let packed =
            pack(&json(&path, record)?).map_err(|e| Error::io(IoAction::Write, &path, e))?;
        self.write_index(id, &indexed(record, packed.len() as u64))?;
        self.write(&path, &packed)?;
        self.forget(running)
    }

    fn write_index(&self, id: &SuiteId, indexed: &Indexed) -> Result<()> {
        let path = self.file("index", id, PLAIN);
        self.write(&path, &json(&path, indexed)?)
    }

    /// One suite run whole; `None` where none of that id is kept.
    pub fn record(&self, id: &SuiteId) -> Result<Option<Record>> {
        let path = self.file("records", id, RECORD);
        if !is_file_name(id) || !path.is_file() {
            return Ok(None);
        }
        match read_record(&path, id) {
            Some(record) => Ok(Some(record)),
            None if !path.exists() => Ok(None),
            None => Err(Error::File {
                path,
                reason: format!(
                    "the record of suite run {0} is damaged; restore it, or remove it with \
                     `llmlint-test history prune --suite {0} --yes`",
                    id.as_str()
                ),
            }),
        }
    }

    /// Every suite run kept, by its index entry where that is whole.
    fn entries(&self) -> Result<Vec<Indexed>> {
        let mut entries = Vec::new();
        for (id, record_bytes) in self.ids("records", RECORD)? {
            let known = fs::read(self.file("index", &id, PLAIN))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Indexed>(&bytes).ok())
                .filter(|entry| entry.record_bytes == record_bytes && entry.summary.is_of(&id));
            if let Some(entry) = known {
                entries.push(entry);
                continue;
            }
            // A damaged record is named by whatever asks for it by id, and a list
            // goes on without it.
            let Some(record) = read_record(&self.file("records", &id, RECORD), &id) else {
                continue;
            };
            let entry = indexed(&record, record_bytes);
            // A reader may not be allowed to write, and its answer does not need it.
            let _ =
                private_directory(&self.at("index")).and_then(|()| self.write_index(&id, &entry));
            entries.push(entry);
        }
        let place = |entry: &Indexed| {
            let row = &entry.summary.row;
            (row.started.clone(), row.id.clone())
        };
        entries.sort_by_cached_key(|entry| std::cmp::Reverse(place(entry)));
        Ok(entries)
    }

    /// Every suite run kept, newest first.
    pub fn summaries(&self) -> Result<Vec<Summary>> {
        Ok(self.entries()?.into_iter().map(|e| e.summary).collect())
    }

    /// The suite runs that began and were never recorded, each with what its file
    /// says, and whether whoever ran it is gone.
    fn unfinished(&self) -> Result<Vec<Unfinished>> {
        let mut unfinished = Vec::new();
        for (id, bytes) in self.ids("running", PLAIN)? {
            let path = self.file("running", &id, PLAIN);
            let Ok(mut file) = private_options().read(true).write(true).open(&path) else {
                continue;
            };
            let holder = match file.try_lock() {
                Ok(()) => Holder::Gone,
                // With no locks, nothing says that it ended.
                Err(TryLockError::WouldBlock | TryLockError::Error(_)) => Holder::Running,
            };
            let mut text = Vec::new();
            // Windows reads no file another holds, so there a running one says nothing.
            let facts = match file.read_to_end(&mut text) {
                Ok(_) => serde_json::from_slice::<Started>(&text).ok(),
                Err(_) => None,
            };
            unfinished.push(Unfinished {
                id,
                facts,
                bytes,
                holder,
            });
        }
        Ok(unfinished)
    }

    /// Remove the suite runs `suites` names, of `repository` alone where one is
    /// given, never `spared`; and finish whatever removal was stopped before. Or
    /// count all that.
    pub fn prune(
        &self,
        suites: &PruneSuites,
        repository: Option<&RepositorySelector>,
        spared: Option<&SuiteId>,
        lint: &dyn LintRuns,
        mode: PruneMode,
    ) -> Result<(u64, Removed)> {
        if !self.at("").exists() {
            // Nothing kept is nothing to remove, and nothing to create.
            return Ok((0, Removed::default()));
        }
        let _lock = match mode {
            PruneMode::Applied => Some(self.prepare()?),
            PruneMode::Counted => None,
        };
        let entries = self.entries()?;
        let started: Vec<(Home, &Timestamp)> = entries
            .iter()
            .map(|e| (Home::of(&e.summary.row), &e.summary.row.started))
            .collect();
        let covers = |id: &SuiteId, home: &Home, at: &Timestamp, newer: usize| {
            spared != Some(id)
                && match suites {
                    PruneSuites::Before(moment) => at < moment.start(),
                    PruneSuites::Suite(ids) => ids.contains(id),
                    // One that was killed counts toward no limit.
                    PruneSuites::Keep(count) => {
                        newer >= *count
                            || started
                                .iter()
                                .filter(|(other, began)| other == home && *began > at)
                                .count()
                                >= *count
                    }
                }
        };
        let selected = |repo: Option<&RepositoryId>, directory: Option<&Directory>| {
            repository.is_none_or(|asked| asked.selects(repo, directory))
        };

        let mut chosen: Vec<SuiteId> = Vec::new();
        let mut seen: BTreeMap<Home, usize> = BTreeMap::new();
        for entry in &entries {
            let row = &entry.summary.row;
            let home = Home::of(row);
            let newer = seen.entry(home.clone()).or_default();
            if selected(row.repository.as_ref(), row.directory.as_ref())
                && covers(&row.id, &home, &row.started, *newer)
            {
                chosen.push(row.id.clone());
            }
            *newer += 1;
        }
        // A damaged record is in no list, so only its id can name it.
        if let (PruneSuites::Suite(ids), None) = (suites, repository) {
            let kept = self.ids("records", RECORD)?;
            chosen.extend(ids.iter().filter(|id| kept.contains_key(*id)).cloned());
            chosen.sort();
            chosen.dedup();
        }
        let recorded: BTreeSet<SuiteId> = self
            .ids("records", RECORD)?
            .into_keys()
            .chain(self.ids("removing", RECORD)?.into_keys())
            .collect();
        let mut killed: Vec<Unfinished> = Vec::new();
        for one in self.unfinished()? {
            if one.holder == Holder::Running || recorded.contains(&one.id) {
                continue;
            }
            let covered = match &one.facts {
                Some(facts) => {
                    let home = Home::at(
                        facts.repository.as_ref(),
                        facts.directory.as_ref(),
                        &DiscoveredBy::Local,
                    );
                    selected(facts.repository.as_ref(), facts.directory.as_ref())
                        && covers(&one.id, &home, &facts.started, 0)
                }
                // It was stopped before it could say anything, so before any lint run.
                None => true,
            };
            if covered {
                killed.push(one);
            }
        }

        let marked: Vec<SuiteId> = match mode {
            PruneMode::Applied => {
                for id in &chosen {
                    self.mark(id)?;
                }
                self.ids("removing", RECORD)?.into_keys().collect()
            }
            PruneMode::Counted => chosen
                .iter()
                .cloned()
                .chain(self.ids("removing", RECORD)?.into_keys())
                .collect(),
        };
        let mut runs: BTreeSet<RunId> = BTreeSet::new();
        for id in &marked {
            let record = [
                self.file("removing", id, RECORD),
                self.file("records", id, RECORD),
            ]
            .iter()
            .find_map(|path| read_record(path, id));
            match record {
                Some(record) => {
                    let cases = record.recorded.suite.cases;
                    // An llmlint that failed may have kept a run its case does not name.
                    if cases.iter().any(|case| case.lint_run.is_none()) {
                        runs.extend(lint.of_suite(id)?);
                    }
                    runs.extend(cases.into_iter().filter_map(|case| case.lint_run));
                }
                None => runs.extend(lint.of_suite(id)?),
            }
        }
        for one in &killed {
            runs.extend(lint.of_suite(&one.id)?);
        }
        let mut removed = lint.remove(&runs, mode)?;
        for id in &marked {
            for (directory, suffix) in [
                // The record last: until it goes, the next prune has its ids.
                ("index", PLAIN),
                ("running", PLAIN),
                ("records", RECORD),
                ("removing", RECORD),
            ] {
                removed.bytes += self.drop_file(directory, id, suffix, mode)?;
            }
        }
        for one in &killed {
            for directory in ["index", "running"] {
                removed.bytes += self.drop_file(directory, &one.id, PLAIN, mode)?;
            }
        }
        // Nobody else is recording, so whatever is still partial was abandoned.
        for (name, size) in files_in(&self.at("partial"))? {
            if mode == PruneMode::Applied {
                remove(&self.at("partial").join(name))?;
            }
            removed.bytes += size;
        }
        Ok(((marked.len() + killed.len()) as u64, removed))
    }

    /// Whether a removal was stopped before it was done.
    pub fn has_unfinished_removal(&self) -> Result<bool> {
        Ok(!self.ids("removing", RECORD)?.is_empty())
    }

    /// Take a suite run out of every answer.
    fn mark(&self, id: &SuiteId) -> Result<()> {
        let from = self.file("records", id, RECORD);
        fs::rename(&from, self.file("removing", id, RECORD))
            .map_err(|e| Error::io(IoAction::Remove, &from, e))
    }

    /// Remove a file, or only weigh it. Returns its size, 0 when it is not there.
    fn drop_file(
        &self,
        directory: &str,
        id: &SuiteId,
        suffix: &str,
        mode: PruneMode,
    ) -> Result<u64> {
        let path = self.file(directory, id, suffix);
        let Ok(found) = fs::metadata(&path) else {
            return Ok(0);
        };
        if mode == PruneMode::Applied {
            remove(&path)?;
        }
        Ok(found.len())
    }

    /// Every suite run with files here, those in no answer included.
    fn present(&self) -> Result<Vec<Present>> {
        let size = |directory: &str, id: &SuiteId, suffix: &str| {
            fs::metadata(self.file(directory, id, suffix)).map_or(0, |found| found.len())
        };
        let weight = |runs: u64, bytes: u64| if runs == 0 { 0 } else { bytes.max(1) };
        let mut present = Vec::new();
        let mut counted: BTreeSet<SuiteId> = BTreeSet::new();
        for entry in self.entries()? {
            let row = entry.summary.row;
            present.push(Present {
                own_bytes: entry.record_bytes + size("index", &row.id, PLAIN),
                lint_weight: weight(entry.lint_runs, entry.lint_bytes),
                repository: row.repository,
                started: Some(row.started),
            });
            counted.insert(row.id);
        }
        for directory in ["records", "removing"] {
            for (id, bytes) in self.ids(directory, RECORD)? {
                if !counted.insert(id.clone()) {
                    continue;
                }
                let record = read_record(&self.file(directory, &id, RECORD), &id);
                let entry = record.map(|record| indexed(&record, bytes));
                present.push(Present {
                    own_bytes: bytes + size("index", &id, PLAIN),
                    lint_weight: entry
                        .as_ref()
                        .map_or(1, |e| weight(e.lint_runs, e.lint_bytes)),
                    started: entry.as_ref().map(|e| e.summary.row.started.clone()),
                    repository: entry.and_then(|e| e.summary.row.repository),
                });
            }
        }
        for one in self.unfinished()? {
            if counted.insert(one.id) {
                let (repository, started) = one
                    .facts
                    .map(|facts| (facts.repository, facts.started))
                    .unzip();
                present.push(Present {
                    repository: repository.flatten(),
                    started,
                    own_bytes: one.bytes,
                    // How many lint runs it left only llmlint could say.
                    lint_weight: 1,
                });
            }
        }
        Ok(present)
    }

    /// How much disk suite runs take, and whose they are.
    pub fn sizes(&self) -> Result<Sizes> {
        let present = self.present()?;
        let lint = tree_size(&self.lint_directory())?;
        let discovered = tree_size(&self.discovery_directory())?;
        // A refresh can index more between the two.
        let total = tree_size(&self.directory)?.saturating_sub(discovered);
        let own: u64 = present.iter().map(|p| p.own_bytes).sum();
        let weights: Vec<u64> = present.iter().map(|p| p.lint_weight).collect();
        let even = vec![1; present.len()];
        // With no suite run that has lint runs, what is there serves all alike.
        let of_lint = match weights.iter().all(|weight| *weight == 0) {
            true => shares(lint, &even),
            false => shares(lint, &weights),
        };
        let of_rest = shares(total.saturating_sub(own + lint), &even);
        let mut repositories: BTreeMap<Option<RepositoryId>, (u64, u64)> = BTreeMap::new();
        for ((suite, lint), rest) in present.iter().zip(of_lint).zip(of_rest) {
            let (suites, bytes) = repositories.entry(suite.repository.clone()).or_default();
            *suites += 1;
            *bytes += suite.own_bytes + lint + rest;
        }
        let mut started: Vec<&Timestamp> =
            present.iter().filter_map(|p| p.started.as_ref()).collect();
        started.sort();
        Ok(Sizes {
            total,
            lint,
            suites: present.len() as u64,
            oldest: started.first().copied().cloned(),
            newest: started.last().copied().cloned(),
            repositories,
        })
    }
}

/// A suite run that began and has no record.
struct Unfinished {
    id: SuiteId,
    facts: Option<Started>,
    bytes: u64,
    holder: Holder,
}

/// Whoever runs an unfinished suite run: llmlint-test, or an llmlint that outlived it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// It may still record a lint run, so nothing of it is removed.
    Running,
    /// It was killed.
    Gone,
}

/// `total` divided by `weights`, to the byte.
fn shares(total: u64, weights: &[u64]) -> Vec<u64> {
    let sum: u128 = weights.iter().map(|weight| u128::from(*weight)).sum();
    let (mut given, mut before) = (0, 0u128);
    weights
        .iter()
        .map(|weight| {
            before += u128::from(*weight);
            let upto = u64::try_from(u128::from(total) * before / sum.max(1)).unwrap_or(total);
            let share = upto - given;
            given = upto;
            share
        })
        .collect()
}

fn indexed(record: &Record, record_bytes: u64) -> Indexed {
    let cases = &record.recorded.suite.cases;
    Indexed {
        summary: Summary::of(&record.recorded, &record.sessions),
        lint_runs: cases.iter().filter(|c| c.lint_run.is_some()).count() as u64,
        lint_bytes: record.lint_bytes,
        record_bytes,
    }
}

/// Suite run `id`'s record at `path`; `None` where it is gone, or is not that.
fn read_record(path: &Path, id: &SuiteId) -> Option<Record> {
    let record: Record = serde_json::from_slice(&unpack(path)?).ok()?;
    Some(Record {
        recorded: record.recorded.held_to(id)?,
        ..record
    })
}

fn json(path: &Path, value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| Error::io(IoAction::Write, path, e.into()))
}

#[cfg(test)]
mod tests {
    use super::shares;

    #[test]
    fn shares_add_up_to_the_whole() {
        for (total, weights) in [(10, vec![1, 1, 1]), (7, vec![0, 5, 2, 0]), (0, vec![3, 1])] {
            let parts = shares(total, &weights);
            assert_eq!(parts.iter().sum::<u64>(), total, "{weights:?}: {parts:?}");
            for (part, weight) in parts.iter().zip(&weights) {
                assert!(*weight > 0 || *part == 0, "{weights:?}: {parts:?}");
            }
        }
        assert_eq!(shares(100, &[3, 1]), [75, 25]);
        assert!(shares(5, &[]).is_empty());
    }
}
