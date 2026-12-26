//! What every document and wire shape is built from: strings held to a pattern,
//! facts with two sides, the version they are all at, and the moment. Pure.

use std::borrow::Cow;
use std::cmp::Ordering;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

/// The version every document is at.
pub const SCHEMA_VERSION: u64 = 1;

/// A document's `schema_version`: always [`SCHEMA_VERSION`], so a document of
/// another version is refused where it is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchemaVersion;

impl Serialize for SchemaVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(SCHEMA_VERSION)
    }
}

impl<'de> Deserialize<'de> for SchemaVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            SCHEMA_VERSION => Ok(SchemaVersion),
            other => Err(de::Error::custom(format!(
                "schema_version is {other}; only {SCHEMA_VERSION} is read here"
            ))),
        }
    }
}

impl JsonSchema for SchemaVersion {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "SchemaVersion".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "integer", "const": SCHEMA_VERSION})
    }
}

/// Read a key that must be written, `null` included: serde reads a missing
/// `Option` as `None` unless the field names its own reader.
pub(crate) fn written<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

/// A string held to one pattern, which is both its check and its JSON Schema.
/// Patterns keep to what `fancy-regex` and ECMA-262 read alike.
/// Its values compare as text; the `unordered` form leaves that to the type.
macro_rules! patterned {
    ($(#[doc = $doc:literal])+ $name:ident, $pattern:expr) => {
        $crate::domain::shapes::patterned!(
            unordered: #[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
            $(#[doc = $doc])+ $name, $pattern
        );
    };
    (
        unordered: $(#[derive($($derived:ident),+)])?
        $(#[doc = $doc:literal])+ $name:ident, $pattern:expr
    ) => {
        $(#[doc = $doc])+
        $(#[derive($($derived),+)])?
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> Result<Self, String> {
                static PATTERN: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
                    fancy_regex::Regex::new($pattern).expect("the pattern is a constant")
                });
                if PATTERN.is_match(&text).unwrap_or(false) {
                    Ok($name(text))
                } else {
                    Err(format!(
                        "{text:?} is no {}: it must match {}",
                        stringify!($name),
                        $pattern
                    ))
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }

        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "description": concat!($($doc, "\n"),+).trim().replace("\n ", "\n"),
                    "type": "string",
                    "pattern": $pattern
                })
            }
        }
    };
}

pub(crate) use patterned;

/// A fact with two sides, each named here and written as the JSON boolean the
/// documents give it.
macro_rules! flag {
    (
        $(#[doc = $doc:literal])+ $name:ident,
        true: $(#[doc = $yes_doc:literal])+ $yes:ident,
        false: $(#[doc = $no_doc:literal])+ $no:ident
    ) => {
        $(#[doc = $doc])+
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(from = "bool", into = "bool")]
        pub enum $name {
            $(#[doc = $yes_doc])+
            $yes,
            $(#[doc = $no_doc])+
            $no,
        }

        impl From<bool> for $name {
            fn from(flag: bool) -> Self {
                if flag { $name::$yes } else { $name::$no }
            }
        }

        impl From<$name> for bool {
            fn from(flag: $name) -> bool {
                matches!(flag, $name::$yes)
            }
        }

        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <bool as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
}

pub(crate) use flag;

patterned!(
    unordered:
    /// A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`).
    Timestamp,
    concat!(
        // A day its month has, 29 February only in a leap year.
        r"^(?:[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])",
        r"|(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|02-(?:0[1-9]|1[0-9]|2[0-8]))",
        r"|(?:[0-9]{2}(?:0[48]|[2468][048]|[13579][26])|(?:[02468][048]|[13579][26])00)-02-29)",
        r"T(?:[01][0-9]|2[0-3]):[0-5][0-9]:(?:[0-5][0-9]|60)(?:\.[0-9]+)?Z$"
    )
);

impl Timestamp {
    /// The moment as a text that sorts by time, one moment having one: `10Z` is
    /// `10.0Z` and comes before `10.5Z`, which the timestamps' own texts deny.
    pub(crate) fn sortable(&self) -> &str {
        let text = self.0.trim_end_matches('Z');
        match text.contains('.') {
            true => text.trim_end_matches('0').trim_end_matches('.'),
            false => text,
        }
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Self) -> bool {
        self.sortable() == other.sortable()
    }
}

impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sortable().cmp(other.sortable())
    }
}

impl std::hash::Hash for Timestamp {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.sortable().hash(state);
    }
}
