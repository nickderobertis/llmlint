//! Which repository, file and wording something recorded is about: the ids that
//! let two repositories using one rule share its history. Pure.

use ring::digest::{digest, SHA256};
use serde_json::json;

use super::documents::{Digest, FilePath, RepositoryId, Revision, RuleId, SourceId};
use crate::domain::config::Relevance;

/// The hosted repository a git remote address names, as `host/owner/name`, with
/// any credential, query and `.git` dropped. `None` for an address that names no
/// host (a path on this machine).
pub fn repository_of(address: &str) -> Option<RepositoryId> {
    let address = address.trim();
    let (host, path) = match address.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/')?;
            (host_of(scheme, authority)?, path)
        }
        None => {
            // git's scp-like form, `[user@]host:path`; one letter is a drive.
            let (authority, path) = address.split_once(':')?;
            if authority.contains(['/', '\\']) || authority.len() < 2 {
                return None;
            }
            (host_of("ssh", authority)?, path)
        }
    };
    let path = path.split(['?', '#']).next()?.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if path.split('/').any(str::is_empty) {
        return None;
    }
    RepositoryId::try_from(format!("{host}/{path}")).ok()
}

/// The host of a URL's authority, without its credential, and without its port
/// where that is the scheme's own or, for ssh, one no web page is served on.
fn host_of(scheme: &str, authority: &str) -> Option<String> {
    let host = authority.rsplit('@').next()?.to_ascii_lowercase();
    let host = match scheme.to_ascii_lowercase().as_str() {
        "https" => host.strip_suffix(":443").unwrap_or(&host).to_string(),
        "http" => host.strip_suffix(":80").unwrap_or(&host).to_string(),
        "ssh" | "git" | "git+ssh" | "ssh+git" => host.split(':').next()?.to_string(),
        _ => return None,
    };
    (!host.is_empty()).then_some(host)
}

/// A file in a hosted repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedFile {
    pub repository: RepositoryId,
    pub path: FilePath,
    pub revision: Revision,
}

/// The file in a hosted repository that a plugin address reads, for the
/// addresses code hosts serve files at: `raw.githubusercontent.com/<owner>/<name>/<ref>/<path>`,
/// `<repository>/raw/<ref>/<path>` (GitHub, Gitea with its `branch`, `tag` or
/// `commit` before the ref) and `<repository>/-/raw/<ref>/<path>` (GitLab).
pub fn hosted_file(address: &str) -> Option<HostedFile> {
    let (scheme, rest) = address.split_once("://")?;
    let (authority, path) = rest.split_once('/')?;
    let host = host_of(scheme, authority)?;
    let path = path.split(['?', '#']).next()?;
    let segments: Vec<&str> = path.split('/').collect();
    if segments.iter().any(|s| s.is_empty()) {
        return None;
    }
    let (host, project, file) = if host == "raw.githubusercontent.com" {
        (
            "github.com".to_string(),
            segments.get(..2)?,
            segments.get(2..)?,
        )
    } else if let Some(at) = segments.windows(2).position(|w| w == ["-", "raw"]) {
        (host, &segments[..at], &segments[at + 2..])
    } else if segments.get(2) == Some(&"raw") {
        (host, &segments[..2], &segments[3..])
    } else {
        return None;
    };
    let file = match file {
        ["refs", "heads" | "tags", rest @ ..] => rest,
        ["branch" | "tag" | "commit", rest @ ..] if host != "github.com" && rest.len() > 1 => rest,
        file => file,
    };
    let (revision, path) = file.split_first()?;
    Some(HostedFile {
        repository: RepositoryId::try_from(format!("{host}/{}", project.join("/"))).ok()?,
        path: FilePath::try_from(path.join("/")).ok()?,
        revision: Revision::try_from(revision.to_string()).ok()?,
    })
}

/// The id of the file at `path` in `repository`.
pub fn hosted_source(repository: &RepositoryId, path: &FilePath) -> Option<SourceId> {
    SourceId::try_from(format!("{}/{}", repository.as_str(), path.as_str())).ok()
}

