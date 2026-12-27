# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project adheres
to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). This file is
maintained by release-plz; do not hand-edit released sections.

## [Unreleased]

## [0.4.31](https://github.com/nickderobertis/llmlint/compare/v0.4.30...v0.4.31) - 2026-12-27

### Added

- *(config)* let a rule carry its documentation for people in metadata.docs ([#394](https://github.com/nickderobertis/llmlint/pull/394))

## [0.4.30](https://github.com/nickderobertis/llmlint/compare/v0.4.29...v0.4.30) - 2026-12-27

### Fixed

- *(ui)* build beside the current orchestration engine, find its history without a search, and build the Mac wheel ([#393](https://github.com/nickderobertis/llmlint/pull/393))

## [0.4.29](https://github.com/nickderobertis/llmlint/compare/v0.4.28...v0.4.29) - 2026-12-27

### Added

- *(ui)* serve rules, runs and rule history across repositories as an app and a mountable API ([#388](https://github.com/nickderobertis/llmlint/pull/388))

### Fixed

- *(ui)* keep the UI's release digest through the release it leads to ([#391](https://github.com/nickderobertis/llmlint/pull/391))

## [0.4.28](https://github.com/nickderobertis/llmlint/compare/v0.4.27...v0.4.28) - 2026-12-27

### Added

- *(sdk)* publish TypeScript and Python SDKs for rules, runs and rule history ([#381](https://github.com/nickderobertis/llmlint/pull/381))

## [0.4.27](https://github.com/nickderobertis/llmlint/compare/v0.4.26...v0.4.27) - 2026-12-27

### Added

- *(history)* discover runs and rules through registered programs beside this machine's own files ([#378](https://github.com/nickderobertis/llmlint/pull/378))

## [0.4.26](https://github.com/nickderobertis/llmlint/compare/v0.4.25...v0.4.26) - 2026-12-26

### Added

- *(history)* keep every run with its rules, diff and conversations, and answer for any rule across repositories ([#371](https://github.com/nickderobertis/llmlint/pull/371))
- *(ui)* add composable components for rule sets, runs, test cases and rule history ([#369](https://github.com/nickderobertis/llmlint/pull/369))

### Fixed

- *(plugins)* try a remote plugin's download again when its host fails for a moment ([#375](https://github.com/nickderobertis/llmlint/pull/375))

## [0.4.25](https://github.com/nickderobertis/llmlint/compare/v0.4.24...v0.4.25) - 2026-12-26

### Added

- *(history)* declare the documents llmlint and llmlint-test each answer with ([#366](https://github.com/nickderobertis/llmlint/pull/366))

## [0.4.24](https://github.com/nickderobertis/llmlint/compare/v0.4.23...v0.4.24) - 2026-12-22

### Added

- send placeholder judge rationales back to the judge as a rejection ([#340](https://github.com/nickderobertis/llmlint/pull/340))

## [0.4.23](https://github.com/nickderobertis/llmlint/compare/v0.4.22...v0.4.23) - 2026-12-21

### Fixed

- keep a rule's inherited file include when it sets only an exclude ([#332](https://github.com/nickderobertis/llmlint/pull/332))

## [0.4.22](https://github.com/nickderobertis/llmlint/compare/v0.4.21...v0.4.22) - 2026-12-21

### Added

- *(config_lint)* judge that rule descriptions hold only what decides the verdict ([#329](https://github.com/nickderobertis/llmlint/pull/329))

## [0.4.21](https://github.com/nickderobertis/llmlint/compare/v0.4.20...v0.4.21) - 2026-12-16

### Fixed

- apply a shared rule set in every folder whose config includes it ([#316](https://github.com/nickderobertis/llmlint/pull/316))

## [0.4.20](https://github.com/nickderobertis/llmlint/compare/v0.4.19...v0.4.20) - 2026-12-13

### Fixed

- *(release)* build npm packages from the checksums releases upload and verify PyPI as pip resolves it ([#309](https://github.com/nickderobertis/llmlint/pull/309))

## [0.4.19](https://github.com/nickderobertis/llmlint/compare/v0.4.18...v0.4.19) - 2026-12-12

### Added

- publish llmlint and llmlint-test to npm as @llmlint/cli and @llmlint/test ([#301](https://github.com/nickderobertis/llmlint/pull/301))

## [0.4.18](https://github.com/nickderobertis/llmlint/compare/v0.4.17...v0.4.18) - 2026-12-12

### Fixed

- *(oneharness)* accept oneharness 0.38.2's configuration report ([#300](https://github.com/nickderobertis/llmlint/pull/300))

## [0.4.17](https://github.com/nickderobertis/llmlint/compare/v0.4.16...v0.4.17) - 2026-12-12

### Added

- *(fingerprint)* add a judgment-only fingerprint that ignores how the judge is routed ([#297](https://github.com/nickderobertis/llmlint/pull/297))

## [0.4.16](https://github.com/nickderobertis/llmlint/compare/v0.4.15...v0.4.16) - 2026-12-12

### Added

- *(llmlint-test)* publish llmlint-test as its own crate, wheel and release archives ([#284](https://github.com/nickderobertis/llmlint/pull/284))

## [0.4.15](https://github.com/nickderobertis/llmlint/compare/v0.4.14...v0.4.15) - 2026-12-11

### Added

- *(llmlint-test)* test llmlint rules against registered commits ([#283](https://github.com/nickderobertis/llmlint/pull/283))

## [0.4.14](https://github.com/nickderobertis/llmlint/compare/v0.4.13...v0.4.14) - 2026-12-09

### Fixed

- *(harness)* accept the confidentiality-domain entries in oneharness's config report ([#273](https://github.com/nickderobertis/llmlint/pull/273))

## [0.4.13](https://github.com/nickderobertis/llmlint/compare/v0.4.12...v0.4.13) - 2026-11-13

### Added

- print the llmlint rules that apply to given paths ([#268](https://github.com/nickderobertis/llmlint/pull/268))

## [0.4.12](https://github.com/nickderobertis/llmlint/compare/v0.4.11...v0.4.12) - 2026-10-25

### Added

- judge a file whose prompt exceeds max_prompt_chars in parts instead of refusing it ([#261](https://github.com/nickderobertis/llmlint/pull/261))

## [0.4.11](https://github.com/nickderobertis/llmlint/compare/v0.4.10...v0.4.11) - 2026-10-17

### Added

- fingerprint the judge, bound its prompts, refuse incomplete replies ([#254](https://github.com/nickderobertis/llmlint/pull/254))

## [0.4.9](https://github.com/nickderobertis/llmlint/compare/v0.4.8...v0.4.9) - 2026-10-15

### Fixed

- *(deps)* update rustls past RUSTSEC-2026-0346 and -0347 ([#247](https://github.com/nickderobertis/llmlint/pull/247))

## [0.4.8](https://github.com/nickderobertis/llmlint/compare/v0.4.7...v0.4.8) - 2026-10-13

### Fixed

- *(deps)* read llmlint configs with serde-saphyr in place of serde_yaml_ng ([#242](https://github.com/nickderobertis/llmlint/pull/242))

## [0.4.6](https://github.com/nickderobertis/llmlint/compare/v0.4.5...v0.4.6) - 2026-10-07

### Fixed

- *(diff)* review a renamed file by its edits, and bump-check edited renames ([#226](https://github.com/nickderobertis/llmlint/pull/226))

## [0.4.4](https://github.com/nickderobertis/llmlint/compare/v0.4.3...v0.4.4) - 2026-09-29

### Added

- *(oneharness)* pass every configured oneharness config as layered --config ([#213](https://github.com/nickderobertis/llmlint/pull/213))

## [0.4.3](https://github.com/nickderobertis/llmlint/compare/v0.4.2...v0.4.3) - 2026-09-29

### Added

- *(history)* caller-supplied run labels on `lint`, filterable in `history` ([#206](https://github.com/nickderobertis/llmlint/pull/206))
- *(release)* declare llmlint's release targets and a registry probe ([#205](https://github.com/nickderobertis/llmlint/pull/205))

## [0.4.2](https://github.com/nickderobertis/llmlint/compare/v0.4.1...v0.4.2) - 2026-09-18

### Added

- *(oneharness)* ask for the JSON report explicitly and raise the CLI floor ([#190](https://github.com/nickderobertis/llmlint/pull/190))

## [0.4.1](https://github.com/nickderobertis/llmlint/compare/v0.4.0...v0.4.1) - 2026-09-03

### Fixed

- *(plugins)* key the plugin cache by the version fetched, and revalidate it ([#185](https://github.com/nickderobertis/llmlint/pull/185))

## [0.4.0](https://github.com/nickderobertis/llmlint/compare/v0.3.30...v0.4.0) - 2026-08-15

### Added

- [**breaking**] intersect positional FILES with the configured file globs ([#181](https://github.com/nickderobertis/llmlint/pull/181))

## [0.3.30](https://github.com/nickderobertis/llmlint/compare/v0.3.29...v0.3.30) - 2026-08-07

### Fixed

- keep --diff on the repository it was given inside git hooks ([#176](https://github.com/nickderobertis/llmlint/pull/176))

## [0.3.29](https://github.com/nickderobertis/llmlint/compare/v0.3.28...v0.3.29) - 2026-08-03

### Fixed

- make the judge prompt enumerate every violation ([#174](https://github.com/nickderobertis/llmlint/pull/174))

## [0.3.28](https://github.com/nickderobertis/llmlint/compare/v0.3.27...v0.3.28) - 2026-08-02

### Fixed

- reject a FILES arg that names no readable file ([#172](https://github.com/nickderobertis/llmlint/pull/172))

## [0.3.27](https://github.com/nickderobertis/llmlint/compare/v0.3.26...v0.3.27) - 2026-07-31

### Fixed

- make config-lint demand `false when` over prose failure qualifiers ([#170](https://github.com/nickderobertis/llmlint/pull/170))

## [0.3.26](https://github.com/nickderobertis/llmlint/compare/v0.3.25...v0.3.26) - 2026-07-30

### Added

- flag a relevance that decides its own rule's verdict ([#168](https://github.com/nickderobertis/llmlint/pull/168))

## [0.3.25](https://github.com/nickderobertis/llmlint/compare/v0.3.24...v0.3.25) - 2026-07-21

### Fixed

- label oneharness sessions as llmlint ([#166](https://github.com/nickderobertis/llmlint/pull/166))

## [0.3.24](https://github.com/nickderobertis/llmlint/compare/v0.3.23...v0.3.24) - 2026-07-21

### Fixed

- present compact scope beside each rule ([#164](https://github.com/nickderobertis/llmlint/pull/164))

## [0.3.23](https://github.com/nickderobertis/llmlint/compare/v0.3.22...v0.3.23) - 2026-07-19

### Added

- lint line attribution configuration ([#161](https://github.com/nickderobertis/llmlint/pull/161))

## [0.3.22](https://github.com/nickderobertis/llmlint/compare/v0.3.21...v0.3.22) - 2026-07-13

### Added

- add `lint --no-ignore-check` to skip the ignore-directive structure gate ([#159](https://github.com/nickderobertis/llmlint/pull/159))

## [0.3.21](https://github.com/nickderobertis/llmlint/compare/v0.3.20...v0.3.21) - 2026-07-13

### Added

- diagnose a deferred-tool harness instead of an opaque schema error ([#157](https://github.com/nickderobertis/llmlint/pull/157))

## [0.3.20](https://github.com/nickderobertis/llmlint/compare/v0.3.19...v0.3.20) - 2026-07-12

### Added

- consistent CLI &gt; env var &gt; config precedence for top-level settings (LLMLINT_) ([#153](https://github.com/nickderobertis/llmlint/pull/153))

## [0.3.19](https://github.com/nickderobertis/llmlint/compare/v0.3.18...v0.3.19) - 2026-07-12

### Documentation

- document disabling a plugin rule via override + relevance:false ([#150](https://github.com/nickderobertis/llmlint/pull/150))

## [0.3.18](https://github.com/nickderobertis/llmlint/compare/v0.3.17...v0.3.18) - 2026-07-11

### Fixed

- read fallback winner from fallback.ran, not results[0] ([#147](https://github.com/nickderobertis/llmlint/pull/147))

## [0.3.17](https://github.com/nickderobertis/llmlint/compare/v0.3.16...v0.3.17) - 2026-07-11

### Added

- add check-version-bump and validate static checks ([#143](https://github.com/nickderobertis/llmlint/pull/143))

## [0.3.16](https://github.com/nickderobertis/llmlint/compare/v0.3.15...v0.3.16) - 2026-07-11

### Added

- config-lint rule for descriptions restating already-excluded cases ([#140](https://github.com/nickderobertis/llmlint/pull/140))

## [0.3.15](https://github.com/nickderobertis/llmlint/compare/v0.3.14...v0.3.15) - 2026-07-10

### Fixed

- *(diff)* use three-dot/merge-base semantics for a plain --diff-base ref ([#138](https://github.com/nickderobertis/llmlint/pull/138))

## [0.3.14](https://github.com/nickderobertis/llmlint/compare/v0.3.13...v0.3.14) - 2026-07-10

### Added

- *(plan)* show the actual lint set and narrate the plan before judging ([#135](https://github.com/nickderobertis/llmlint/pull/135))

## [0.3.13](https://github.com/nickderobertis/llmlint/compare/v0.3.12...v0.3.13) - 2026-07-10

### Fixed

- pass the judge system prompt by file, not an argv string ([#131](https://github.com/nickderobertis/llmlint/pull/131))

## [0.3.12](https://github.com/nickderobertis/llmlint/compare/v0.3.11...v0.3.12) - 2026-07-10

### Fixed

- *(files)* top-level exclude is a hard denylist a rule include can't override ([#129](https://github.com/nickderobertis/llmlint/pull/129))

## [0.3.11](https://github.com/nickderobertis/llmlint/compare/v0.3.10...v0.3.11) - 2026-07-10

### Added

- *(diff)* restrict --diff to the changed files, skipping empty diffs ([#126](https://github.com/nickderobertis/llmlint/pull/126))

## [0.3.10](https://github.com/nickderobertis/llmlint/compare/v0.3.9...v0.3.10) - 2026-07-10

### Added

- *(plan)* token-weighted batching, ignore-aware scope/diff trimming, and plan explanation ([#122](https://github.com/nickderobertis/llmlint/pull/122))

## [0.3.9](https://github.com/nickderobertis/llmlint/compare/v0.3.8...v0.3.9) - 2026-07-07

### Fixed

- raise default per-judge timeout to 600s (10 minutes) ([#120](https://github.com/nickderobertis/llmlint/pull/120))

## [0.3.8](https://github.com/nickderobertis/llmlint/compare/v0.3.7...v0.3.8) - 2026-07-05

### Added

- *(config-lint)* prefer files globs over relevance for path-scoped rules ([#118](https://github.com/nickderobertis/llmlint/pull/118))

## [0.3.7](https://github.com/nickderobertis/llmlint/compare/v0.3.6...v0.3.7) - 2026-07-04

### Added

- log full run results and add the `history` command ([#116](https://github.com/nickderobertis/llmlint/pull/116))

## [0.3.6](https://github.com/nickderobertis/llmlint/compare/v0.3.5...v0.3.6) - 2026-07-03

### Fixed

- fall back to a oneharness beside the llmlint executable ([#114](https://github.com/nickderobertis/llmlint/pull/114))

## [0.3.5](https://github.com/nickderobertis/llmlint/compare/v0.3.4...v0.3.5) - 2026-07-03

### Fixed

- depend on oneharness-cli so pip install is a complete setup ([#112](https://github.com/nickderobertis/llmlint/pull/112))

## [0.3.4](https://github.com/nickderobertis/llmlint/compare/v0.3.3...v0.3.4) - 2026-07-03

### Fixed

- publish PyPI wheels as llmlint-cli ([#109](https://github.com/nickderobertis/llmlint/pull/109))

## [0.3.3](https://github.com/nickderobertis/llmlint/compare/v0.3.2...v0.3.3) - 2026-07-03

### Added

- distribute prebuilt binaries as PyPI wheels ([#107](https://github.com/nickderobertis/llmlint/pull/107))

## [0.3.2](https://github.com/nickderobertis/llmlint/compare/v0.3.1...v0.3.2) - 2026-07-03

### Added

- sign releases with Sigstore and make install.sh mirror-configurable ([#104](https://github.com/nickderobertis/llmlint/pull/104))

## [0.3.1](https://github.com/nickderobertis/llmlint/compare/v0.3.0...v0.3.1) - 2026-07-02

### Documentation

- document batching and cost vs performance in README ([#102](https://github.com/nickderobertis/llmlint/pull/102))

## [0.3.0](https://github.com/nickderobertis/llmlint/compare/v0.2.32...v0.3.0) - 2026-07-02

### Fixed

- [**breaking**] scope agents to their subtree and remove agent.files ([#99](https://github.com/nickderobertis/llmlint/pull/99))

## [0.2.32](https://github.com/nickderobertis/llmlint/compare/v0.2.31...v0.2.32) - 2026-07-02

### Added

- *(config-lint)* flag verbose rule descriptions and relevance conditions ([#97](https://github.com/nickderobertis/llmlint/pull/97))

## [0.2.31](https://github.com/nickderobertis/llmlint/compare/v0.2.30...v0.2.31) - 2026-07-01

### Added

- *(files)* default to linting the whole tree when no files block is set ([#95](https://github.com/nickderobertis/llmlint/pull/95))

## [0.2.30](https://github.com/nickderobertis/llmlint/compare/v0.2.29...v0.2.30) - 2026-07-01

### Documentation

- complete the prompt-template variables table in the README ([#93](https://github.com/nickderobertis/llmlint/pull/93))

## [0.2.29](https://github.com/nickderobertis/llmlint/compare/v0.2.28...v0.2.29) - 2026-07-01

### Added

- *(lint)* interactive live-progress view with agent-safe suppression ([#90](https://github.com/nickderobertis/llmlint/pull/90))

## [0.2.28](https://github.com/nickderobertis/llmlint/compare/v0.2.27...v0.2.28) - 2026-07-01

### Added

- add lint-config subcommand for linting llmlint configs ([#89](https://github.com/nickderobertis/llmlint/pull/89))

## [0.2.27](https://github.com/nickderobertis/llmlint/compare/v0.2.26...v0.2.27) - 2026-07-01

### Documentation

- surface not-relevant in headline report, split multi-judge screenshot ([#87](https://github.com/nickderobertis/llmlint/pull/87))

## [0.2.26](https://github.com/nickderobertis/llmlint/compare/v0.2.25...v0.2.26) - 2026-06-30

### Documentation

- don't require every rule to state both true and false ([#84](https://github.com/nickderobertis/llmlint/pull/84))

## [0.2.25](https://github.com/nickderobertis/llmlint/compare/v0.2.24...v0.2.25) - 2026-06-30

### Added

- scope rules per file with validation, rework, and deterministic ignores ([#80](https://github.com/nickderobertis/llmlint/pull/80))

## [0.2.24](https://github.com/nickderobertis/llmlint/compare/v0.2.23...v0.2.24) - 2026-06-30

### Added

- *(diff)* diff against a branch/ref/range via --diff-base and a config diff_base default ([#79](https://github.com/nickderobertis/llmlint/pull/79))

## [0.2.23](https://github.com/nickderobertis/llmlint/compare/v0.2.22...v0.2.23) - 2026-06-30

### Added

- add require_line_attribution rule option ([#76](https://github.com/nickderobertis/llmlint/pull/76))

### Fixed

- keep the --diff template block purely additive (no-diff prompt unchanged) ([#77](https://github.com/nickderobertis/llmlint/pull/77))

## [0.2.22](https://github.com/nickderobertis/llmlint/compare/v0.2.21...v0.2.22) - 2026-06-30

### Added

- add --diff to surface changed-line diffs in the judge prompt ([#74](https://github.com/nickderobertis/llmlint/pull/74))

## [0.2.21](https://github.com/nickderobertis/llmlint/compare/v0.2.20...v0.2.21) - 2026-06-30

### Fixed

- *(config)* relevance-gate the subtree cascade by the linted files ([#72](https://github.com/nickderobertis/llmlint/pull/72))

## [0.2.20](https://github.com/nickderobertis/llmlint/compare/v0.2.19...v0.2.20) - 2026-06-30

### Added

- *(config)* nest config discovery up the tree and cascade into subtrees ([#70](https://github.com/nickderobertis/llmlint/pull/70))

## [0.2.19](https://github.com/nickderobertis/llmlint/compare/v0.2.18...v0.2.19) - 2026-06-30

### Added

- *(config)* trace where each config item is defined ([#68](https://github.com/nickderobertis/llmlint/pull/68))

## [0.2.18](https://github.com/nickderobertis/llmlint/compare/v0.2.17...v0.2.18) - 2026-06-30

### Added

- add standalone check-ignores command for the fast linter loop ([#67](https://github.com/nickderobertis/llmlint/pull/67))
- balance rules evenly across judge batches ([#65](https://github.com/nickderobertis/llmlint/pull/65))

## [0.2.17](https://github.com/nickderobertis/llmlint/compare/v0.2.16...v0.2.17) - 2026-06-27

### Added

- require oneharness >= 0.3.0 and run it in read-only mode ([#63](https://github.com/nickderobertis/llmlint/pull/63))

## [0.2.16](https://github.com/nickderobertis/llmlint/compare/v0.2.15...v0.2.16) - 2026-06-26

### Added

- support block-scoped ignore directives ([#60](https://github.com/nickderobertis/llmlint/pull/60))

## [0.2.15](https://github.com/nickderobertis/llmlint/compare/v0.2.14...v0.2.15) - 2026-06-26

### Documentation

- add terminal screenshots for every command + lint verbosities ([#58](https://github.com/nickderobertis/llmlint/pull/58))

## [0.2.14](https://github.com/nickderobertis/llmlint/compare/v0.2.13...v0.2.14) - 2026-06-26

### Added

- render report color correctly on Windows + verify it on a real console ([#55](https://github.com/nickderobertis/llmlint/pull/55))

## [0.2.13](https://github.com/nickderobertis/llmlint/compare/v0.2.12...v0.2.13) - 2026-06-26

### Added

- add strict inline `llmlint: ignore` directives ([#51](https://github.com/nickderobertis/llmlint/pull/51))

## [0.2.12](https://github.com/nickderobertis/llmlint/compare/v0.2.11...v0.2.12) - 2026-06-26

### Added

- override plugin rules by name with `override: true` ([#52](https://github.com/nickderobertis/llmlint/pull/52))

## [0.2.11](https://github.com/nickderobertis/llmlint/compare/v0.2.10...v0.2.11) - 2026-06-26

### Added

- add relevance gating to the rule framework ([#49](https://github.com/nickderobertis/llmlint/pull/49))

## [0.2.10](https://github.com/nickderobertis/llmlint/compare/v0.2.9...v0.2.10) - 2026-06-25

### Documentation

- use lowercase json true/false in rule examples ([#47](https://github.com/nickderobertis/llmlint/pull/47))

## [0.2.9](https://github.com/nickderobertis/llmlint/compare/v0.2.8...v0.2.9) - 2026-06-25

### Documentation

- let screenshots carry the report output in the README ([#45](https://github.com/nickderobertis/llmlint/pull/45))

## [0.2.8](https://github.com/nickderobertis/llmlint/compare/v0.2.7...v0.2.8) - 2026-06-25

### Added

- colorized report and terminal screenshots via screencomp ([#42](https://github.com/nickderobertis/llmlint/pull/42))

## [0.2.7](https://github.com/nickderobertis/llmlint/compare/v0.2.6...v0.2.7) - 2026-06-25

### Added

- rationales option with strict verdict ordering and per-judge breakdown ([#40](https://github.com/nickderobertis/llmlint/pull/40))

## [0.2.6](https://github.com/nickderobertis/llmlint/compare/v0.2.5...v0.2.6) - 2026-06-25

### Fixed

- *(lint)* error on unknown --rule/--agent targets instead of a false green ([#36](https://github.com/nickderobertis/llmlint/pull/36))

## [0.2.5](https://github.com/nickderobertis/llmlint/compare/v0.2.4...v0.2.5) - 2026-06-25

### Added

- *(init)* publish a config JSON Schema, derived from the model, and reference it from init configs ([#37](https://github.com/nickderobertis/llmlint/pull/37))

## [0.2.4](https://github.com/nickderobertis/llmlint/compare/v0.2.3...v0.2.4) - 2026-06-25

### Added

- concise lint output by default, with -v for full detail and oneharness debug ([#34](https://github.com/nickderobertis/llmlint/pull/34))

## [0.2.3](https://github.com/nickderobertis/llmlint/compare/v0.2.2...v0.2.3) - 2026-06-25

### Fixed

- *(plugins)* bound transitive plugin resolution at depth 100 ([#31](https://github.com/nickderobertis/llmlint/pull/31))

## [0.2.2](https://github.com/nickderobertis/llmlint/compare/v0.2.1...v0.2.2) - 2026-06-25

### Documentation

- document prompt template variables in README ([#27](https://github.com/nickderobertis/llmlint/pull/27))

## [0.2.1](https://github.com/nickderobertis/llmlint/compare/v0.2.0...v0.2.1) - 2026-06-25

### Added

- reject an even number of judges in config validation ([#26](https://github.com/nickderobertis/llmlint/pull/26))

## [0.2.0](https://github.com/nickderobertis/llmlint/compare/v0.1.8...v0.2.0) - 2026-06-24

### Added

- [**breaking**] plugins config key with versioned, cached URL fetching ([#24](https://github.com/nickderobertis/llmlint/pull/24))

## [0.1.5](https://github.com/nickderobertis/llmlint/compare/v0.1.4...v0.1.5) - 2026-06-23

### Added

- publish to crates.io on release with post-publish verification ([#14](https://github.com/nickderobertis/llmlint/pull/14))

## [0.1.3](https://github.com/nickderobertis/llmlint/compare/v0.1.2...v0.1.3) - 2026-06-23

### Added

- fall back to oneharness default harness when agent leaves it unset ([#9](https://github.com/nickderobertis/llmlint/pull/9))

## [0.1.2](https://github.com/nickderobertis/llmlint/compare/v0.1.1...v0.1.2) - 2026-06-23

### Added

- initial llmlint — LLM-as-judge linter (Rust CLI)

### Fixed

- render target file paths with forward slashes on all platforms ([#1](https://github.com/nickderobertis/llmlint/pull/1))

## [0.1.1](https://github.com/nickderobertis/llmlint/compare/v0.1.0...v0.1.1) - 2026-06-23

### Added

- initial llmlint — LLM-as-judge linter (Rust CLI)

### Fixed

- render target file paths with forward slashes on all platforms ([#1](https://github.com/nickderobertis/llmlint/pull/1))

## [0.1.0](https://github.com/nickderobertis/llmlint/releases/tag/v0.1.0) - 2026-06-23

### Added

- initial llmlint — LLM-as-judge linter (Rust CLI)

### Fixed

- render target file paths with forward slashes on all platforms ([#1](https://github.com/nickderobertis/llmlint/pull/1))
