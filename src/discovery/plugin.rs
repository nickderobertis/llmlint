//! An entry that registers a program, and the one place such an entry is read and
//! refused, wherever it was written. No message here repeats what an entry holds
//! but a name, since a person may write a credential where a variable's name goes.

use std::borrow::Cow;
use std::path::{Component, Path};

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use super::envelope::{DiscoveryName, VariableName};

/// The name a plugin is registered under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PluginName(String);

/// What a name before a colon already means in an id: this machine, or an address.
const TAKEN: &[&str] = &["local", "http", "https", "file"];

impl PluginName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PluginName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        let spelled = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if name.is_empty() || !name.chars().all(spelled) {
            return Err(format!(
                "{name:?} is no plugin's name: use lower-case letters, digits and dashes"
            ));
        }
        if name == "local" {
            return Err(
                "a plugin cannot be named `local`, which is this machine's own history".to_string(),
            );
        }
        if TAKEN.contains(&name.as_str()) {
            return Err(format!(
                "a plugin cannot be named `{name}`: its ids would read as addresses"
            ));
        }
        if name.len() == 1 && name.chars().all(|c| c.is_ascii_lowercase()) {
            return Err(format!(
                "a plugin cannot be named `{name}`: one letter reads as a Windows drive"
            ));
        }
        Ok(PluginName(name))
    }
}

impl From<PluginName> for String {
    fn from(name: PluginName) -> String {
        name.0
    }
}

impl From<PluginName> for DiscoveryName {
    fn from(name: PluginName) -> DiscoveryName {
        DiscoveryName::try_from(name.0).expect("a plugin's name is one line of text")
    }
}

impl std::fmt::Display for PluginName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl JsonSchema for PluginName {
    fn schema_name() -> Cow<'static, str> {
        "PluginName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let mut taken = TAKEN.to_vec();
        taken.sort_unstable();
        json_schema!({
            "description": "The name a discovery plugin is registered under: lower-case letters, \
                            digits and dashes, unlike any other's, and nothing its ids would be \
                            misread by (`local`, `http`, `https`, `file`, one letter).",
            "type": "string",
            "pattern": "^[a-z0-9-]+$",
            "not": {"anyOf": [{"enum": taken}, {"pattern": "^[a-z]$"}]}
        })
    }
}

// llmlint: ignore-block[invalid_states_unrepresentable] these three public fields are a contract shared with the programs being written against it; `Sources::open` refuses an entry no reader checked, before anything is started
/// One registered discovery plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DiscoveryPlugin {
    pub name: PluginName,
    /// The program and its arguments, run with no shell. The program is a name on
    /// `PATH` or an absolute path.
    #[schemars(length(min = 1))]
    pub command: Vec<String>,
    /// The names of the environment variables it may see, never their values.
    #[schemars(default, with = "Vec<VariableName>")]
    pub env: Vec<String>,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

// By hand, since a derived reader's errors repeat the text they refuse.
impl<'de> Deserialize<'de> for DiscoveryPlugin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Object(entry) => read(entry).map_err(de::Error::custom),
            _ => Err(de::Error::custom(
                "an entry holds `name`, `command` and, where it needs any, `env`",
            )),
        }
    }
}

fn read(mut entry: Map<String, Value>) -> Result<DiscoveryPlugin, String> {
    let name = match entry.shift_remove("name") {
        Some(Value::String(name)) => PluginName::try_from(name)?,
        Some(_) => return Err("`name` must be text".to_string()),
        None => return Err("an entry needs a `name`".to_string()),
    };
    let texts = |member: Option<Value>| -> Option<Vec<String>> {
        let Some(Value::Array(items)) = member else {
            return None;
        };
        let text = |item| match item {
            Value::String(text) => Some(text),
            _ => None,
        };
        items.into_iter().map(text).collect()
    };
    let command = texts(entry.shift_remove("command")).ok_or_else(|| {
        format!("`command` of {name} must be a list of texts: the program, then its arguments")
    })?;
    let env = match entry.shift_remove("env") {
        None => Vec::new(),
        env => texts(env)
            .ok_or_else(|| format!("`env` of {name} must be a list of variables' names"))?,
    };
    if let Some(unknown) = entry.keys().next() {
        return Err(format!(
            "{name} has a member {unknown:?}; an entry holds `name`, `command` and `env`"
        ));
    }
    let plugin = DiscoveryPlugin { name, command, env };
    plugin.check()?;
    Ok(plugin)
}

impl DiscoveryPlugin {
    fn check(&self) -> Result<(), String> {
        let name = &self.name;
        let Some(program) = self.command.first().filter(|p| !p.is_empty()) else {
            return Err(format!("`command` of {name} names no program"));
        };
        let program = Path::new(program);
        let bare = matches!(
            program.components().collect::<Vec<_>>()[..],
            [Component::Normal(only)] if only == program.as_os_str()
        );
        // What a relative path leads to would depend on where the caller stands.
        if !bare && !program.is_absolute() {
            return Err(format!(
                "the program of {name} must be an absolute path or a name on PATH (`~` and \
                 variables are not expanded)"
            ));
        }
        if self.command.iter().any(|argument| argument.contains('\0')) {
            return Err(format!("`command` of {name} holds a NUL character"));
        }
        for (at, variable) in self.env.iter().enumerate() {
            if VariableName::try_from(variable.clone()).is_err() {
                return Err(format!(
                    "`env` of {name} holds no variable's name at place {}; give names alone, \
                     never a value",
                    at + 1
                ));
            }
        }
        Ok(())
    }
}

/// Refuse a list no refresh could tell apart, or an entry built without being read.
pub(crate) fn check(plugins: &[DiscoveryPlugin]) -> Result<(), String> {
    for (at, plugin) in plugins.iter().enumerate() {
        plugin.check()?;
        if plugins[..at].iter().any(|other| other.name == plugin.name) {
            return Err(format!("two plugins are named {}", plugin.name));
        }
    }
    Ok(())
}
