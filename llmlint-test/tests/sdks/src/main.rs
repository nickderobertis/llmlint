//! Asks the Rust SDK what the conformance suite asks: the protocol of
//! `tools/python/sdk_tools/driver.py`, over `llmlint_test` itself.

use std::io::{stdin, BufRead};

use llmlint_test::{ExamplesRequest, HistoryRequest, Request, Response};
use serde::Deserialize;
use serde_json::{json, Map, Value};

type Failed = Box<dyn std::error::Error>;

#[derive(Deserialize)]
struct Asked {
    function: String,
    operands: Vec<Value>,
    options: Map<String, Value>,
}

/// The options of `function` that take several values, which the SDK takes as a list.
fn lists(function: &str) -> &'static [&'static str] {
    match function {
        "rule_examples" => &["set", "cases", "rule"],
        "test_suites" | "test_cases" => &["set", "repository", "rule", "status"],
        "test_evaluations" => &["set", "repository", "status"],
        "test_case" => &["set", "status"],
        "test_prune" => &["set", "suite"],
        _ => &["set"],
    }
}

/// The SDK's request for `asked`, from its members as JSON.
fn request(asked: Asked) -> Result<Request, Failed> {
    let Asked {
        function,
        operands,
        mut options,
    } = asked;
    for name in lists(&function) {
        if let Some(value) = options.get_mut(*name).filter(|value| !value.is_array()) {
            *value = json!([value.take()]);
        }
    }
    // What `History::open` takes among its settings, last, so that it wins.
    for name in ["dir", "discovery"] {
        if let Some(value) = options.remove(name) {
            let set = options.entry("set").or_insert_with(|| json!([]));
            let set = set.as_array_mut().ok_or("`set` is no list")?;
            set.push(json!(format!("history.{name}={value}")));
        }
    }
    if function == "rule_examples" {
        let request: ExamplesRequest = serde_json::from_value(Value::Object(options))?;
        return Ok(Request::Examples(request));
    }
    let question = function.trim_start_matches("test_");
    let named: &[&str] = match question {
        "suite" => &["id"],
        "case" => &["name"],
        "run" | "diff" | "conversation" => &["suite", "case", "index"],
        _ => &[],
    };
    options.insert("question".into(), json!(question));
    options.extend(named.iter().map(|name| name.to_string()).zip(operands));
    let given: Vec<String> = options.keys().cloned().collect();
    let request: HistoryRequest = serde_json::from_value(Value::Object(options))?;
    // An option the request has no member for is read past, and is missing here.
    let held = serde_json::to_value(&request)?;
    match given.iter().find(|name| held.get(name.as_str()).is_none()) {
        Some(name) => Err(format!("{function} has no option {name}").into()),
        None => Ok(Request::History(request)),
    }
}

fn answer(asked: Asked) -> Result<Value, Failed> {
    Ok(match request(asked)?.execute() {
        Ok(Response::Examples(examples)) if !examples.left_out.is_empty() => {
            let said: Vec<String> = examples.left_out.iter().map(|c| c.to_string()).collect();
            json!({"refused": said.join("\n"), "exit_code": examples.exit_code()})
        }
        Ok(response) => json!({"document": response}),
        Err(error) => json!({"refused": error.to_string(), "exit_code": error.exit_code()}),
    })
}

fn main() -> Result<(), Failed> {
    for line in stdin().lock().lines() {
        let said = serde_json::from_str(&line?).map_err(Failed::from);
        let said = said
            .and_then(answer)
            .unwrap_or_else(|why| json!({"failed": why.to_string()}));
        println!("{said}");
    }
    Ok(())
}
