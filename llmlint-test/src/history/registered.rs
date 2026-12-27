//! Which discovery plugins the user-level file registered when last asked, so that
//! what is indexed of one taken out of it is deleted.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;

use llmlint::discovery::{Discovered, PluginName, Sources};

use super::private_files::{private_directory, private_options, remove};

/// Delete what `index` holds of each plugin the user-level file registered when last
/// asked and, by the plugins of `sources`, no longer does. One only ever given for a
/// call was never registered there, and keeps its index.
pub(crate) fn forget_taken_out<D: Discovered>(index: &Path, sources: &Sources<D>) {
    let path = index.join("registered.json");
    let before: BTreeSet<PluginName> = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let plugins = sources.plugins().iter();
    let mut now: BTreeSet<PluginName> = plugins.map(|plugin| plugin.name.clone()).collect();
    if now == before {
        return;
    }
    let taken_out: Vec<PluginName> = before.difference(&now).cloned().collect();
    for name in taken_out {
        if let Err(e) = sources.forget(&name) {
            eprintln!(
                "llmlint-test: warning: what discovery plugin {name} gave is still kept: {e}"
            );
            // So that the next question tries again.
            now.insert(name);
        }
    }
    // A reader may not be allowed to write here, and its answer does not need it to.
    if now.is_empty() {
        let _ = remove(&path);
        let _ = std::fs::remove_dir(index);
    } else if private_directory(index).is_ok() {
        let _ = write_names(&path, &now);
    }
}

fn write_names(path: &Path, names: &BTreeSet<PluginName>) -> std::io::Result<()> {
    let partial = path.with_extension(format!("{}.partial", std::process::id()));
    let mut file = private_options()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&partial)?;
    file.write_all(&serde_json::to_vec(names)?)?;
    drop(file);
    std::fs::rename(&partial, path)
}
