//! Error type for failures that prevent llmlint from completing a lint run.
//!
//! These all map to process exit code `2` (usage / configuration / environment
//! faults). A lint that completes but finds violations is **not** an error — it
//! is returned as data and maps to exit code `1` (see [`crate::commands`]).

use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error(
        "no llmlint config found (looked for {names} from {dir} upward); \
         run `llmlint init` to create one"
    )]
    ConfigNotFound { names: String, dir: String },

    #[error("config {path}: {message}")]
    ConfigParse { path: String, message: String },

    #[error("invalid config: {0}")]
    InvalidConfig(String),

    #[error("{0}")]
    UnknownFilter(String),

    #[error("invalid plugin spec: {0}")]
    PluginSpec(String),

    #[error("plugin {url}: {message}")]
    PluginFetch { url: String, message: String },

    #[error(
        "plugin {url}: requested version {requested} but the config declares \
         version {declared}"
    )]
    PluginVersionMismatch {
        url: String,
        requested: String,
        declared: String,
    },

    #[error(
        "plugin {url}: requested version {requested} but the config declares \
         no version (add a top-level `version:` to the plugin config)"
    )]
    PluginMissingVersion { url: String, requested: String },

    #[error(
        "plugins nested too deep (exceeded the max depth of {max}); a config's \
         `plugins` pull in further configs transitively — check for an \
         unintended cycle or flatten the include graph"
    )]
    PluginDepthExceeded { max: usize },

    #[error("config already exists at {0}; pass --force to overwrite")]
    ConfigExists(PathBuf),

    #[error(
        "oneharness not found ({0}); install it \
         (https://github.com/nickderobertis/oneharness) or pass --oneharness-bin"
    )]
    OneharnessNotFound(String),

    #[error(
        "oneharness {found} is too old; llmlint requires oneharness >= {required} \
         for read-only mode (the agent reads but never edits files) and for \
         passing the system prompt by file (--system-file). Upgrade oneharness \
         (https://github.com/nickderobertis/oneharness)."
    )]
    OneharnessTooOld { found: String, required: String },

    #[error(
        "oneharness {found} is too old to layer {files} oneharness config files; \
         llmlint requires oneharness >= {required} to forward more than one \
         --config (each later file overriding the earlier ones). Upgrade \
         oneharness (https://github.com/nickderobertis/oneharness), or configure \
         a single oneharness config file."
    )]
    OneharnessTooOldForLayeredConfig {
        found: String,
        required: String,
        files: usize,
    },

    #[error(
        "oneharness {found} reports no `answer_settings` in `oneharness config`, so \
         `llmlint fingerprint --judgment` cannot tell which settings decide an answer; \
         it needs oneharness >= {required}. Upgrade oneharness \
         (https://github.com/nickderobertis/oneharness), or run `llmlint fingerprint` \
         without --judgment."
    )]
    OneharnessLacksAnswerSettings { found: String, required: String },

    #[error("oneharness run failed: {0}")]
    Oneharness(String),

    /// The oneharness configuration a judge would run under could not be read
    /// or resolved (`llmlint fingerprint`).
    #[error("harness configuration: {0}")]
    HarnessConfig(String),

    #[error(
        "harness {harness} deferred a tool call instead of executing it, so it \
         produced no verdict.\n{detail}\n\
         llmlint's judge reads the files it reviews, so it needs a harness that \
         executes tools inline. Run llmlint from a standalone shell or in CI, not \
         inside a bridged/managed session where builtin tools are deferred to a \
         controller. Verify with `llmlint doctor --probe`."
    )]
    ToolDeferred { harness: String, detail: String },

    #[error("diff ({backend}): {message}")]
    Diff { backend: String, message: String },

    #[error("{0}")]
    Io(String),

    #[error("template error: {0}")]
    Template(String),

    #[error(
        "invalid `llmlint: ignore` directive(s):\n{problems}\n\
         each must name specific configured rule(s) and a reason, e.g. \
         `// llmlint: ignore[rule_name] why it is safe here`{plugins}"
    )]
    IgnoreDirective {
        /// One line per structural problem, already file:line-prefixed.
        problems: String,
        /// Empty, or the loaded plugins and the version each resolved to —
        /// appended when a directive names a rule nothing declares, since a
        /// stale cached plugin is a likely cause (see
        /// [`crate::commands::ignores`]).
        plugins: String,
    },

    #[error(
        "versioned config file(s) changed without a version bump:\n{0}\n\
         bump each file's top-level `version:` so consumers pinning it (e.g. `@1`) \
         see the change"
    )]
    VersionBump(String),

    #[error("{0}")]
    ConfigPathNotFound(String),

    #[error("{0}")]
    History(String),

    /// History holds no such run, conversation or rule.
    #[error("{0}")]
    NotRecorded(String),

    /// An entry registering a discovery plugin that cannot be one. It repeats
    /// nothing the entry holds but a plugin's name, and says where it came from.
    #[error("invalid discovery plugin: {0}")]
    DiscoveryEntry(String),

    #[error(
        "config {config}: `history.discovery` belongs in the user-level config alone \
         (`.llmlint.yml` in your home directory). History covers every repository, and a \
         repository or a shared rule set must not name a program to run; move it there"
    )]
    DiscoveryMisplaced {
        /// The config holding it, with the line.
        config: String,
    },

    #[error("invalid environment variable {var}: {message}")]
    Env { var: String, message: String },

    /// A run label that breaks the label grammar ([`crate::domain::labels`]);
    /// `origin` names where it came from (`--label` or `LLMLINT_LABELS`).
    #[error("invalid label {entry:?} from {origin}: {message}")]
    Label {
        origin: String,
        entry: String,
        message: String,
    },
}

