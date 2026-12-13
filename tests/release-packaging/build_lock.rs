use std::fs;
use std::path::Path;

// Maturin temporarily moves Cargo's binary into target/maturin/llmlint, shared
// even by builds for different targets. Cargo's lock covers neither that staging
// nor our later binary reads. Both packaging suites hold this for each journey;
// a file lock also covers nextest's separate processes and Cargo workspaces.
pub fn packaging_build_lock(root: &Path) -> fs::File {
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(target.join("release-packaging.lock"))
        .unwrap();
    lock.lock().unwrap();
    lock
}
