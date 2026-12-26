//! The [`ConversationReader`] that asks oneharness, which keeps every transcript.

use std::process::Stdio;

use serde_json::Value;

use crate::history::documents::{Conversation, Unavailable};
use crate::history::transcript::ConversationReader;
use crate::io::oneharness::Client;

/// Reads a session with `oneharness history show`, which opens one of any age by
/// its name.
pub struct Oneharness {
    client: Client,
}

/// How `oneharness history show` writes a session.
#[derive(Debug, Clone, Copy)]
enum Format {
    Json,
    Text,
}

impl Format {
    fn as_str(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Text => "text",
        }
    }
}

/// What oneharness says of a session it has no file for.
const NO_SESSION: &str = "no matching history session found";

impl Oneharness {
    /// With the oneharness at `bin`, else the one judging would find.
    pub fn new(bin: Option<&str>) -> Self {
        Oneharness {
            client: Client::new(bin),
        }
    }

    fn show(
        &self,
        conversation: &Conversation,
        format: Format,
    ) -> std::result::Result<Vec<u8>, Unavailable> {
        let (Some(session), Some(project), Some(directory)) = (
            &conversation.session,
            &conversation.project,
            &conversation.history_dir,
        ) else {
            return Err(Unavailable::NotRecorded);
        };
        let output = std::process::Command::new(&self.client.bin)
            .args(["history", "show", session.as_str()])
            .args(["--project", project.as_str()])
            .args(["--history-dir", directory.as_str()])
            .args(["--format", format.as_str()])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| {
                eprintln!(
                    "llmlint: warning: could not run {} to read the conversation: {e}; install \
                     oneharness, or name it with LLMLINT_ONEHARNESS_BIN",
                    self.client.bin.display()
                );
                Unavailable::Unreadable
            })?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        let said = String::from_utf8_lossy(&output.stderr);
        if said.contains(NO_SESSION) {
            return Err(Unavailable::Missing);
        }
        eprintln!("llmlint: warning: {}", said.trim());
        Err(Unavailable::Unreadable)
    }
}

impl ConversationReader for Oneharness {
    fn records(&self, conversation: &Conversation) -> std::result::Result<Vec<Value>, Unavailable> {
        let records: Vec<Value> = serde_json::from_slice(&self.show(conversation, Format::Json)?)
            .map_err(|_| Unavailable::Unreadable)?;
        // A session is recorded with its first record, so one with none is damaged; and
        // a record is an object, whatever it holds.
        if records.is_empty() || !records.iter().all(Value::is_object) {
            return Err(Unavailable::Unreadable);
        }
        Ok(records)
    }

    fn text(&self, conversation: &Conversation) -> std::result::Result<String, Unavailable> {
        // The text of a damaged session only says that it has no records.
        self.records(conversation)?;
        let text = self.show(conversation, Format::Text)?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}
