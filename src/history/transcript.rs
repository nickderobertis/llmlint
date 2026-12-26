//! Reading the conversation behind a verdict from the harness that held it.

use serde_json::Value;

use super::documents::{Conversation, Unavailable};

/// Fetches what a harness's own history holds of a session. llmlint keeps no copy.
pub trait ConversationReader {
    /// The session's records in file order, untouched. Never empty: a session that
    /// holds none is [`Unavailable::Unreadable`].
    fn records(&self, conversation: &Conversation) -> std::result::Result<Vec<Value>, Unavailable>;

    /// The session as the harness's history writes it for a person.
    fn text(&self, conversation: &Conversation) -> std::result::Result<String, Unavailable>;
}
