//! `schema`'s documents: printed exactly as committed, the same through the SDK,
//! and speaking of what llmlint owns in the built llmlint's own words.

use std::path::{Path, PathBuf};
use std::process::Command;

use llmlint_test::documents::Unavailable;
use llmlint_test::{DocumentName, SchemaTarget};
use serde_json::{json, Value};

use crate::support::*;

fn package(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn golden(name: &str) -> String {
    std::fs::read_to_string(package("schemas/documents").join(format!("{name}.json"))).unwrap()
}

/// What the built llmlint prints for `schema <args>`.
fn llmlint_schema(args: &[&str]) -> Value {
    let out = Command::new(built("llmlint"))
        .arg("schema")
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "llmlint schema {args:?}: {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn every_document_prints_its_committed_schema_and_the_sdk_gives_the_same() {
    let s = Sandbox::new();
    let committed = std::fs::read_dir(package("schemas/documents")).unwrap();
    assert_eq!(committed.count(), DocumentName::ALL.len() + 1);
    for name in DocumentName::ALL {
        let out = s.cmd(&["schema", name.as_str()]).output().unwrap();
        assert_eq!(code(&out), 0, "{out:?}");
        let printed = String::from_utf8_lossy(&out.stdout);
        assert_eq!(printed, golden(name.as_str()), "{}", name.as_str());
        let sdk = llmlint_test::schema(SchemaTarget::Document(*name));
        assert_eq!(sdk, parse(&out), "{}", name.as_str());
    }
}

#[test]
fn with_no_name_it_prints_every_document_as_one_schema() {
    let s = Sandbox::new();
    let out = s.cmd(&["schema"]).output().unwrap();
    assert_eq!(code(&out), 0, "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), golden("bundle"));
    assert_eq!(llmlint_test::schema(SchemaTarget::default()), parse(&out));
    let names: Vec<&str> = DocumentName::ALL.iter().map(|n| n.as_str()).collect();
    let bundle = parse(&out);
    let printed: Vec<&String> = bundle["properties"].as_object().unwrap().keys().collect();
    assert_eq!(printed, names);
}

#[test]
fn a_name_that_is_no_schema_is_a_usage_error_listing_the_ones_that_are() {
    let s = Sandbox::new();
    let out = s.cmd(&["schema", "history-run"]).output().unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        stderr(&out).contains("config, case, rule-examples, test-suites"),
        "{out:?}"
    );
}

/// `shape` without what may change while its version stays: its words, and the
/// optional members `known` does not have.
fn at_its_version(shape: &Value, known: &Value) -> Value {
    match shape {
        Value::Object(members) => {
            let required = members.get("required").and_then(Value::as_array);
            let is_new = |name: &String| {
                known["properties"].get(name).is_none()
                    && required.is_some_and(|required| !required.contains(&json!(name)))
            };
            let mut kept = members.clone();
            kept.retain(|name, member| name != "description" || !member.is_string());
            if let Some(Value::Object(properties)) = kept.get_mut("properties") {
                properties.retain(|name, _| !is_new(name));
            }
            let kept = kept
                .iter()
                .map(|(name, member)| (name.clone(), at_its_version(member, &known[name])));
            Value::Object(kept.collect())
        }
        Value::Array(items) => {
            let known = |at: usize| known.get(at).unwrap_or(&Value::Null);
            let items = items.iter().enumerate();
            items
                .map(|(at, item)| at_its_version(item, known(at)))
                .collect()
        }
        _ => shape.clone(),
    }
}

/// The shapes both bundles hold that do not say the same, and the ones both must hold
/// that one does not.
fn disagreements(llmlint: &Value, ours: &Value) -> Vec<String> {
    let (theirs, ours) = (
        llmlint["$defs"].as_object().unwrap(),
        ours["$defs"].as_object().unwrap(),
    );
    let missing = ["Source", "Discovery"]
        .into_iter()
        .filter(|name| !theirs.contains_key(*name) || !ours.contains_key(*name))
        .map(String::from);
    let differing = ours
        .iter()
        .filter(|(name, shape)| {
            theirs
                .get(*name)
                .is_some_and(|theirs| at_its_version(theirs, shape) != at_its_version(shape, shape))
        })
        .map(|(name, _)| name.clone());
    missing.chain(differing).collect()
}

/// llmlint-test's come from llmlint's released crate, so the llmlint beside it can be
/// ahead of them, by what keeps the version and by nothing else.
#[test]
fn every_shape_taken_from_the_released_llmlint_is_one_the_built_llmlint_still_prints() {
    let theirs = llmlint_schema(&[]);
    let ours = llmlint_test::schema(SchemaTarget::Documents);
    assert_eq!(disagreements(&theirs, &ours), Vec::<String>::new());

    let mut later = theirs.clone();
    let source = &mut later["$defs"]["Source"];
    source["description"] = json!("Said in other words.");
    source["properties"]["later"] = json!({"type": "string"});
    assert_eq!(disagreements(&later, &ours), Vec::<String>::new());
    later["$defs"]["Source"]["required"][0] = json!("later");
    assert_eq!(disagreements(&later, &ours), ["Source"]);

    // Any other change, of a shape one of the two only refers to among them, is a
    // disagreement naming the shape.
    for (pointer, value, shape) in [
        (
            "/$defs/Source/properties/pin/anyOf/1/type",
            json!("string"),
            "Source",
        ),
        (
            "/$defs/SourceKind/oneOf/0/const",
            json!("url"),
            "SourceKind",
        ),
        ("/$defs/Discovery/required/0", json!("title"), "Discovery"),
        (
            "/$defs/DiscoveryReason/oneOf/2/const",
            json!("ended"),
            "DiscoveryReason",
        ),
    ] {
        let mut changed = theirs.clone();
        *changed.pointer_mut(pointer).expect(pointer) = value;
        assert_eq!(disagreements(&changed, &ours), [shape], "{pointer}");
    }
    let mut dropped = ours.clone();
    dropped["$defs"].as_object_mut().unwrap().remove("Source");
    assert_eq!(disagreements(&theirs, &dropped), ["Source"]);
}

/// No document of llmlint-test's own has it, so the bundles cannot be compared by it.
#[test]
fn every_reason_the_built_llmlint_gives_for_having_no_transcript_is_known() {
    let theirs = llmlint_schema(&[]);
    let reasons = theirs["$defs"]["Unavailable"]["oneOf"].as_array().unwrap();
    assert!(!reasons.is_empty());
    for reason in reasons {
        let known = serde_json::from_value::<Unavailable>(reason["const"].clone());
        assert!(known.is_ok(), "{reason}");
    }
}

/// Every schema in `value` that names the `llmlint schema` describing it.
fn llmlint_documents(value: &Value, found: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(members) => {
            if let Some(name) = members.get("x-llmlint-schema") {
                found.push((name.as_str().unwrap().to_string(), value.clone()));
            }
            members.values().for_each(|v| llmlint_documents(v, found));
        }
        Value::Array(items) => items.iter().for_each(|v| llmlint_documents(v, found)),
        _ => {}
    }
}

