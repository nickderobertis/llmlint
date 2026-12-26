//! Where this machine's history is kept, and the only code that knows how.
//!
//! An llmlint before this layout lists and deletes the `*.json` directly inside
//! the history directory, so runs live in a directory of their own beside them:
//!
//! ```text
//! store/form.json          the layout's number, and the llmlint that can read it
//! store/lock               held by whoever writes
//! store/latest             the last moment a run was stamped with
//! store/partial/           files being written, each moved into place whole
//! store/runs/ID.json       the record `llmlint history ID` shows
//! store/facts/ID.json.gz   everything else recorded about the run
//! store/texts/SHA256       each distinct rule description and agent framing
//! store/patches/SHA256.gz  each distinct diff
//! store/index/             a summary of every run, derived from the above
//! ```
//!
//! A run exists once its record does, and that is moved into place last. The index
//! is a cache: every read checks it against the records present and reads again any
//! run it lacks. Change the layout so that an older llmlint would misread it, and
//! [`FORM`] goes up.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{build_record, format_timestamp, generate_id};
use crate::domain::config::MaxRuns;
use crate::domain::labels::Labels;
use crate::errors::{io_err, Error, Result};
use crate::history::documents::{
    Counts, Digest, Directory, DiscoveredBy, HistoryRecordId, HistoryRun, Judge, JudgeOutcome,
    LabelKey, LabelValue, Outcome, PatchRetention, PruneMode, Recorded, RepositoryId, RuleId,
    RuleOutcome, RuleSet, RunId, RunRow, SchemaVersion, SessionId, Timestamp, ToolVersion,
    Unavailable, Violation, Votes,
};
use crate::history::identity::sha256;
use crate::history::origin::{count, Declared, Home, Summary};
use crate::history::query::PruneRuns;
use crate::history::recording::{Position, Recording};

/// The number of the layout this llmlint reads and writes.
pub const FORM: u64 = 1;

const STORE: &str = "store";

/// How far back a clock may step (a host correcting it does) and runs still be
/// stamped in the order they were recorded.
const CLOCK_STEP: Duration = Duration::from_secs(5);

/// What `form.json` holds.
#[derive(Debug, Serialize, Deserialize)]
struct Form {
    form: u64,
    /// The llmlint that wrote it, which can therefore read it.
    llmlint: ToolVersion,
}

/// One history directory.
#[derive(Debug, Clone)]
pub struct Store {
    directory: PathBuf,
}

/// Everything recorded about a run beside its record.
#[derive(Debug, Serialize, Deserialize)]
struct Facts {
    /// The run, its rule set's [`texts_of`] left empty.
    run: HistoryRun,
    /// The name of each of those texts, in their order.
    texts: Vec<Digest>,
    position: Option<Position>,
    /// The name of its diff's text, where that is kept.
    patch: Option<Digest>,
}

/// One run in the index.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Line {
    row: RunRow,
    /// The name of its [`RuleList`].
    rules: Digest,
    outcomes: Outcomes,
    sessions: Vec<SessionId>,
    records: Vec<HistoryRecordId>,
    patch: Option<Digest>,
    /// The size of its record and of its facts, by which a file that changed since
    /// is known.
    sizes: (u64, u64),
}

/// A run, its line of the index, and the rules that line is about.
type Indexed = (FileId, Line, Arc<RuleList>);

/// How each rule of a list came out, `None` for one not selected: written as one
/// letter for each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
struct Outcomes(Vec<Option<Outcome>>);

const LETTERS: [(char, Option<Outcome>); 7] = [
    ('-', None),
    ('p', Some(Outcome::Pass)),
    ('f', Some(Outcome::Fail)),
    ('n', Some(Outcome::NotRelevant)),
    ('s', Some(Outcome::Skipped)),
    ('i', Some(Outcome::Ignored)),
    ('e', Some(Outcome::Errored)),
];

impl From<Outcomes> for String {
    fn from(outcomes: Outcomes) -> String {
        let letter = |outcome: &Option<Outcome>| {
            let found = LETTERS.iter().find(|(_, known)| known == outcome);
            found.expect("every outcome has a letter").0
        };
        outcomes.0.iter().map(letter).collect()
    }
}

impl TryFrom<String> for Outcomes {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        text.chars()
            .map(|c| {
                let found = LETTERS.iter().find(|(letter, _)| *letter == c);
                found
                    .map(|(_, outcome)| *outcome)
                    .ok_or_else(|| format!("{c:?} is no outcome"))
            })
            .collect::<std::result::Result<_, _>>()
            .map(Outcomes)
    }
}

/// The rules a run declares, and the shared texts it needs.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct RuleList {
    rules: Vec<(RuleId, Option<Digest>)>,
    texts: BTreeSet<Digest>,
}

impl RuleList {
    /// What it is kept as: the digest of what it holds.
    fn name(&self) -> Digest {
        let held = format!("{:?}{:?}", self.rules, self.texts);
        Digest::try_from(sha256(held.as_bytes())).expect("a SHA-256 in hexadecimal is a digest")
    }
}

