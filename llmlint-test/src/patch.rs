//! A commit's own change as the unified diff onevcs gives it, read for the
//! lines it shows, so a place can be held to it and its text quoted.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use crate::at::{At, Range};
use crate::documents::{Place, Position, Side};
use crate::names::RepoFile;

/// A commit's change.
#[derive(Debug, Clone)]
pub struct Patch {
    /// The diff, with a byte that is not UTF-8 shown as `�`.
    pub text: String,
    files: Vec<FileChange>,
}

/// One file of the change, on each side of it.
#[derive(Debug, Clone, Default)]
struct FileChange {
    before: Lines,
    after: Lines,
}

/// The lines of a file the diff shows on one side.
#[derive(Debug, Clone, Default)]
struct Lines {
    /// The file's name there; `None` where it does not exist.
    name: Option<String>,
    shown: BTreeMap<u64, Line>,
    /// The file's last line, where the diff shows it.
    last: Option<u64>,
}

#[derive(Debug, Clone)]
struct Line {
    text: String,
    kind: LineKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Changed,
    Context,
}

/// A place found in a change.
#[derive(Debug, Clone)]
pub struct Spot {
    /// The place, with the text that stands there.
    pub place: Place,
    range: Range,
    /// Every name the file has, on either side of a rename.
    names: Vec<String>,
}

impl Spot {
    /// Whether `cited`, a range of `file` llmlint named, touches a line here.
    pub fn holds(&self, file: &str, cited: Range) -> bool {
        // A judge may write `./src/a.rs`.
        let file = RepoFile::try_from(file).map_or_else(|_| file.to_string(), String::from);
        self.names.contains(&file) && self.range.shares_a_line(cited)
    }
}

/// How many unchanged lines the diff shows around a change, where the file has
/// them.
const CONTEXT: usize = 3;

impl FileChange {
    fn side(&self, side: Side) -> &Lines {
        match side {
            Side::After => &self.after,
            Side::Before => &self.before,
        }
    }
}

