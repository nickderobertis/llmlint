//! `llmlint schema`: the document schemas an SDK is generated from and a
//! discovery plugin is written against, printed exactly as committed.

use super::*;

const GOLDENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/document_schemas");

fn golden(name: &str) -> String {
    fs::read_to_string(Path::new(GOLDENS).join(format!("{name}.json"))).unwrap()
}

/// `llmlint schema <args>` in a directory whose config does not parse, which the
/// command never reads.
fn schema(args: &[&str]) -> std::process::Output {
    let p = Project::new();
    p.write("llmlint.yml", "rules: {{{\n");
    p.bare().arg("schema").args(args).output().unwrap()
}

#[test]
fn every_document_prints_its_committed_schema() {
    let bundle: Value = serde_json::from_str(&golden("bundle")).unwrap();
    let names: Vec<&String> = bundle["properties"].as_object().unwrap().keys().collect();
    let committed = fs::read_dir(GOLDENS).unwrap().count();
    assert_eq!(
        names.len() + 1,
        committed,
        "one golden each, and the bundle"
    );
    for name in names {
        let out = schema(&[name]);
        assert_eq!(out.status.code(), Some(0), "{name}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), golden(name), "{name}");
        assert!(out.stderr.is_empty(), "{name}: {out:?}");
    }
}

#[test]
fn with_no_name_it_prints_every_document_as_one_schema() {
    let out = schema(&[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), golden("bundle"));

    // One document's own schema says the same as the bundle does of it.
    let bundle: Value = serde_json::from_slice(&out.stdout).unwrap();
    for (name, reference) in bundle["properties"].as_object().unwrap() {
        let shape = reference["$ref"].as_str().unwrap().replace('#', "");
        let own: Value = serde_json::from_str(&golden(name)).unwrap();
        for key in ["properties", "required", "oneOf", "anyOf"] {
            assert_eq!(
                own.get(key),
                bundle.pointer(&shape).unwrap().get(key),
                "{name}: {key}"
            );
        }
    }
}

#[test]
fn a_name_that_is_no_document_is_a_usage_error_listing_the_ones_that_are() {
    let out = schema(&["history-runs"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("'history-runs'"), "{error}");
    assert!(error.contains("history-run, history-diff"), "{error}");
}
