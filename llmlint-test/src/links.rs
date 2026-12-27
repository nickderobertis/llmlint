//! Where a person can read what a document names, built with
//! `onevcs::web_link` from recorded facts alone. `None` on a host with no known
//! pages.

use onevcs::{LinkAnswer, LinkRequest};

use crate::documents::{RepositoryId, Source, Url};
use crate::names::CommitId;

/// The page of `commit`.
pub(crate) fn commit(repository: &RepositoryId, commit: &CommitId) -> Option<Url> {
    page(&LinkRequest::Commit {
        repository: repository.as_str().to_string(),
        commit: commit.to_string(),
    })
}

/// The page of the file `source` is, at the revision it was read at, and there at
/// `line` when one is given.
pub(crate) fn file(source: &Source, line: Option<u64>) -> Option<Url> {
    let lines = match line {
        Some(line) => {
            let line = u32::try_from(line).ok()?;
            Some((line, line))
        }
        None => None,
    };
    page(&LinkRequest::File {
        repository: source.repository.as_ref()?.as_str().to_string(),
        revision: source.r#ref.as_ref()?.as_str().to_string(),
        path: source.path.as_ref()?.as_str().to_string(),
        lines,
    })
}

fn page(request: &LinkRequest) -> Option<Url> {
    match onevcs::web_link(request) {
        LinkAnswer::Linked { url } => Url::try_from(url).ok(),
        LinkAnswer::Unlinked { .. } => None,
    }
}
