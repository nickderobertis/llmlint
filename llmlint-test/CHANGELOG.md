# Changelog

All notable changes to llmlint-test are documented here. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). This
file is maintained by release-plz (`llmlint-test/release-plz.toml`); do not
hand-edit released sections. llmlint's own changes are in the repository's
root `CHANGELOG.md`.

## [Unreleased]

## [0.2.6](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.5...llmlint-test-v0.2.6) - 2026-12-27

### Added

- *(llmlint-test)* publish TypeScript and Python SDKs for suite runs, cases and examples ([#387](https://github.com/nickderobertis/llmlint/pull/387))

## [0.2.5](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.4...llmlint-test-v0.2.5) - 2026-12-27

### Added

- *(llmlint-test)* discover suite runs through registered programs ([#384](https://github.com/nickderobertis/llmlint/pull/384))

## [0.2.4](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.3...llmlint-test-v0.2.4) - 2026-12-27

### Added

- *(llmlint-test)* keep every suite run in a history of its own and answer for any case ([#382](https://github.com/nickderobertis/llmlint/pull/382))

## [0.2.3](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.2...llmlint-test-v0.2.3) - 2026-12-27

### Added

- *(history)* discover runs and rules through registered programs beside this machine's own files ([#378](https://github.com/nickderobertis/llmlint/pull/378))

## [0.2.2](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.1...llmlint-test-v0.2.2) - 2026-12-26

### Added

- *(llmlint-test)* hold llmlint to the place it names and give cases as rule examples ([#377](https://github.com/nickderobertis/llmlint/pull/377))
- *(history)* keep every run with its rules, diff and conversations, and answer for any rule across repositories ([#371](https://github.com/nickderobertis/llmlint/pull/371))

## [0.2.1](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.2.0...llmlint-test-v0.2.1) - 2026-12-26

### Added

- *(history)* declare the documents llmlint and llmlint-test each answer with ([#366](https://github.com/nickderobertis/llmlint/pull/366))

## [0.2.0](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.1.4...llmlint-test-v0.2.0) - 2026-12-24

### Added

- *(llmlint-test)* [**breaking**] name a case's pull request by number, and reach git only through onevcs ([#348](https://github.com/nickderobertis/llmlint/pull/348))

## [0.1.4](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.1.3...llmlint-test-v0.1.4) - 2026-12-23

### Added

- *(llmlint-test)* judge only the rules a case expects unless told to judge every rule ([#346](https://github.com/nickderobertis/llmlint/pull/346))

## [0.1.3](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.1.2...llmlint-test-v0.1.3) - 2026-12-13

### Fixed

- *(release)* build npm packages from the checksums releases upload and verify PyPI as pip resolves it ([#309](https://github.com/nickderobertis/llmlint/pull/309))

## [0.1.2](https://github.com/nickderobertis/llmlint/compare/llmlint-test-v0.1.1...llmlint-test-v0.1.2) - 2026-12-12

### Added

- publish llmlint and llmlint-test to npm as @llmlint/cli and @llmlint/test ([#301](https://github.com/nickderobertis/llmlint/pull/301))

## [0.1.0](https://github.com/nickderobertis/llmlint/releases/tag/llmlint-test-v0.1.0) - 2026-12-12

### Added

- *(llmlint-test)* publish llmlint-test as its own crate, wheel and release archives ([#284](https://github.com/nickderobertis/llmlint/pull/284))
- *(llmlint-test)* test llmlint rules against registered commits ([#283](https://github.com/nickderobertis/llmlint/pull/283))
