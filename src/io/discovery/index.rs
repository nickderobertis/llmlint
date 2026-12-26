//! What each plugin gave, kept so that a question needs no program:
//!
//! ```text
//! from-NAME/standing.json      where it stands, and which answers count
//! from-NAME/answers/SHA256.gz  each whole answer, named for what it holds
//! from-NAME/lock               held by whoever writes
//! ```
//!
//! An answer counts once `standing.json` names it, which is written in one move
//! together with the cursor that came with it.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::discovery::{Continuation, DiscoveryCursor, DiscoveryReason, PluginName, Unread};
use crate::domain::digest::sha256;
use crate::domain::shapes::Timestamp;
use crate::errors::{io_err, Error, Result};
use crate::io::private_files::{
    files_in, pack, tree_size, unix_private_directory, unix_private_options, unpack,
};

#[derive(Debug)]
pub(crate) struct Index {
    directory: PathBuf,
}

/// Where a plugin stands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Standing {
    /// What the next `discover` carries.
    pub cursor: Option<DiscoveryCursor>,
    pub last_reached: Option<Timestamp>,
    pub more: Continuation,
    /// Why it is unavailable.
    pub failure: Option<Unread>,
    /// The answers that count, in the order they came.
    answers: Vec<AnswerName>,
}

impl Default for Standing {
    fn default() -> Self {
        Standing {
            cursor: None,
            last_reached: None,
            more: Continuation::Complete,
            failure: Some(DiscoveryReason::NotYetReached.into()),
            answers: Vec::new(),
        }
    }
}

/// The SHA-256 of what an answer holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
struct AnswerName(String);

impl AnswerName {
    fn of(bytes: &[u8]) -> Self {
        AnswerName(sha256(bytes))
    }

    fn file(&self) -> String {
        format!("{}.gz", self.0)
    }
}

impl TryFrom<String> for AnswerName {
    type Error = String;

    // It becomes part of a path.
    fn try_from(name: String) -> std::result::Result<Self, String> {
        let digit = |c: char| matches!(c, '0'..='9' | 'a'..='f');
        match name.len() == 64 && name.chars().all(digit) {
            true => Ok(AnswerName(name)),
            false => Err("an answer is named by a SHA-256".to_string()),
        }
    }
}

impl From<AnswerName> for String {
    fn from(name: AnswerName) -> String {
        name.0
    }
}

/// What became of an answer.
pub(crate) enum Kept {
    Kept(Standing),
    /// Another refresh moved the cursor since it was asked for, so it was not kept.
    Overtaken(Standing),
}

impl Index {
    pub fn at(directory: &Path) -> Index {
        Index {
            directory: directory.to_path_buf(),
        }
    }

    // `from-` keeps a name Windows reserves (`con`) from being the whole of one.
    fn of(&self, plugin: &PluginName) -> PathBuf {
        self.directory.join(format!("from-{plugin}"))
    }

    fn answer_file(&self, plugin: &PluginName, name: &AnswerName) -> PathBuf {
        self.of(plugin).join("answers").join(name.file())
    }