#[test]
fn a_document_of_llmlints_is_named_for_the_built_llmlint_to_describe_and_not_copied() {
    let mut named = Vec::new();
    llmlint_documents(&llmlint_test::schema(SchemaTarget::Documents), &mut named);
    let names: Vec<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["history-run", "history-diff", "history-conversation"]
    );
    for (name, schema) in &named {
        llmlint_schema(&[name]);
        assert!(schema.get("properties").is_none(), "{name}: {schema}");
        let says = schema["description"].as_str().unwrap();
        assert!(says.contains(&format!("`llmlint schema {name}`")), "{says}");
    }
}

/// Every llmlint document the examples hold, beside the name it is described by.
fn held(value: &Value, found: &mut Vec<(&'static str, Value)>) {
    if value.get("what").is_some() && value.get("needs").is_some() {
        for (member, name) in [
            ("run", "history-run"),
            ("diff", "history-diff"),
            ("conversation", "history-conversation"),
        ] {
            if !value[member].is_null() {
                found.push((name, value[member].clone()));
            }
        }
    } else if let Some(members) = value.as_object() {
        members.values().for_each(|member| held(member, found));
    }
}

#[test]
fn every_llmlint_document_an_example_holds_is_one_the_built_llmlint_describes() {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(package("tests/fixtures/history_documents")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        held(&serde_json::from_str(&text).unwrap(), &mut found);
    }
    for name in ["history-run", "history-diff", "history-conversation"] {
        assert!(found.iter().any(|(held, _)| *held == name), "no {name}");
    }
    for (name, document) in &found {
        if let Err(error) = jsonschema::validate(&llmlint_schema(&[name]), document) {
            panic!("{name}: {error} at {}", error.instance_path());
        }
    }
}