impl Error {
    /// Process exit code for this error. All current variants are
    /// usage/configuration/environment faults, which exit `2`.
    pub fn exit_code(&self) -> i32 {
        2
    }
}

/// Wrap an [`std::io::Error`] with a human-readable context string.
pub fn io_err(context: impl Into<String>, e: std::io::Error) -> Error {
    Error::Io(format!("{}: {e}", context.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_config_and_oneharness_errors_exit_two() {
        assert_eq!(Error::InvalidConfig("x".into()).exit_code(), 2);
        assert_eq!(Error::Oneharness("y".into()).exit_code(), 2);
    }

    #[test]
    fn io_err_includes_context_and_cause() {
        let e = io_err(
            "writing file",
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        );
        let msg = e.to_string();
        assert!(msg.contains("writing file"));
        assert!(msg.contains("denied"));
    }

    #[test]
    fn display_messages_are_actionable() {
        assert!(Error::OneharnessNotFound("oneharness".into())
            .to_string()
            .contains("not found"));
        let too_old = Error::OneharnessTooOld {
            found: "oneharness 0.2.529 (mock)".into(),
            required: "0.3.0".into(),
        }
        .to_string();
        assert!(too_old.contains("too old"), "got: {too_old}");
        assert!(too_old.contains("0.3.0"), "got: {too_old}");
        assert!(too_old.contains("read-only mode"), "got: {too_old}");
        let deferred = Error::ToolDeferred {
            harness: "claude-code".into(),
            detail: "deferred `Read`".into(),
        }
        .to_string();
        assert!(deferred.contains("deferred a tool call"), "got: {deferred}");
        assert!(deferred.contains("deferred `Read`"), "got: {deferred}");
        assert!(
            deferred.contains("standalone shell or in CI"),
            "got: {deferred}"
        );
        assert!(Error::ConfigNotFound {
            names: "llmlint.yml".into(),
            dir: "/x".into()
        }
        .to_string()
        .contains("no llmlint config"));
        assert!(Error::PluginSpec("bad".into())
            .to_string()
            .contains("invalid plugin spec"));
        assert!(Error::PluginFetch {
            url: "https://x/p.yml".into(),
            message: "connection refused".into()
        }
        .to_string()
        .contains("https://x/p.yml"));
        assert!(Error::PluginVersionMismatch {
            url: "u".into(),
            requested: "1".into(),
            declared: "2".into()
        }
        .to_string()
        .contains("requested version 1 but the config declares version 2"));
        assert!(Error::PluginMissingVersion {
            url: "u".into(),
            requested: "1".into()
        }
        .to_string()
        .contains("declares no version"));
        assert!(Error::PluginDepthExceeded { max: 100 }
            .to_string()
            .contains("max depth of 100"));
        assert!(Error::ConfigExists("/tmp/llmlint.yml".into())
            .to_string()
            .contains("already exists"));
        assert!(Error::Template("bad".into())
            .to_string()
            .contains("template error"));
        let directive = Error::IgnoreDirective {
            problems: "src/a.rs:3: no reason".into(),
            plugins: String::new(),
        }
        .to_string();
        assert!(directive.contains("invalid `llmlint: ignore` directive"));
        assert!(
            directive.ends_with("why it is safe here`"),
            "got: {directive}"
        );
        // The plugin trailer, when present, is the message's last word.
        let with_plugins = Error::IgnoreDirective {
            problems: "src/a.rs:3: unknown rule \"x\"".into(),
            plugins: "\nloaded plugins:\n  u@1 -> version 1.2 (from cache)".into(),
        }
        .to_string();
        assert!(
            with_plugins.contains("loaded plugins"),
            "got: {with_plugins}"
        );
        assert!(
            with_plugins.contains("version 1.2 (from cache)"),
            "got: {with_plugins}"
        );
        let bump = Error::VersionBump("  config_lint.yml".into()).to_string();
        assert!(
            bump.contains("changed without a version bump"),
            "got: {bump}"
        );
        assert!(bump.contains("config_lint.yml"), "got: {bump}");
        assert!(Error::UnknownFilter("no rule named \"x\"".into())
            .to_string()
            .contains("no rule named"));
        assert!(
            Error::ConfigPathNotFound("unknown config path \"x\"".into())
                .to_string()
                .contains("unknown config path")
        );
        assert!(Error::History("no run with id \"x\"".into())
            .to_string()
            .contains("no run with id"));
        assert!(Error::Env {
            var: "LLMLINT_ONEHARNESS_TIMEOUT".into(),
            message: "expected a whole number".into()
        }
        .to_string()
        .contains("invalid environment variable LLMLINT_ONEHARNESS_TIMEOUT"));
        assert!(Error::ConfigParse {
            path: "f".into(),
            message: "m".into()
        }
        .to_string()
        .contains("f: m"));
        assert!(Error::Diff {
            backend: "git".into(),
            message: "not a git repository".into()
        }
        .to_string()
        .contains("diff (git): not a git repository"));
    }
}
