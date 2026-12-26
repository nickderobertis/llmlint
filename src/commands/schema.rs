//! `llmlint schema [NAME]`: print one document's JSON Schema, or every
//! document's as one bundle.

use crate::cli::SchemaArgs;
use crate::errors::{Error, Result};
use crate::history::documents;

pub fn run(args: SchemaArgs) -> Result<i32> {
    let schema = match args.name {
        Some(name) => documents::schema(name),
        None => documents::bundle(),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&schema).map_err(|e| Error::Io(e.to_string()))?
    );
    Ok(0)
}
