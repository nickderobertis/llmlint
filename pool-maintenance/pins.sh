# shellcheck shell=bash
# The pins of this repository's declared pool maintenance, sourced by
# maintain.sh (the pass onevcs.toml declares), install-pruner.sh (which `just
# bootstrap` runs) and measure.sh (its budget). They live here, not in the
# justfile, so only an edit that can move the pool-maintenance budget's figure
# selects that project, whose budgets-host target builds the workspace twice.
#
# cargo-prune-superseded at this release, built with its own Rust (the pruner
# needs a newer Rust than rust-toolchain.toml pins), over these target dirs:
# every directory this repository's cargo builds write to, repository-relative
# (the `target-dir` .cargo/config.toml sets), space-separated.
# shellcheck disable=SC2034 # consumed by the scripts that source this file
PRUNE_SUPERSEDED_VERSION="0.1.1"
# shellcheck disable=SC2034 # consumed by the scripts that source this file
PRUNE_SUPERSEDED_RUST="1.97.1"
# shellcheck disable=SC2034 # consumed by the scripts that source this file
POOL_MAINTENANCE_TARGETS="target"
