//! Puts the built page (`page/dist`, which the explorer's Vite build writes) into the
//! program. Without one the program still serves the API, and says what is missing.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    let page = root.join("page/dist");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=page");
    let mut files = Vec::new();
    if page.join("index.html").is_file() {
        collect(&page, "", &mut files)?;
    }
    files.sort();
    let mut table = String::from("static FILES: &[File] = &[\n");
    for (path, file) in files {
        table += &format!("    File {{ path: {path:?}, bytes: include_bytes!({file:?}) }},\n");
    }
    table += "];\n";
    fs::write(out.join("page.rs"), table)
}

/// Every file under `directory`, by its path from the page with `/` between names.
fn collect(directory: &Path, under: &str, files: &mut Vec<(String, String)>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = format!("{under}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files)?;
        } else {
            files.push((path, entry.path().display().to_string()));
        }
    }
    Ok(())
}