/// One run as the index holds it.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub summary: Summary,
    /// The run's id, as its files are named.
    file_id: FileId,
    rules: Digest,
    patch: Option<Digest>,
    sizes: (u64, u64),
    texts: Arc<BTreeSet<Digest>>,
}

impl Entry {
    fn repository(&self) -> &Option<RepositoryId> {
        &self.summary.row.repository
    }

    /// The entry as the index writes it.
    fn line(&self) -> Line {
        Line {
            row: self.summary.row.clone(),
            rules: self.rules.clone(),
            outcomes: Outcomes(self.summary.outcomes.clone()),
            sessions: self.summary.sessions.clone(),
            records: self.summary.records.clone(),
            patch: self.patch.clone(),
            sizes: self.sizes,
        }
    }
}

/// The disk a history takes.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sizes {
    pub total: u64,
    pub diffs: u64,
    /// Each repository's share: its runs' own files, and an even part of what it
    /// shares. Together they are `total`.
    pub repositories: BTreeMap<Option<RepositoryId>, (u64, u64)>,
}

/// A run id that is also a safe file name: every path of a run is made from one, so
/// that no id asked for leads out of the store.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct FileId(RunId);

impl FileId {
    fn of(id: &RunId) -> Option<Self> {
        let text = id.as_str();
        let safe = !text.starts_with('.')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        safe.then(|| FileId(id.clone()))
    }

    /// The run whose record is called `name`.
    fn of_record(name: &str) -> Option<Self> {
        let id = RunId::try_from(name.strip_suffix(".json")?.to_string()).ok()?;
        FileId::of(&id)
    }

    fn record_name(&self) -> String {
        format!("{}.json", self.0.as_str())
    }

    fn facts_name(&self) -> String {
        format!("{}.json.gz", self.0.as_str())
    }
}

impl Store {
    /// The history in `directory`, which need not exist yet. Refused, and left as
    /// it is, when a newer llmlint keeps it in a layout this one cannot read.
    pub fn open(directory: &Path) -> Result<Store> {
        let store = Store {
            directory: directory.to_path_buf(),
        };
        store.check_form()?;
        Ok(store)
    }

