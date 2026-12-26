//! A place in a commit's change, as an `at` expectation writes it: a file, a
//! range in it, and the side of the change the range counts lines on.

use std::borrow::Cow;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::LazyLock;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::documents::{Place, Side};
use crate::names::RepoFile;

/// Where in the case's commit a rule's verdict must point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct At {
    /// The file, by its name on `side`.
    pub file: RepoFile,
    /// The part of it: a line (`48`), lines (`45-48`), or characters
    /// (`48:14-27` within one line, `48:14-49:6` across lines), counted from 1
    /// with both ends included. It may not end before it starts.
    pub range: Range,
    /// The side of the change the range is on: `before` names removed lines.
    #[serde(default, skip_serializing_if = "is_after")]
    pub side: Side,
}

fn is_after(side: &Side) -> bool {
    *side == Side::After
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}{}", self.file, self.range, suffix(self.side))
    }
}

/// A place reads as the [`At`] that names it.
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (start, end) = (self.start, self.end);
        write!(f, "{}:{}", self.path, start.line)?;
        if let Some(column) = start.column {
            write!(f, ":{column}")?;
        }
        match end.column {
            Some(column) if start.line == end.line => write!(f, "-{column}")?,
            Some(column) => write!(f, "-{}:{column}", end.line)?,
            None if start.line == end.line => {}
            None => write!(f, "-{}", end.line)?,
        }
        f.write_str(suffix(self.side))
    }
}

fn suffix(side: Side) -> &'static str {
    match side {
        Side::After => "",
        Side::Before => " before the change",
    }
}

/// Whole lines, or characters: counted from 1, both ends included, never
/// ending before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range(Span);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Span {
    Lines(NonZeroU64, NonZeroU64),
    Characters(Point, Point),
}

/// A line, then a character of it.
type Point = (NonZeroU64, NonZeroU64);

impl Range {
    /// Lines `first` to `last`; `None` when `last` comes before `first`.
    pub fn lines(first: NonZeroU64, last: NonZeroU64) -> Option<Range> {
        (first <= last).then_some(Range(Span::Lines(first, last)))
    }

    /// The first line it touches.
    pub fn first_line(self) -> u64 {
        match self.0 {
            Span::Lines(first, _) | Span::Characters((first, _), _) => first.get(),
        }
    }

    /// The last line it touches.
    pub fn last_line(self) -> u64 {
        match self.0 {
            Span::Lines(_, last) | Span::Characters(_, (last, _)) => last.get(),
        }
    }

    /// The first character on the first line and the last on the last; `None`
    /// for whole lines.
    pub fn columns(self) -> Option<(u64, u64)> {
        match self.0 {
            Span::Lines(..) => None,
            Span::Characters((_, first), (_, last)) => Some((first.get(), last.get())),
        }
    }

    /// Whether the two touch a line in common.
    pub fn shares_a_line(self, other: Range) -> bool {
        self.first_line() <= other.last_line() && other.first_line() <= self.last_line()
    }
}

const PATTERN: &str = concat!(
    r"^(?:(?<line>[1-9][0-9]*)(?:-(?<last>[1-9][0-9]*))?",
    r"|(?<from>[1-9][0-9]*):(?<start>[1-9][0-9]*)-(?:(?<to>[1-9][0-9]*):)?(?<end>[1-9][0-9]*))$"
);

impl TryFrom<&str> for Range {
    type Error = String;

    fn try_from(text: &str) -> Result<Self, String> {
        static REGEX: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(PATTERN).expect("the pattern is a constant"));
        let refuse = || {
            format!(
                "{text:?} is not a range: a line (`48`), lines (`45-48`) or characters \
                 (`48:14-27`, `48:14-49:6`), each counted from 1"
            )
        };
        let parts = REGEX.captures(text).ok_or_else(refuse)?;
        // A number the pattern took fails to parse only past what fits.
        let number = |name: &str| -> Result<Option<NonZeroU64>, String> {
            parts
                .name(name)
                .map(|n| n.as_str().parse().map_err(|_| refuse()))
                .transpose()
        };
        let need = |name: &str| number(name)?.ok_or_else(refuse);
        let range = match number("line")? {
            Some(line) => Range::lines(line, number("last")?.unwrap_or(line)),
            None => {
                let start = (need("from")?, need("start")?);
                let end = (number("to")?.unwrap_or(start.0), need("end")?);
                (start <= end).then_some(Range(Span::Characters(start, end)))
            }
        };
        range.ok_or_else(|| format!("range {text:?} ends before it starts"))
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Span::Lines(first, last) if first == last => write!(f, "{first}"),
            Span::Lines(first, last) => write!(f, "{first}-{last}"),
            Span::Characters((line, start), (last, end)) if line == last => {
                write!(f, "{line}:{start}-{end}")
            }
            Span::Characters((line, start), (last, end)) => {
                write!(f, "{line}:{start}-{last}:{end}")
            }
        }
    }
}

impl Serialize for Range {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Range {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // YAML reads an unquoted `range: 48` as a number.
        #[derive(Deserialize)]
        #[serde(
            untagged,
            expecting = "a range is a line number or text such as `48:14-27`"
        )]
        enum Written {
            Line(u64),
            Text(String),
        }
        let text = match Written::deserialize(deserializer)? {
            Written::Line(line) => line.to_string(),
            Written::Text(text) => text,
        };
        Range::try_from(text.as_str()).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Range {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Range".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        // ECMA-262 has named groups too, but a reader of the schema needs none.
        let unnamed = regex::Regex::new(r"\?<[a-z]+>")
            .expect("the pattern is a constant")
            .replace_all(PATTERN, "")
            .into_owned();
        json_schema!({
            "anyOf": [
                {"type": "integer", "minimum": 1},
                {"type": "string", "pattern": unnamed}
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_written_as_it_was_read() {
        for text in ["48", "45-48", "48:14-27", "48:14-49:6", "7:3-3"] {
            assert_eq!(Range::try_from(text).unwrap().to_string(), text);
        }
        assert_eq!(Range::try_from("4-4").unwrap().to_string(), "4");
        let line: Range = serde_json::from_str("48").unwrap();
        assert_eq!(line, Range::try_from("48").unwrap());
    }

    #[test]
    fn what_is_no_range_is_refused_by_the_type_and_its_schema() {
        let schema = serde_json::to_value(schemars::schema_for!(Range)).unwrap();
        for bad in [
            "",
            "0",
            "4-",
            "a",
            "4:0-3",
            "4:3",
            "4-5:6",
            "4:1-2:3:4",
            " 4",
        ] {
            let error = Range::try_from(bad).unwrap_err();
            assert!(error.contains("is not a range"), "{bad:?}: {error}");
            assert!(
                !jsonschema::is_valid(&schema, &serde_json::json!(bad)),
                "{bad:?}"
            );
        }
        for good in ["48", "45-48", "48:14-27", "48:14-49:6"] {
            assert!(
                jsonschema::is_valid(&schema, &serde_json::json!(good)),
                "{good:?}"
            );
        }
        for reversed in ["5-4", "4:9-8", "5:1-4:9"] {
            let error = Range::try_from(reversed).unwrap_err();
            assert!(error.contains("ends before it starts"), "{error}");
        }
        assert!(Range::try_from("99999999999999999999999").is_err());
    }
}
