//! Turning recorded facts into addresses a person can open. One answer asks a
//! [`LinkResolver`] once, with every address it could hold. Pure: what resolves
//! them is the caller's.

use std::collections::HashMap;

use super::documents::{
    CommitId, DiffFacts, FilePath, HistoryDiff, HistoryList, HistoryRule, HistoryRules, HistoryRun,
    RepositoryId, Revision, RuleDefinition, RuleSet, Source, Url,
};

/// An address asked for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkRequest {
    /// A file at a commit, branch or tag, and one of its lines (from 1).
    File {
        repository: String,
        revision: String,
        path: String,
        line: Option<u64>,
    },
    Commit {
        repository: String,
        commit: String,
    },
    /// The change between two commits.
    Compare {
        repository: String,
        base: String,
        head: String,
    },
}

/// Why an answer has no links, as a sentence for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinksUnavailable(pub String);

impl std::fmt::Display for LinksUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Turns facts into addresses.
pub trait LinkResolver {
    /// The address of each request, in order, `None` where there is none (a host
    /// with no known web pages). An error leaves the whole answer without links.
    fn resolve(
        &self,
        requests: &[LinkRequest],
    ) -> std::result::Result<Vec<Option<Url>>, LinksUnavailable>;
}

/// Resolves nothing: every address stays `null`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoLinks;

impl LinkResolver for NoLinks {
    fn resolve(
        &self,
        requests: &[LinkRequest],
    ) -> std::result::Result<Vec<Option<Url>>, LinksUnavailable> {
        Ok(vec![None; requests.len()])
    }
}

type Visit<'a> = dyn FnMut(LinkRequest) -> Option<Url> + 'a;

/// A document with addresses in it.
pub(crate) trait Linked {
    /// Set every address to what `visit` gives for it.
    fn visit_links(&mut self, visit: &mut Visit);
}

/// Fill `document`'s addresses through one call of `resolver`, or none when it
/// has no address to ask for.
pub(crate) fn link(
    document: &mut impl Linked,
    resolver: &dyn LinkResolver,
) -> Option<LinksUnavailable> {
    let mut requests: Vec<LinkRequest> = Vec::new();
    let mut seen: HashMap<LinkRequest, usize> = HashMap::new();
    document.visit_links(&mut |request| {
        seen.entry(request).or_insert_with_key(|request| {
            requests.push(request.clone());
            requests.len() - 1
        });
        None
    });
    if requests.is_empty() {
        return None;
    }
    match resolver.resolve(&requests) {
        Ok(urls) if urls.len() == requests.len() => {
            document.visit_links(&mut |request| urls[seen[&request]].clone());
            None
        }
        Ok(urls) => Some(LinksUnavailable(format!(
            "{} addresses were asked for and {} came back",
            requests.len(),
            urls.len()
        ))),
        Err(unavailable) => Some(unavailable),
    }
}

fn file_link(source: &Source, line: Option<u64>, visit: &mut Visit) -> Option<Url> {
    let (repository, path, revision): (&RepositoryId, &FilePath, &Revision) = (
        source.repository.as_ref()?,
        source.path.as_ref()?,
        source.r#ref.as_ref()?,
    );
    visit(LinkRequest::File {
        repository: repository.as_str().to_string(),
        revision: revision.as_str().to_string(),
        path: path.as_str().to_string(),
        line,
    })
}

fn visit_diff(repository: Option<&RepositoryId>, diff: &mut DiffFacts, visit: &mut Visit) {
    let Some(repository) = repository.map(|r| r.as_str().to_string()) else {
        return;
    };
    let mut commit = |at: &Option<CommitId>| {
        at.as_ref().and_then(|commit| {
            visit(LinkRequest::Commit {
                repository: repository.clone(),
                commit: commit.as_str().to_string(),
            })
        })
    };
    diff.base_url = commit(&diff.base);
    diff.head_url = commit(&diff.head);
    if let (Some(base), Some(head)) = (&diff.base, &diff.head) {
        diff.compare_url = visit(LinkRequest::Compare {
            repository,
            base: base.as_str().to_string(),
            head: head.as_str().to_string(),
        });
    }
}

impl Linked for Source {
    fn visit_links(&mut self, visit: &mut Visit) {
        self.url = file_link(self, None, visit);
    }
}

impl Linked for RuleDefinition {
    fn visit_links(&mut self, visit: &mut Visit) {
        self.source.visit_links(visit);
        self.url = self
            .line
            .and_then(|line| file_link(&self.source, Some(line), visit));
        for change in &mut self.overrides {
            change.source.visit_links(visit);
            change.url = change
                .line
                .and_then(|line| file_link(&change.source, Some(line), visit));
        }
    }
}

impl Linked for RuleSet {
    fn visit_links(&mut self, visit: &mut Visit) {
        for source in &mut self.sources {
            source.visit_links(visit);
        }
        for rule in &mut self.rules {
            rule.visit_links(visit);
        }
    }
}

impl Linked for HistoryList {
    fn visit_links(&mut self, visit: &mut Visit) {
        for row in &mut self.rows {
            if let Some(diff) = &mut row.diff {
                visit_diff(row.repository.as_ref(), diff, visit);
            }
        }
    }
}

impl Linked for HistoryRun {
    fn visit_links(&mut self, visit: &mut Visit) {
        if let Some(diff) = &mut self.row.diff {
            visit_diff(self.row.repository.as_ref(), diff, visit);
        }
        if let Some(rule_set) = &mut self.rule_set {
            rule_set.visit_links(visit);
        }
    }
}

/// A `history-diff`, which names no repository itself.
pub(crate) struct DiffOf<'a>(pub Option<&'a RepositoryId>, pub &'a mut HistoryDiff);

impl Linked for DiffOf<'_> {
    fn visit_links(&mut self, visit: &mut Visit) {
        if let Some(diff) = &mut self.1.diff {
            visit_diff(self.0, diff, visit);
        }
    }
}

impl Linked for HistoryRules {
    fn visit_links(&mut self, visit: &mut Visit) {
        for source in &mut self.sources {
            source.source.visit_links(visit);
        }
        for row in &mut self.rows {
            row.definition.visit_links(visit);
        }
    }
}

impl Linked for HistoryRule {
    fn visit_links(&mut self, visit: &mut Visit) {
        self.definition.visit_links(visit);
        for evaluation in &mut self.evaluations {
            if let Some(diff) = &mut evaluation.diff {
                visit_diff(evaluation.repository.as_ref(), diff, visit);
            }
        }
    }
}