    fn check_form(&self) -> Result<()> {
        let path = self.at("form.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(())
            }
            Err(e) => return Err(io_err(format!("reading {}", path.display()), e)),
        };
        let form: Form = serde_json::from_str(&text).map_err(|e| {
            Error::History(format!(
                "{} does not say which llmlint wrote the history beside it ({e}); restore it, or \
                 choose another history directory",
                path.display()
            ))
        })?;
        if form.form > FORM {
            return Err(Error::History(format!(
                "the history in {} is kept in a form llmlint {} and later read, and this is \
                 llmlint {}; upgrade llmlint, or choose another history directory",
                self.directory.display(),
                form.llmlint.as_str(),
                env!("CARGO_PKG_VERSION")
            )));
        }
        Ok(())
    }

    /// The history directory.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn at(&self, name: &str) -> PathBuf {
        self.directory.join(STORE).join(name)
    }

    fn record_file(&self, id: &FileId) -> PathBuf {
        self.at("runs").join(id.record_name())
    }

    fn facts_file(&self, id: &FileId) -> PathBuf {
        self.at("facts").join(id.facts_name())
    }

    fn patch_file(&self, name: &Digest) -> PathBuf {
        self.at("patches").join(format!("{}.gz", name.as_str()))
    }

    fn text_file(&self, name: &Digest) -> PathBuf {
        self.at("texts").join(name.as_str())
    }

    /// The record an older llmlint shares this directory with would list.
    fn older_file(&self, id: &FileId) -> PathBuf {
        self.directory.join(id.record_name())
    }

    /// The record of run `id`. Where an older llmlint wrote it, its own file as
    /// long as that is there.
    pub fn record_path(&self, id: &RunId) -> Option<PathBuf> {
        let id = FileId::of(id)?;
        [self.older_file(&id), self.record_file(&id)]
            .into_iter()
            .find(|path| path.is_file())
    }

    /// The path of every record, by id.
    pub fn records(&self) -> Result<BTreeMap<RunId, PathBuf>> {
        let mut records = BTreeMap::new();
        for directory in [self.at("runs"), self.directory.clone()] {
            for (name, _) in files_in(&directory)? {
                if let Some(FileId(id)) = FileId::of_record(&name) {
                    records.insert(id, directory.join(&name));
                }
            }
        }
        Ok(records)
    }

    /// Keep one run, and remove the oldest of its repository beyond `limit`.
    /// Returns its id.
    pub fn record(
        &self,
        recording: &Recording,
        diffs: PatchRetention,
        limit: MaxRuns,
    ) -> Result<RunId> {
        let _lock = self.prepare()?;
        self.bring_in_older()?;
        let at = self.stamp(recording.at)?;
        let id = generate_id(at)?;
        let file_id = FileId::of(&id).ok_or_else(|| {
            Error::History(format!("{:?} cannot name a run's files", id.as_str()))
        })?;
        let timestamp = held(&format_timestamp(at))?;
        let record = build_record(
            &id,
            &timestamp,
            &recording.command,
            &recording.directory,
            recording.exit_code,
            &recording.config_files,
            &recording.labels,
            &recording.report,
        );
        let record = serde_json::to_string_pretty(&record)
            .map_err(|e| Error::Io(format!("serializing a run: {e}")))?
            + "\n";

        let patch = match (&recording.diff, diffs) {
            (Some(diff), PatchRetention::Kept) => Some(self.share_patch(&diff.patch())?),
            _ => None,
        };
        let mut run = run_of(recording, &id, &timestamp, diffs)?;
        let mut texts = Vec::new();
        if let Some(rule_set) = &mut run.rule_set {
            for text in texts_of(rule_set) {
                texts.push(self.share_text(&std::mem::take(text))?);
            }
        }
        let facts = Facts {
            run,
            texts,
            position: recording.position.clone(),
            patch,
        };
        let packed = pack(
            &serde_json::to_vec(&facts)
                .map_err(|e| Error::Io(format!("serializing a run's facts: {e}")))?,
        )?;
        self.write(&self.facts_file(&file_id), &packed)?;
        self.write(&self.record_file(&file_id), record.as_bytes())?;

        let sizes = (record.len() as u64, packed.len() as u64);
        let (line, list) = line_of(&facts.run, facts.patch.clone(), &facts.texts, sizes);
        self.append_to_index(&[(file_id, line.clone(), Arc::new(list))])?;
        if let MaxRuns::Newest(count) = limit {
            let home = Home::of(&line.row);
            self.remove(PruneMode::Applied, |entries| {
                entries
                    .iter()
                    // A run an older llmlint kept may belong to any repository.
                    .filter(|e| {
                        let row = &e.summary.row;
                        row.recorded == Recorded::Full && Home::of(row) == home
                    })
                    .skip(count.get())
                    .map(|e| e.summary.row.id.clone())
                    .collect()
            })?;
        }
        Ok(facts.run.row.id)
    }

    /// The moment to give a run that ended at `at`: just after the last one stamped
    /// where the clock stepped back since, so that a limit never takes the run just
    /// recorded for an older one.
    fn stamp(&self, at: SystemTime) -> Result<SystemTime> {
        let path = self.at("latest");
        let last = fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.parse().ok())
            .and_then(|nanos| SystemTime::UNIX_EPOCH.checked_add(Duration::from_nanos(nanos)));
        let at = match last {
            Some(last)
                if last
                    .duration_since(at)
                    .is_ok_and(|ahead| ahead < CLOCK_STEP) =>
            {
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

    /// Make the store ready to write, and hold it against every other writer
    /// until the file returned is dropped.
    fn prepare(&self) -> Result<File> {
        if !self.directory.exists() {
            unix_private_directory(&self.directory)?;
        }
        unix_private_directory(&self.directory.join(STORE))?;
        let lock = self.lock()?;
        match lock.lock() {
            Ok(()) => {}
            // A filesystem with no locks still keeps the run: each file is moved into
            // place whole, and the index is checked against the runs on every read. No
            // journey has one, since a test would have to mount it, which needs root;
            // `strace -f -e inject=flock:error=EOPNOTSUPP llmlint …` shows it instead.
            Err(e) if e.kind() == ErrorKind::Unsupported => {}
            Err(e) => return Err(io_err(format!("locking {}", self.at("lock").display()), e)),
        }
        // Another llmlint may have moved the store on before it was held.
        self.check_form()?;
        for name in [
            "partial",
            "runs",
            "facts",
            "texts",
            "patches",
            "index",
            "index/rules",
        ] {
            unix_private_directory(&self.at(name))?;
        }
        // Nobody else is writing, so whatever is still partial was abandoned.
        for (name, _) in files_in(&self.at("partial"))? {
            let _ = fs::remove_file(self.at("partial").join(name));
        }
        if !self.at("form.json").exists() {
            let form = Form {
                form: FORM,
                llmlint: held(env!("CARGO_PKG_VERSION"))?,
            };
            let form = serde_json::to_vec(&form).map_err(|e| Error::Io(e.to_string()))?;
            self.write(&self.at("form.json"), &form)?;
        }
        Ok(lock)
    }

    fn lock(&self) -> Result<File> {
        let path = self.at("lock");
        unix_private_options()
            .create(true)
            // Windows refuses to lock a file opened only to append.
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|e| io_err(format!("opening {}", path.display()), e))
    }

    /// Write a file whole: under a name of its own first, then moved into place.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let failed = |e| io_err(format!("writing {}", path.display()), e);
        let name = path.file_name().unwrap_or_default();
        let partial = self.at("partial").join(name);
        let mut file = unix_private_options()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&partial)
            .map_err(failed)?;
        file.write_all(bytes).map_err(failed)?;
        drop(file);
        fs::rename(&partial, path).map_err(failed)
    }

    fn share_text(&self, text: &str) -> Result<Digest> {
        let name = held(&sha256(text.as_bytes()))?;
        // One that was damaged is mended by the next run that needs it.
        if self.text(&name).is_none() {
            self.write(&self.text_file(&name), text.as_bytes())?;
        }
        Ok(name)
    }

    fn share_patch(&self, patch: &str) -> Result<Digest> {
        let name = held(&sha256(patch.as_bytes()))?;
        if self.shared_patch(&name).is_none() {
            self.write(&self.patch_file(&name), &pack(patch.as_bytes())?)?;
        }
        Ok(name)
    }

    /// The shared text of that name; `None` when it is gone or is not that text.
    fn text(&self, name: &Digest) -> Option<String> {
        named(name, fs::read(self.text_file(name)).ok()?)
    }

    /// The shared diff of that name; `None` when it is gone or is not that diff.
    fn shared_patch(&self, name: &Digest) -> Option<String> {
        named(name, unpack(&self.patch_file(name))?)
    }

    /// Copy in each record an older llmlint left beside the store, since that
    /// llmlint deletes down to a count of its own.
    fn bring_in_older(&self) -> Result<()> {
        let mut lines = Vec::new();
        for (name, _) in files_in(&self.directory)? {
            let Some(id) = FileId::of_record(&name) else {
                continue;
            };
            if self.record_file(&id).exists() {
                continue;
            }
            let Ok(bytes) = fs::read(self.older_file(&id)) else {
                continue;
            };
            let Some(run) = older_run(&id.0, &bytes) else {
                continue;
            };
            // An older llmlint left both open to every account.
            close(&self.older_file(&id));
            close(&self.directory);
            self.write(&self.record_file(&id), &bytes)?;
            let (line, list) = line_of(&run, None, &[], (bytes.len() as u64, 0));
            lines.push((id, line, Arc::new(list)));
        }
        self.append_to_index(&lines)
    }

    /// Run `id` whole, or `None` when there is none.
    pub fn run(&self, id: &RunId) -> Result<Option<HistoryRun>> {
        if let Some(run) = self.facts(id).and_then(|facts| self.with_texts(facts)) {
            return Ok(Some(run));
        }
        Ok(self
            .record_path(id)
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| older_run(id, &bytes)))
    }

    /// The run `facts` hold, its texts put back; `None` when one is gone or damaged,
    /// since a rule is not itself without what it asks.
    fn with_texts(&self, facts: Facts) -> Option<HistoryRun> {
        let mut run = facts.run;
        let empty = run.rule_set.iter_mut().flat_map(texts_of);
        for (text, name) in empty.zip(&facts.texts) {
            *text = self.text(name)?;
        }
        Some(run)
    }

    fn facts(&self, id: &RunId) -> Option<Facts> {
        let file_id = FileId::of(id)?;
        if !self.record_file(&file_id).is_file() {
            return None;
        }
        let mut facts: Facts = unpack_json(&self.facts_file(&file_id))?;
        let texts = facts.run.rule_set.iter_mut().flat_map(texts_of).count();
        if facts.run.row.id != *id || texts != facts.texts.len() {
            return None;
        }
        // Counts are what the outcomes say, whatever the file does.
        facts.run.count_outcomes();
        Some(facts)
    }

    /// The text of the diff run `id` judged.
    pub fn patch(&self, id: &RunId) -> std::result::Result<String, Unavailable> {
        let name = self
            .facts(id)
            .and_then(|facts| facts.patch)
            .ok_or(Unavailable::NotRecorded)?;
        if !self.patch_file(&name).exists() {
            return Err(Unavailable::Missing);
        }
        self.shared_patch(&name).ok_or(Unavailable::Unreadable)
    }

    /// Every run, newest first, from the index where that has it whole.
    pub(crate) fn entries(&self) -> Result<Vec<Entry>> {
        let mut lists: HashMap<Digest, Option<Arc<RuleList>>> = HashMap::new();
        let mut list = |name: &Digest| {
            lists
                .entry(name.clone())
                .or_insert_with(|| self.rule_list(name).map(Arc::new))
                .clone()
        };
        let mut indexed: HashMap<RunId, Line> = HashMap::new();
        if let Ok(text) = fs::read_to_string(self.at("index").join("runs.ndjson")) {
            for line in text.lines() {
                if let Ok(line) = serde_json::from_str::<Line>(line) {
                    indexed.insert(line.row.id.clone(), line);
                }
            }
        }

        let facts: HashMap<String, u64> = files_in(&self.at("facts"))?.into_iter().collect();
        let mut found: Vec<Indexed> = Vec::new();
        let mut unindexed: Vec<Indexed> = Vec::new();
        let mut stored: BTreeSet<FileId> = BTreeSet::new();
        for (name, size) in files_in(&self.at("runs"))? {
            let Some(id) = FileId::of_record(&name) else {
                continue;
            };
            let sizes = (size, facts.get(&id.facts_name()).copied().unwrap_or(0));
            let known = indexed
                .remove(&id.0)
                .filter(|line| line.sizes == sizes)
                .and_then(|line| {
                    let list = list(&line.rules)?;
                    (line.outcomes.0.len() == list.rules.len()).then_some((line, list))
                });
            match known {
                Some((line, list)) => found.push((id.clone(), line, list)),
                None => {
                    let read = self.read_line(&id, sizes);
                    unindexed.extend(read.map(|(line, list)| (id.clone(), line, list)));
                }
            }
            stored.insert(id);
        }
        if !unindexed.is_empty() {
            self.offer_to_index(&unindexed);
            found.append(&mut unindexed);
        }
        for (name, size) in files_in(&self.directory)? {
            if let Some(id) = FileId::of_record(&name).filter(|id| !stored.contains(id)) {
                let run = fs::read(self.older_file(&id))
                    .ok()
                    .and_then(|bytes| older_run(&id.0, &bytes));
                if let Some(run) = run {
                    let (line, list) = line_of(&run, None, &[], (size, 0));
                    found.push((id, line, Arc::new(list)));
                }
            }
        }

        // Runs under one rule list share it, which questions over many runs rely on.
        type Shared = (Arc<Declared>, Arc<BTreeSet<Digest>>);
        let mut shared: HashMap<Digest, Shared> = HashMap::new();
        let mut entries: Vec<Entry> = found
            .into_iter()
            .map(|(file_id, mut line, list)| {
                line.row.counts = Counts::default();
                for outcome in line.outcomes.0.iter().flatten() {
                    count(&mut line.row.counts, *outcome);
                }
                let (declared, texts) = shared
                    .entry(line.rules.clone())
                    .or_insert_with(|| {
                        let declared = Declared {
                            rules: list.rules.clone(),
                        };
                        (Arc::new(declared), Arc::new(list.texts.clone()))
                    })
                    .clone();
                Entry {
                    summary: Summary {
                        row: line.row,
                        declared,
                        outcomes: line.outcomes.0,
                        sessions: line.sessions,
                        records: line.records,
                    },
                    file_id,
                    rules: line.rules,
                    patch: line.patch,
                    sizes: line.sizes,
                    texts,
                }
            })
            .collect();
        let moment = |entry: &Entry| {
            let row = &entry.summary.row;
            (row.timestamp.clone(), row.id.clone())
        };
        entries.sort_by_cached_key(|entry| std::cmp::Reverse(moment(entry)));
        Ok(entries)
    }

    /// What the index should hold of a run it does not, from the run's own files.
    fn read_line(&self, id: &FileId, sizes: (u64, u64)) -> Option<(Line, Arc<RuleList>)> {
        let record = fs::read(self.record_file(id)).ok()?;
        let older = older_run(&id.0, &record)?;
        let (line, list) = match self.facts(&id.0) {
            Some(facts) => line_of(&facts.run, facts.patch, &facts.texts, sizes),
            None => line_of(&older, None, &[], sizes),
        };
        Some((line, Arc::new(list)))
    }

    fn rule_list_file(&self, name: &Digest) -> PathBuf {
        let name = format!("{}.json", name.as_str());
        self.at("index").join("rules").join(name)
    }

    /// The list of that name, which is the digest of what it holds: a prune trusts it
    /// for which texts are still needed, so one that was changed is no list.
    fn rule_list(&self, name: &Digest) -> Option<RuleList> {
        let bytes = fs::read(self.rule_list_file(name)).ok()?;
        let list: RuleList = serde_json::from_slice(&bytes).ok()?;
        (list.name() == *name).then_some(list)
    }

    /// Add runs to the index, the store being held.
    fn append_to_index(&self, lines: &[Indexed]) -> Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        let path = self.at("index").join("runs.ndjson");
        let failed = |e| io_err(format!("writing {}", path.display()), e);
        let mut text = String::new();
        if !ends_whole(&path) {
            text.push('\n');
        }
        let mut listed: BTreeSet<&Digest> = BTreeSet::new();
        for (_, line, list) in lines {
            // One that was damaged is mended, or its runs would be read whole, and
            // added here again, by every question.
            if listed.insert(&line.rules) && self.rule_list(&line.rules).is_none() {
                self.write(&self.rule_list_file(&line.rules), &rule_list_bytes(list)?)?;
            }
            text.push_str(&line_text(line)?);
        }
        unix_private_options()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .map_err(failed)
    }

    /// Save a reader's work for the next one, when nobody is writing. A reader may
    /// not be allowed to write, and its answer does not need it to.
    fn offer_to_index(&self, lines: &[Indexed]) {
        let Ok(lock) = self.lock() else { return };
        if lock.try_lock().is_ok() && unix_private_directory(&self.at("index/rules")).is_ok() {
            let _ = self.append_to_index(lines);
        }
    }

    /// How much disk the history takes, and whose it is.
    pub(crate) fn sizes(&self, entries: &[Entry]) -> Result<Sizes> {
        let mut own: BTreeMap<Option<RepositoryId>, (u64, u64)> = BTreeMap::new();
        let mut patches: BTreeMap<&str, BTreeSet<&Option<RepositoryId>>> = BTreeMap::new();
        let mut texts: BTreeMap<&str, BTreeSet<&Option<RepositoryId>>> = BTreeMap::new();
        let older: HashMap<String, u64> = files_in(&self.directory)?
            .into_iter()
            .filter(|(name, _)| name.ends_with(".json"))
            .collect();
        for entry in entries {
            let repository = entry.repository();
            let (runs, bytes) = own.entry(repository.clone()).or_default();
            *runs += 1;
            if self.record_file(&entry.file_id).exists() {
                *bytes += entry.sizes.0 + entry.sizes.1;
            }
            *bytes += older.get(&entry.file_id.record_name()).unwrap_or(&0);
            for name in entry.texts.iter() {
                texts.entry(name.as_str()).or_default().insert(repository);
            }
            if let Some(name) = &entry.patch {
                patches.entry(name.as_str()).or_default().insert(repository);
            }
        }
        let mut share = |users: &BTreeSet<&Option<RepositoryId>>, size: u64| {
            let count = users.len() as u64;
            for (i, user) in users.iter().enumerate() {
                let part = size / count + u64::from((i as u64) < size % count);
                own.get_mut(*user).expect("every user has a run").1 += part;
            }
        };
        for (name, size) in files_in(&self.at("texts"))? {
            if let Some(users) = texts.get(name.as_str()) {
                share(users, size);
            }
        }
        for (name, size) in files_in(&self.at("patches"))? {
            if let Some(users) = name.strip_suffix(".gz").and_then(|n| patches.get(n)) {
                share(users, size);
            }
        }

        let total = tree_size(&self.directory.join(STORE))? + older.values().sum::<u64>();
        // What is left serves every run alike: the index, mostly.
        let left = total.saturating_sub(own.values().map(|(_, bytes)| bytes).sum());
        let runs = entries.len() as u64;
        let mut rest = left;
        for (count, bytes) in own.values_mut() {
            let part = left * *count / runs;
            *bytes += part;
            rest -= part;
        }
        if let Some((_, bytes)) = own.values_mut().next() {
            *bytes += rest;
        }
        Ok(Sizes {
            total,
            diffs: files_in(&self.at("patches"))?.iter().map(|(_, s)| s).sum(),
            repositories: own,
        })
    }

    /// Remove the runs `runs` names, of `repository` alone where one is given, or
    /// count them. Returns how many runs and how many bytes.
    pub fn prune(
        &self,
        runs: &PruneRuns,
        repository: Option<&RepositoryId>,
        mode: PruneMode,
    ) -> Result<(u64, u64)> {
        let _lock = match mode {
            // Nothing recorded means nothing to remove, and nothing to create.
            PruneMode::Applied if !self.directory.exists() => return Ok((0, 0)),
            PruneMode::Applied => Some(self.prepare()?),
            PruneMode::Counted => None,
        };
        self.remove(mode, |entries| {
            let mut kept: BTreeMap<Home, usize> = BTreeMap::new();
            entries
                .iter()
                .filter(|e| repository.is_none() || e.repository().as_ref() == repository)
                .filter(|e| match runs {
                    PruneRuns::Before(moment) => e.summary.row.timestamp < *moment.start(),
                    PruneRuns::Named(ids) => ids.contains(&e.summary.row.id),
                    PruneRuns::KeepNewest(count) => {
                        let kept = kept.entry(Home::of(&e.summary.row)).or_default();
                        *kept += 1;
                        *kept > *count
                    }
                })
                .map(|e| e.summary.row.id.clone())
                .collect()
        })
    }

    /// Remove the runs `choose` names among all, newest first, and whatever no
    /// other run needs. The store is held when `mode` removes.
    fn remove(
        &self,
        mode: PruneMode,
        choose: impl FnOnce(&[Entry]) -> BTreeSet<RunId>,
    ) -> Result<(u64, u64)> {
        let entries = self.entries()?;
        let chosen = choose(&entries);
        if chosen.is_empty() {
            return Ok((0, 0));
        }
        let (gone, kept): (Vec<&Entry>, Vec<&Entry>) = entries
            .iter()
            .partition(|e| chosen.contains(&e.summary.row.id));

        let mut unneeded: Vec<(PathBuf, u64)> = Vec::new();
        for id in gone.iter().map(|e| &e.file_id) {
            for path in [
                self.older_file(id),
                self.record_file(id),
                self.facts_file(id),
            ] {
                if let Ok(found) = fs::metadata(&path) {
                    unneeded.push((path, found.len()));
                }
            }
        }
        // A run whose facts cannot be read may still need any of the shared files.
        let all_known = kept.iter().all(|e| {
            e.summary.row.recorded == Recorded::Full || !self.facts_file(&e.file_id).exists()
        });
        if all_known {
            let texts: BTreeSet<&str> = kept
                .iter()
                .flat_map(|e| e.texts.iter().map(Digest::as_str))
                .collect();
            let patches: BTreeSet<&str> = kept
                .iter()
                .filter_map(|e| e.patch.as_ref().map(Digest::as_str))
                .collect();
            let lists: BTreeSet<&str> = kept.iter().map(|e| e.rules.as_str()).collect();
            for (directory, suffix, needed) in [
                ("texts", "", &texts),
                ("patches", ".gz", &patches),
                ("index/rules", ".json", &lists),
            ] {
                for (name, size) in files_in(&self.at(directory))? {
                    if !needed.contains(name.strip_suffix(suffix).unwrap_or(&name)) {
                        unneeded.push((self.at(directory).join(name), size));
                    }
                }
            }
        }

        let index_path = self.at("index").join("runs.ndjson");
        let mut index = String::new();
        for entry in kept.iter().rev() {
            if self.record_file(&entry.file_id).exists() {
                index.push_str(&line_text(&entry.line())?);
            }
        }
        let index_before = fs::metadata(&index_path).map_or(0, |found| found.len());
        let bytes = (unneeded.iter().map(|(_, size)| size).sum::<u64>() + index_before)
            .saturating_sub(index.len() as u64);
        if mode == PruneMode::Applied {
            for (path, _) in &unneeded {
                match fs::remove_file(path) {
                    Err(e) if e.kind() != ErrorKind::NotFound => {
                        return Err(io_err(format!("removing {}", path.display()), e))
                    }
                    _ => {}
                }
            }
            self.write(&index_path, index.as_bytes())?;
        }
        Ok((gone.len() as u64, bytes))
    }
}