    /// Where `plugin` stands. One that cannot be read is one never asked, which the
    /// next refresh puts right.
    pub fn standing(&self, plugin: &PluginName) -> Standing {
        fs::read(self.of(plugin).join("standing.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Where a refresh of `plugin` starts: from its first answer again where one it
    /// gave since is gone or damaged, keeping the rest.
    pub fn starting_point(&self, plugin: &PluginName) -> Result<Standing> {
        let standing = self.standing(plugin);
        let whole = |name: &AnswerName| self.answer(plugin, name).is_some();
        if standing.answers.iter().all(whole) {
            return Ok(standing);
        }
        let _lock = self.hold(plugin)?;
        let mut standing = self.standing(plugin);
        standing.answers.retain(whole);
        standing.cursor = None;
        self.write_standing(plugin, &standing)?;
        Ok(standing)
    }

    /// Keep an answer with the cursor it gave, where `asked` is still where the
    /// plugin stands.
    pub fn keep(
        &self,
        plugin: &PluginName,
        asked: &Standing,
        next: (Option<DiscoveryCursor>, Continuation, Timestamp),
        documents: &impl Serialize,
    ) -> Result<Kept> {
        let bytes = serde_json::to_vec(documents)
            .map_err(|e| Error::Io(format!("serializing an answer: {e}")))?;
        let name = AnswerName::of(&bytes);
        let packed = pack(&bytes)?;

        let _lock = self.hold(plugin)?;
        let mut standing = self.standing(plugin);
        if standing.cursor != asked.cursor {
            return Ok(Kept::Overtaken(standing));
        }
        self.write(plugin, &self.answer_file(plugin, &name), &packed)?;
        // The same answer again says nothing new, but may be newer than others are.
        standing.answers.retain(|known| *known != name);
        standing.answers.push(name);
        (standing.cursor, standing.more) = (next.0, next.1);
        standing.last_reached = Some(next.2);
        standing.failure = None;
        self.write_standing(plugin, &standing)?;
        // Whatever no standing names was left by a writer that was stopped.
        for (file, _) in files_in(&self.of(plugin).join("answers"))? {
            if !standing.answers.iter().any(|name| name.file() == file) {
                let _ = fs::remove_file(self.of(plugin).join("answers").join(file));
            }
        }
        Ok(Kept::Kept(standing))
    }

    /// Note why `plugin` gave nothing. What it gave before stays.
    pub fn failed(&self, plugin: &PluginName, why: Unread) -> Result<()> {
        let _lock = self.hold(plugin)?;
        let mut standing = self.standing(plugin);
        standing.failure = Some(why);
        self.write_standing(plugin, &standing)
    }

    /// Every answer of `plugin` that counts and can still be read, oldest first.
    pub fn answers<D: DeserializeOwned>(&self, plugin: &PluginName) -> Vec<D> {
        self.standing(plugin)
            .answers
            .iter()
            .filter_map(|name| serde_json::from_slice(&self.answer(plugin, name)?).ok())
            .collect()
    }

    fn answer(&self, plugin: &PluginName, name: &AnswerName) -> Option<Vec<u8>> {
        let bytes = unpack(&self.answer_file(plugin, name))?;
        (AnswerName::of(&bytes) == *name).then_some(bytes)
    }

    pub fn bytes(&self, plugin: &PluginName) -> Result<u64> {
        tree_size(&self.of(plugin))
    }

    pub fn forget(&self, plugin: &PluginName) -> Result<()> {
        let directory = self.of(plugin);
        match fs::remove_dir_all(&directory) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                Err(io_err(format!("removing {}", directory.display()), e))
            }
            _ => Ok(()),
        }
    }

    /// Hold `plugin`'s part against every other writer until the file is dropped.
    fn hold(&self, plugin: &PluginName) -> Result<File> {
        let directory = self.of(plugin);
        unix_private_directory(&directory.join("answers"))?;
        let path = directory.join("lock");
        let failed = |e| io_err(format!("locking {}", path.display()), e);
        let lock = unix_private_options()
            .create(true)
            // Windows refuses to lock a file opened only to append.
            .read(true)
            .append(true)
            .open(&path)
            .map_err(failed)?;
        match lock.lock() {
            // Every file is still moved into place whole on a filesystem without locks.
            Err(e) if e.kind() != ErrorKind::Unsupported => Err(failed(e)),
            _ => Ok(lock),
        }
    }

    fn write_standing(&self, plugin: &PluginName, standing: &Standing) -> Result<()> {
        let bytes = serde_json::to_vec(standing)
            .map_err(|e| Error::Io(format!("serializing where a plugin stands: {e}")))?;
        self.write(plugin, &self.of(plugin).join("standing.json"), &bytes)
    }

    /// Write a file whole, `plugin`'s part being held: elsewhere first, then moved
    /// into place.
    fn write(&self, plugin: &PluginName, path: &Path, bytes: &[u8]) -> Result<()> {
        let failed = |e| io_err(format!("writing {}", path.display()), e);
        let partial = self.of(plugin).join("partial");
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
}