/// The id of a plugin address that names no hosted repository: the address, with
/// any credential dropped.
pub fn address_source(address: &str) -> Option<SourceId> {
    let (scheme, rest) = address.split_once("://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next()?;
    SourceId::try_from(format!("{scheme}://{host}/{path}")).ok()
}

/// The id of a rule: its source's, `#`, and its name.
pub fn rule_id(source: &SourceId, name: &str) -> Option<RuleId> {
    RuleId::try_from(format!("{}#{name}", source.as_str())).ok()
}

/// The digest of what a judge is told of a rule: its description, and the
/// condition it decides first.
pub fn wording_digest(description: &str, relevance: &Relevance) -> Digest {
    let told = json!({"description": description, "relevance": relevance});
    Digest::try_from(sha256(told.to_string().as_bytes()))
        .expect("a SHA-256 in hexadecimal is a digest")
}

/// The SHA-256 of `bytes`, in lowercase hexadecimal.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_a_remote_is_one_repository_without_its_credential() {
        for address in [
            "https://github.example.com/acme/billing",
            "https://user:s3cret@github.example.com/acme/billing.git",
            "https://GitHub.example.com:443/acme/billing.git/",
            "https://github.example.com/acme/billing.git?token=s3cret",
            "ssh://git@github.example.com:2222/acme/billing.git",
            "git@github.example.com:acme/billing.git",
            "github.example.com:/acme/billing",
        ] {
            let repository = repository_of(address).unwrap_or_else(|| panic!("{address}"));
            assert_eq!(
                repository.as_str(),
                "github.example.com/acme/billing",
                "{address}"
            );
        }
        let ported = repository_of("http://127.0.0.1:8080/acme/billing.git").unwrap();
        assert_eq!(ported.as_str(), "127.0.0.1:8080/acme/billing");
        let nested = repository_of("git@git.example.com:a/b/billing.git").unwrap();
        assert_eq!(nested.as_str(), "git.example.com/a/b/billing");
        for address in [
            "/srv/example/billing.git",
            "../billing",
            r"C:\example\billing",
            "file:///srv/example/acme/billing",
            "https://github.example.com/billing",
            "",
        ] {
            assert_eq!(repository_of(address), None, "{address}");
        }
    }

    #[test]
    fn a_plugin_address_names_the_file_a_checkout_has() {
        for (address, id, revision) in [
            (
                "https://raw.githubusercontent.com/acme/shared-rules/v2.1.0/rules/shared.yml",
                "github.com/acme/shared-rules/rules/shared.yml",
                "v2.1.0",
            ),
            (
                "https://raw.githubusercontent.com/acme/shared-rules/refs/heads/main/a.yml",
                "github.com/acme/shared-rules/a.yml",
                "main",
            ),
            (
                "https://u:p@github.example.com/acme/shared-rules/raw/main/rules/shared.yml",
                "github.example.com/acme/shared-rules/rules/shared.yml",
                "main",
            ),
            (
                "https://gitea.example.com/acme/shared-rules/raw/tag/v2/rules/shared.yml",
                "gitea.example.com/acme/shared-rules/rules/shared.yml",
                "v2",
            ),
            (
                "https://git.example.com/a/b/shared-rules/-/raw/main/rules/shared.yml?x=1",
                "git.example.com/a/b/shared-rules/rules/shared.yml",
                "main",
            ),
        ] {
            let file = hosted_file(address).unwrap_or_else(|| panic!("{address}"));
            let source = hosted_source(&file.repository, &file.path).unwrap();
            assert_eq!(source.as_str(), id, "{address}");
            assert_eq!(file.revision.as_str(), revision, "{address}");
        }
        for address in [
            "https://rules.example.com/shared.yml",
            "https://raw.githubusercontent.com/acme/shared-rules",
            "file:///srv/example/shared.yml",
        ] {
            assert_eq!(hosted_file(address), None, "{address}");
        }
        assert_eq!(
            address_source("https://u:p@rules.example.com/shared.yml")
                .unwrap()
                .as_str(),
            "https://rules.example.com/shared.yml"
        );
    }

    #[test]
    fn a_wording_is_its_description_and_its_condition() {
        let digest = |text: &str, relevance: Relevance| wording_digest(text, &relevance);
        let always = digest("It holds.", Relevance::Always(true));
        assert_eq!(always, digest("It holds.", Relevance::Always(true)));
        assert_ne!(always, digest("It held.", Relevance::Always(true)));
        assert_ne!(always, digest("It holds.", Relevance::When("ever".into())));
    }
}