/// The run a recording is, as documents give it.
fn run_of(
    recording: &Recording,
    id: &RunId,
    timestamp: &Timestamp,
    diffs: PatchRetention,
) -> Result<HistoryRun> {
    let mut run = HistoryRun {
        schema_version: SchemaVersion,
        row: RunRow {
            id: id.clone(),
            timestamp: timestamp.clone(),
            command: recording.command.clone(),
            llmlint_version: Some(held(env!("CARGO_PKG_VERSION"))?),
            exit_code: Some(recording.exit_code),
            repository: recording.rule_set.repository.clone(),
            directory: Directory::try_from(recording.directory.display().to_string()).ok(),
            counts: Default::default(),
            diff: recording.diff.as_ref().map(|diff| diff.facts(diffs)),
            labels: labels_of(&recording.labels)?,
            harness_labels: labels_of(&recording.harness_labels)?,
            recorded: Recorded::Full,
            discovered_by: DiscoveredBy::Local,
        },
        rule_set: Some(recording.rule_set.clone()),
        outcomes: recording.outcomes.clone(),
        errors: recording.report.run_errors.clone(),
        conversations: recording.conversations.clone(),
    };
    run.count_outcomes();
    Ok(run)
}

fn labels_of(labels: &Labels) -> Result<BTreeMap<LabelKey, LabelValue>> {
    labels
        .iter()
        .map(|(k, v)| Ok((held(k)?, held(v)?)))
        .collect()
}

