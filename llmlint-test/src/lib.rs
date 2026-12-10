//! llmlint-test: rule tests for llmlint configs, checked against registered
//! commits. A placeholder until the package lands.

/// The package name the binary reports.
pub const NAME: &str = env!("CARGO_PKG_NAME");

/// The package version the binary reports.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The `--version` line: the package name and version.
pub fn version_line() -> String {
    format!("{NAME} {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_names_the_package_and_its_version() {
        assert_eq!(version_line(), format!("llmlint-test {VERSION}"));
    }
}
