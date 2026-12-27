//! The prompt a template gives, byte for byte as the released llmlint 0.4.29 gave it:
//! minijinja 2.21 rendered that one, and `src/domain/jinja.rs` keeps every later one to
//! its rendering.
//!
//! Each `prompt_bytes/NAME.template` is a user's `prompt_template` beside the prompt
//! 0.4.29 wrote for it, `NAME.prompt`; `built_in*.prompt` came of the template it
//! ships. They are recorded from a program, never edited:
//!
//! ```sh
//! RECORD_PROMPTS_WITH=/path/to/llmlint cargo test -p llmlint-e2e --test e2e prompt_bytes
//! ```
//!
//! Only 0.4.29 records a `NAME.template`'s. A change to the built-in template itself is
//! recorded with the llmlint that makes it, which leaves the others alone.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); the prompt a judge receives can only be read at that seam, and the journeys drive the real llmlint binary over real git repos

use std::ffi::OsString;

use super::*;

const RECORDED_FROM: &str = "llmlint 0.4.29";

/// How a directive the built-in template explains begins, and how its recorded prompt
/// spells that: `llmlint validate` would hold one written there to this repository's rules.
const DIRECTIVE: &str = "llmlint: ignore";
const QUOTED: &str = "llmlint<colon> ignore";

const RULES: &str = "  - { name: one, description: \"true when ok; false otherwise.\", \
     rationale: true, require_line_attribution: true }\n  \
     - { name: two, description: \"true when <b> is ok & fine.\", rationale: false, \
     relevance: \"it touches b\", files: { include: [\"src/b.rs\"] } }\n";

/// What an llmlint asked to judge two files by two rules came to: the prompt its judge
/// was given, or what it said in place of giving one.
fn judged(
    program: Option<&OsString>,
    template: Option<&str>,
    diff: bool,
) -> Result<String, String> {
    let before = [("src/a.rs", "fn a() {}\n"), ("src/b.rs", "fn b() {}\n")];
    let p = committed_repo(RULES, &before);
    p.write("src/a.rs", "fn a() {}\nfn \"new\" <é>() {}\n");
    p.write("src/b.rs", "fn c() {}\n");
    let dump = p.path().join("system.txt");
    let mut command = match program {
        Some(program) => p.bare_external(Path::new(program)),
        None => p.bare(),
    };
    command.arg("--oneharness-bin").arg(mock_path());
    command.args(["--max-parallel", "1"]);
    if diff {
        command.arg("--diff");
    }
    if let Some(template) = template {
        let path = p.path().join("prompt.template");
        fs::write(&path, template).unwrap();
        command.env("LLMLINT_PROMPT_TEMPLATE", path);
    }
    let verdicts = r#"{"one": true, "two": {"relevant": true, "holds": true}}"#;
    let out = command
        .env("LLMLINT_MOCK_VERDICTS", p.write_verdicts(verdicts))
        .env("LLMLINT_MOCK_DUMP", &dump)
        .output()
        .unwrap();
    let said = [out.stdout, out.stderr].concat();
    fs::read_to_string(dump).map_err(|_| String::from_utf8(said).unwrap())
}

/// The llmlint that is to write the recorded prompts anew, where one is named, and
/// whether it is the one the templates of `prompt_bytes/` are recorded from.
fn recorder() -> Option<(OsString, bool)> {
    let program = std::env::var_os("RECORD_PROMPTS_WITH")?;
    let out = std::process::Command::new(&program)
        .arg("--version")
        .output();
    let version = String::from_utf8(out.unwrap().stdout).unwrap();
    Some((program, version.trim() == RECORDED_FROM))
}

fn recorded(name: &str) -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("prompt_bytes");
    here.join(name)
}

#[test]
fn a_custom_template_gives_the_bytes_the_released_llmlint_gave() {
    let templates: Vec<PathBuf> = fs::read_dir(recorded(""))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "template"))
        .collect();
    assert_eq!(templates.len(), 8, "{templates:?}");
    let recorder = recorder().filter(|(_, is_released)| *is_released);
    for path in templates {
        let template = fs::read_to_string(&path).unwrap();
        let prompt = path.with_extension("prompt");
        if let Some((program, _)) = &recorder {
            let given = judged(Some(program), Some(&template), true).unwrap();
            fs::write(&prompt, given).unwrap();
        }
        let given = judged(None, Some(&template), true);
        let expected = fs::read_to_string(&prompt).unwrap();
        assert_eq!(given.as_deref(), Ok(&*expected), "{}", path.display());
    }
}

#[test]
fn the_built_in_template_gives_the_bytes_the_released_llmlint_gave() {
    for (name, diff) in [("built_in.prompt", false), ("built_in_diff.prompt", true)] {
        if let Some((program, _)) = recorder() {
            let given = judged(Some(&program), None, diff).unwrap();
            assert!(!given.contains(QUOTED), "{QUOTED:?} is the template's own");
            fs::write(recorded(name), given.replace(DIRECTIVE, QUOTED)).unwrap();
        }
        let expected = fs::read_to_string(recorded(name)).unwrap();
        assert!(expected.contains(QUOTED), "{name} quotes its directives");
        let expected = expected.replace(QUOTED, DIRECTIVE);
        assert_eq!(
            judged(None, None, diff).as_deref(),
            Ok(&*expected),
            "{name}"
        );
    }
}

#[test]
fn what_the_released_llmlint_refused_is_refused_or_says_what_was_meant() {
    // No release has had this filter, so no prompt has ever held a boolean through it.
    let refused = judged(None, Some("{{ rationales|tojson }}"), false).unwrap_err();
    assert!(
        refused.contains("template error: unknown filter: filter tojson is unknown"),
        "{refused}"
    );
    // 0.4.29 took this for a mistake without its brackets, which `words.template` has.
    let bare = "{{ dict(on=true if rationales else none) }}";
    assert_eq!(
        judged(None, Some(bare), false).as_deref(),
        Ok("{\"on\": true}")
    );
}