/// A record an older llmlint wrote, with only what it says: `None` when `bytes`
/// is no record of run `id`.
fn older_run(id: &RunId, bytes: &[u8]) -> Option<HistoryRun> {
    let record: Value = serde_json::from_slice(bytes).ok()?;
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(String::from);
    if text(&record, "id")? != id.as_str() {
        return None;
    }
    let labels = record.get("labels").and_then(Value::as_object);
    let labels = labels
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            Some((
                LabelKey::try_from(k.clone()).ok()?,
                LabelValue::try_from(v.as_str()?.to_string()).ok()?,
            ))
        })
        .collect();
    let violations = |value: &Value| -> Vec<Violation> {
        let listed = value.get("violations").and_then(Value::as_array);
        let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_u64);
        listed
            .into_iter()
            .flatten()
            .map(|v| Violation {
                file: text(v, "file").and_then(|f| f.try_into().ok()),
                line: number(v, "line"),
                end_line: number(v, "end_line"),
                message: text(v, "message"),
            })
            .collect()
    };
    let judge = |value: &Value| -> Option<Judge> {
        let relevant = value.get("relevant").and_then(Value::as_bool);
        Some(Judge {
            outcome: match (relevant, value.get("holds").and_then(Value::as_bool)?) {
                (Some(false), _) => JudgeOutcome::NotRelevant,
                (_, true) => JudgeOutcome::Pass,
                (_, false) => JudgeOutcome::Fail,
            },
            rationale: text(value, "rationale"),
            violations: Vec::new(),
        })
    };
    let outcomes = record
        .get("rules")?
        .as_array()?
        .iter()
        .filter_map(|rule| {
            let votes = |key: &str| {
                let count = rule.get(key).and_then(Value::as_u64)?;
                u32::try_from(count).ok()
            };
            Some(RuleOutcome {
                rule_id: RuleId::try_from(format!("#{}", text(rule, "name")?)).ok()?,
                outcome: serde_json::from_value(rule.get("outcome")?.clone()).ok()?,
                rationale: text(rule, "rationale"),
                votes: votes("votes_total")
                    .filter(|total| *total > 0)
                    .and_then(|total| {
                        let hold = votes("votes_hold")?;
                        Some(Votes { total, hold })
                    }),
                judges: rule
                    .get("judges")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(judge)
                    .collect(),
                violations: violations(rule),
                skip_reason: None,
                conversations: Vec::new(),
            })
        })
        .collect();
    let mut run = HistoryRun {
        schema_version: SchemaVersion,
        row: RunRow {
            id: id.clone(),
            timestamp: text(&record, "timestamp")?.try_into().ok()?,
            command: text(&record, "command")?.try_into().ok()?,
            llmlint_version: text(&record, "llmlint_version").and_then(|v| v.try_into().ok()),
            exit_code: record
                .get("exit_code")
                .and_then(Value::as_i64)
                .and_then(|code| i32::try_from(code).ok()),
            repository: None,
            directory: text(&record, "cwd").and_then(|d| d.try_into().ok()),
            counts: Default::default(),
            diff: None,
            labels,
            harness_labels: BTreeMap::new(),
            recorded: Recorded::OutcomesOnly,
            discovered_by: DiscoveredBy::Local,
        },
        rule_set: None,
        outcomes,
        errors: record
            .get("errors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| e.as_str().map(String::from))
            .collect(),
        conversations: Vec::new(),
    };
    run.count_outcomes();
    Some(run)
}