impl Lines {
    /// The changed lines' numbers, as ranges (`3-9, 12`).
    fn changed(&self) -> String {
        let mut ranges: Vec<(u64, u64)> = Vec::new();
        for (number, _) in self
            .shown
            .iter()
            .filter(|(_, line)| line.kind == LineKind::Changed)
        {
            match ranges.last_mut() {
                Some((_, last)) if *last + 1 == *number => *last = *number,
                _ => ranges.push((*number, *number)),
            }
        }
        ranges
            .iter()
            .map(|(first, last)| {
                if first == last {
                    first.to_string()
                } else {
                    format!("{first}-{last}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Patch {
    /// Read the diff `bytes`.
    pub fn read(bytes: &[u8]) -> Patch {
        static HUNK: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^@@ -([0-9]+)(?:,([0-9]+))? \+([0-9]+)(?:,([0-9]+))? @@")
                .expect("the pattern is a constant")
        });
        let text = String::from_utf8_lossy(bytes).into_owned();
        let mut files: Vec<FileChange> = Vec::new();
        let mut lines = text.split('\n');
        while let Some(line) = lines.next() {
            if line.starts_with("diff --git ") {
                files.push(FileChange::default());
                continue;
            }
            let Some(file) = files.last_mut() else {
                continue;
            };
            if let Some(name) = line.strip_prefix("--- ") {
                file.before.name = file_name(name, "a/");
            } else if let Some(name) = line.strip_prefix("+++ ") {
                file.after.name = file_name(name, "b/");
            } else if let Some(hunk) = HUNK.captures(line) {
                let number = |group: usize, absent: u64| {
                    hunk.get(group)
                        .map_or(Some(absent), |n| n.as_str().parse().ok())
                        .unwrap_or(absent)
                };
                let (mut before, mut after) = (number(1, 0), number(3, 0));
                let end = (before + number(2, 1), after + number(4, 1));
                let mut trailing = 0;
                // By the header's counts: a removed `-- x` reads as a file header.
                while (before, after) != end {
                    let Some(line) = lines.next() else { break };
                    let Some(mark) = line.chars().next() else {
                        break;
                    };
                    let shown = |kind| Line {
                        text: line[1..]
                            .strip_suffix('\r')
                            .unwrap_or(&line[1..])
                            .to_string(),
                        kind,
                    };
                    let kind = match mark {
                        ' ' => LineKind::Context,
                        '+' | '-' => LineKind::Changed,
                        // `\ No newline at end of file` is no line of either side.
                        _ => continue,
                    };
                    if mark != '+' {
                        file.before.shown.insert(before, shown(kind));
                        before += 1;
                    }
                    if mark != '-' {
                        file.after.shown.insert(after, shown(kind));
                        after += 1;
                    }
                    trailing = if kind == LineKind::Context {
                        trailing + 1
                    } else {
                        0
                    };
                }
                for side in [&mut file.before, &mut file.after] {
                    side.last = (trailing < CONTEXT)
                        .then(|| side.shown.keys().next_back().copied())
                        .flatten();
                }
            }
        }
        Patch { text, files }
    }

    /// Find the place `at` names, or say why the change does not hold it: every
    /// line of it must be shown, and one of them changed.
    pub fn find(&self, at: &At) -> Result<Spot, String> {
        let wanted = &*at.file;
        let when = match at.side {
            Side::After => "after",
            Side::Before => "before",
        };
        let named = |side: Side| {
            self.files
                .iter()
                .find(|file| file.side(side).name.as_deref() == Some(wanted))
        };
        let other = match at.side {
            Side::After => Side::Before,
            Side::Before => Side::After,
        };
        let file = named(at.side)
            .or_else(|| named(other))
            .ok_or_else(|| format!("the commit's change shows no line of {wanted}"))?;
        let lines = file.side(at.side);
        let changed = lines.changed();
        if changed.is_empty() {
            return Err(match at.side {
                Side::After => format!(
                    "the commit adds no line to {wanted}; name a line it removes with `side: \
                     before`"
                ),
                Side::Before => format!("the commit removes no line of {wanted}"),
            });
        }
        let (first, last) = (at.range.first_line(), at.range.last_line());
        let mut covered: Vec<&Line> = Vec::new();
        for number in first..=last {
            let line = lines.shown.get(&number).ok_or_else(|| match lines.last {
                Some(end) if number > end => {
                    format!("line {number} is past the end of {wanted}, which has {end} line(s) {when} the change")
                }
                _ => format!(
                    "line {number} of {wanted} is outside the commit's change, whose changed \
                     lines there are {changed}"
                ),
            })?;
            covered.push(line);
        }
        if covered.iter().all(|line| line.kind == LineKind::Context) {
            return Err(format!(
                "the commit leaves it unchanged, so it is outside the commit's change, whose \
                 changed lines there are {changed}"
            ));
        }
        let mut texts: Vec<String> = covered.iter().map(|line| line.text.clone()).collect();
        if let Some((start, end)) = at.range.columns() {
            for (number, column, line) in
                [(first, start, covered.first()), (last, end, covered.last())]
            {
                let length = line.map_or(0, |line| line.text.chars().count()) as u64;
                if column > length {
                    return Err(format!(
                        "character {column} is past the end of line {number} of {wanted}, which \
                         has {length} character(s)"
                    ));
                }
            }
            // The end first: on one line, cutting the start would move it.
            if let Some(line) = texts.last_mut() {
                *line = line.chars().take(end as usize).collect();
            }
            if let Some(line) = texts.first_mut() {
                *line = line.chars().skip(start as usize - 1).collect();
            }
        }
        let columns = at.range.columns();
        Ok(Spot {
            place: Place {
                path: at.file.clone(),
                start: Position {
                    line: first,
                    column: columns.map(|(start, _)| start),
                },
                end: Position {
                    line: last,
                    column: columns.map(|(_, end)| end),
                },
                side: at.side,
                text: texts.join("\n"),
            },
            range: at.range,
            names: [&file.before.name, &file.after.name]
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
        })
    }
}

/// The name a `---` or `+++` line gives, `None` for no file: a name holding a
/// space is followed by a tab, and one holding a byte the diff escapes is
/// quoted as a C string.
fn file_name(written: &str, prefix: &str) -> Option<String> {
    let written = written.strip_suffix('\t').unwrap_or(written);
    let name = match written
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        Some(quoted) => unescaped(quoted),
        None => written.to_string(),
    };
    name.strip_prefix(prefix).map(str::to_string)
}

fn unescaped(quoted: &str) -> String {
    let mut out: Vec<u8> = Vec::new();
    let mut bytes = quoted.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(high @ b'0'..=b'3') => {
                let mut digit = || bytes.next().map_or(0, |d| d.wrapping_sub(b'0') & 7);
                let (middle, low) = (digit(), digit());
                out.push((high - b'0') << 6 | middle << 3 | low);
            }
            Some(b'a') => out.push(0x07),
            Some(b'b') => out.push(0x08),
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'v') => out.push(0x0b),
            Some(b'f') => out.push(0x0c),
            Some(b'r') => out.push(b'\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
