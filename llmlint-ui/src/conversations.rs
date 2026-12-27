//! Reading a conversation from oneharness's own history, with the library behind its
//! command: only the session a recorded run names, in the store that run names.

use std::path::Path;

use llmlint::history::documents::{Conversation, Unavailable};
use llmlint::history::transcript::ConversationReader;
use oneharness_core::domain::history::project_slug;
use oneharness_core::io::history::{find_session_path, read_session_display};
use serde_json::Value;

pub(crate) struct Sessions;

impl ConversationReader for Sessions {
    fn records(&self, conversation: &Conversation) -> Result<Vec<Value>, Unavailable> {
        let (Some(session), Some(project), Some(directory)) = (
            &conversation.session,
            &conversation.project,
            &conversation.history_dir,
        ) else {
            return Err(Unavailable::NotRecorded);
        };
        let project = project_slug(project.as_str());
        let store = Path::new(directory.as_str());
        let file = find_session_path(store, Some(&project), session.as_str())
            .map_err(|_| Unavailable::Unreadable)?
            .ok_or(Unavailable::Missing)?;
        let entries = read_session_display(&file).map_err(|_| Unavailable::Unreadable)?;
        let records = entries.iter().map(serde_json::to_value);
        let records: Vec<Value> = records
            .collect::<Result<_, _>>()
            .map_err(|_| Unavailable::Unreadable)?;
        // A session is recorded with its first record, so one with none is damaged.
        match records.is_empty() {
            true => Err(Unavailable::Unreadable),
            false => Ok(records),
        }
    }

    /// No route gives a conversation as text.
    fn text(&self, _: &Conversation) -> Result<String, Unavailable> {
        Err(Unavailable::Unreadable)
    }
}