/// Hold recorded text to the form a document gives it.
fn held<T: TryFrom<String, Error = String>>(text: &str) -> Result<T> {
    T::try_from(text.to_string()).map_err(|e| Error::History(format!("a recorded run holds {e}")))
}

/// Every text of a rule set that runs share.
fn texts_of(rule_set: &mut RuleSet) -> impl Iterator<Item = &mut String> {
    let described = rule_set.rules.iter_mut().map(|rule| &mut rule.description);
    described.chain(rule_set.agents.iter_mut().map(|agent| &mut agent.framing))
}

/// What the index holds of `run`.
fn line_of(
    run: &HistoryRun,
    patch: Option<Digest>,
    texts: &[Digest],
    sizes: (u64, u64),
) -> (Line, RuleList) {
    let came_out: HashMap<&RuleId, Outcome> = run
        .outcomes
        .iter()
        .map(|o| (&o.rule_id, o.outcome))
        .collect();
    let rules = match &run.rule_set {
        Some(set) => set
            .rules
            .iter()
            .map(|r| (r.id.clone(), Some(r.digest.clone())))
            .collect(),
        None => run
            .outcomes
            .iter()
            .map(|o| (o.rule_id.clone(), None))
            .collect(),
    };
    let list = RuleList {
        rules,
        texts: texts.iter().cloned().collect(),
    };
    let line = Line {
        row: run.row.clone(),
        rules: list.name(),
        outcomes: Outcomes(
            list.rules
                .iter()
                .map(|(id, _)| came_out.get(id).copied())
                .collect(),
        ),
        sessions: run
            .conversations
            .iter()
            .filter_map(|c| c.session.clone())
            .collect(),
        records: run
            .conversations
            .iter()
            .flat_map(|c| c.history_ids.clone())
            .collect(),
        patch,
        sizes,
    };
    (line, list)
}

