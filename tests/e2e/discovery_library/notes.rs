//! A program of somebody else's: it keeps notes other programs give it, through
//! nothing of llmlint's but its public `discovery` module.
//!
//! `notes <index> <plugin entry as JSON>... <verb>`, where the verb is `refresh`,
//! `show`, `read:<name>`, `read-as-list:<name>`, `read-no-object:<name>` or
//! `forget:<name>`; it prints JSON.

use std::error::Error;
use std::path::Path;
use std::time::Duration;

use llmlint::discovery::{Discovered, DiscoveryPlugin, Invalid, Limits, PluginName, Sources};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// What a plugin of this program's gives.
#[derive(Serialize, Deserialize)]
struct Notes {
    notes: Vec<Note>,
}

#[derive(Serialize, Deserialize)]
struct Note {
    title: String,
}

impl Discovered for Notes {
    fn check(&self) -> Result<(), Invalid> {
        match self.notes.iter().all(|note| !note.title.is_empty()) {
            true => Ok(()),
            false => Err(Invalid("a note has no title".to_string())),
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [index, entries @ .., verb] = &arguments[..] else {
        return Err("give an index, plugins and a verb".into());
    };
    let plugins = entries
        .iter()
        .map(|entry| serde_json::from_str(entry))
        .collect::<Result<Vec<DiscoveryPlugin>, _>>()?;
    let sources = Sources::<Notes>::open(Path::new(index), plugins)?.with_limits(Limits {
        request: Duration::from_secs(5),
        refresh: Duration::from_secs(10),
    });
    let said = match verb.split_once(':') {
        None if verb == "refresh" => json!(sources.refresh(None)),
        None if verb == "show" => json!({
            "states": sources.states(),
            "indexed": sources.indexed()?,
            "bytes": sources.bytes(),
        }),
        Some((how, name)) => {
            let name = PluginName::try_from(name.to_string())?;
            let request = json!({"request": "whole-note", "title": "one"});
            match how {
                "refresh" => json!(sources.refresh(Some(&name))),
                "read" => answer(sources.read::<Value>(&name, &request)),
                "read-as-list" => answer(sources.read::<Vec<Note>>(&name, &request)),
                "read-no-object" => answer(sources.read::<Value>(&name, &json!(["one"]))),
                "forget" => json!(sources.forget(&name).is_ok()),
                _ => return Err(format!("no verb {verb:?}").into()),
            }
        }
        None => return Err(format!("no verb {verb:?}").into()),
    };
    println!("{said}");
    Ok(())
}

fn answer<T: Serialize>(read: Result<T, llmlint::discovery::Unread>) -> Value {
    match read {
        Ok(answer) => json!({"answer": answer}),
        Err(why) => json!({"unread": why.reason}),
    }
}
