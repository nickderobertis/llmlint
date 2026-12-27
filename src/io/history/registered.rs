//! Which discovery plugins llmlint's history asks, and which layer says so:
//!
//! ```text
//! --discovery, or the Rust SDK  >  LLMLINT_HISTORY_DISCOVERY  >  the user-level config
//! ```
//!
//! The first that says anything says everything. The config is the one in the
//! user's home whatever directory asks, since history covers every repository.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::discovery::{Discovered, DiscoveryPlugin, PluginName, Sources};
use crate::errors::{Error, Result};
use crate::io::configfs;
use crate::io::private_files::{unix_private_directory, unix_private_options};

pub(crate) const VARIABLE: &str = "LLMLINT_HISTORY_DISCOVERY";
pub(crate) const FLAG: &str = "--discovery";

/// The plugins in force, below what a caller gives.
#[derive(Debug)]
pub(crate) struct Registered {
    pub plugins: Vec<DiscoveryPlugin>,
    /// Whether the user-level config decided, by listing plugins or by listing none.
    pub by_user_level_config: ByUserLevelConfig,
}

/// Whether what is registered is what the user-level config says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByUserLevelConfig {
    Yes,
    /// Something above it decided this one call.
    No,
}

pub(crate) fn registered() -> Result<Registered> {
    if let Some(list) = std::env::var_os(VARIABLE).filter(|list| !list.is_empty()) {
        let list = list.to_str().ok_or_else(|| Error::Env {
            var: VARIABLE.to_string(),
            message: "it is no UTF-8 text".to_string(),
        })?;
        return Ok(Registered {
            plugins: from_variable(list)?,
            by_user_level_config: ByUserLevelConfig::No,
        });
    }
    let listed = configfs::user_level_discovery()?;
    Ok(Registered {
        plugins: listed
            .map(|(_, plugins): (PathBuf, _)| plugins)
            .unwrap_or_default(),
        by_user_level_config: ByUserLevelConfig::Yes,
    })
}

/// The value of [`VARIABLE`]: a JSON list of entries.
pub(crate) fn from_variable(list: &str) -> Result<Vec<DiscoveryPlugin>> {
    let read = json(list).and_then(|list| match list {
        Value::Array(entries) => entries.into_iter().map(entry).collect(),
        _ => Err("expected a JSON list of entries, `[]` for `local` alone".to_string()),
    });
    read.and_then(apart).map_err(|message| Error::Env {
        var: VARIABLE.to_string(),
        message,
    })
}

/// The values of [`FLAG`]: one JSON entry each.
pub(crate) fn from_flags(entries: &[String]) -> Result<Vec<DiscoveryPlugin>> {
    let read = entries.iter().map(|text| json(text).and_then(entry));
    read.collect::<std::result::Result<_, _>>()
        .and_then(apart)
        .map_err(|message| Error::DiscoveryEntry(format!("{message} (from {FLAG})")))
}

fn json(text: &str) -> std::result::Result<Value, String> {
    serde_json::from_str(text).map_err(|e| {
        format!(
            "it is no JSON (at line {}, column {})",
            e.line(),
            e.column()
        )
    })
}

fn entry(value: Value) -> std::result::Result<DiscoveryPlugin, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

/// `plugins`, where no two share a name.
fn apart(plugins: Vec<DiscoveryPlugin>) -> std::result::Result<Vec<DiscoveryPlugin>, String> {
    crate::discovery::check(&plugins)?;
    Ok(plugins)
}

/// Delete what `index` holds of each plugin the user-level config registered when
/// last asked and, by the plugins of `sources`, no longer does. One only ever given
/// for a call was never registered there, and keeps its index.
pub(crate) fn forget_taken_out<D: Discovered>(index: &Path, sources: &Sources<D>) {
    let path = index.join("registered.json");
    let before: BTreeSet<PluginName> = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut now: BTreeSet<PluginName> = sources
        .plugins()
        .iter()
        .map(|plugin| plugin.name.clone())
        .collect();
    if now == before {
        return;
    }
    for name in before.difference(&now.clone()) {
        if let Err(e) = sources.forget(name) {
            eprintln!("llmlint: warning: what discovery plugin {name} gave is still kept: {e}");
            // So that the next question tries again.
            now.insert(name.clone());
        }
    }
    // A reader may not be allowed to write here, and its answer does not need it to.
    if now.is_empty() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(index);
    } else if unix_private_directory(index).is_ok() {
        let _ = write_names(&path, &now);
    }
}

fn write_names(path: &Path, names: &BTreeSet<PluginName>) -> std::io::Result<()> {
    let partial = path.with_extension(format!("{}.partial", std::process::id()));
    let mut file = unix_private_options()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&partial)?;
    file.write_all(&serde_json::to_vec(names)?)?;
    drop(file);
    std::fs::rename(&partial, path)
}