fn line_text(line: &Line) -> Result<String> {
    serde_json::to_string(line)
        .map(|text| text + "\n")
        .map_err(|e| Error::Io(format!("serializing a run's summary: {e}")))
}

fn rule_list_bytes(list: &RuleList) -> Result<Vec<u8>> {
    serde_json::to_vec(list).map_err(|e| Error::Io(format!("serializing a rule list: {e}")))
}

/// Whether what is appended to `path` starts a line of its own: a writer that was
/// stopped midway leaves part of one.
fn ends_whole(path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let mut last = [0u8; 1];
    let Ok(mut file) = File::open(path) else {
        return true;
    };
    match file.seek(SeekFrom::End(-1)) {
        Ok(_) => file.read_exact(&mut last).is_ok() && last[0] == b'\n',
        Err(_) => true,
    }
}

fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .and_then(|()| encoder.finish())
        .map_err(|e| io_err("compressing a run", e))
}

fn unpack(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    GzDecoder::new(fs::read(path).ok()?.as_slice())
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// What `bytes` say where they are the text `name` is the digest of, since what is
/// shared may have been changed or cut short after it was stored.
fn named(name: &Digest, bytes: Vec<u8>) -> Option<String> {
    (sha256(&bytes) == name.as_str())
        .then(|| String::from_utf8(bytes).ok())
        .flatten()
}

fn unpack_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&unpack(path)?).ok()
}

/// The name and size of each file directly in `directory`, none when it is absent.
fn files_in(directory: &Path) -> Result<Vec<(String, u64)>> {
    let failed = |e| io_err(format!("reading history dir {}", directory.display()), e);
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(e)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        // One removed since it was listed is simply no longer there.
        let Ok(found) = entry.metadata() else {
            continue;
        };
        if let (true, Ok(name)) = (found.is_file(), entry.file_name().into_string()) {
            files.push((name, found.len()));
        }
    }
    Ok(files)
}

fn tree_size(directory: &Path) -> Result<u64> {
    let mut total = files_in(directory)?.iter().map(|(_, size)| size).sum();
    if let Ok(entries) = fs::read_dir(directory) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                total += tree_size(&entry.path())?;
            }
        }
    }
    Ok(total)
}

/// How a file of the history is opened: on Unix, for this account alone. Windows
/// gives it what its directory passes on, which in the user's own data directory is
/// the same; one placed in a shared directory is as open as that is.
fn unix_private_options() -> OpenOptions {
    #[cfg(unix)]
    {
        let mut options = OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
    }
    #[cfg(not(unix))]
    OpenOptions::new()
}

/// Make sure `path` is a directory, on Unix one only this account can open.
fn unix_private_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| io_err(format!("creating history dir {}", path.display()), e))?;
    close(path);
    Ok(())
}

/// Take every other account's access to `path` away. Best-effort: another
/// account's file cannot be changed, and is not this run's to refuse over.
fn close(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(found) = fs::metadata(path) {
            let mode = found.permissions().mode();
            if mode & 0o077 != 0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o700));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}
