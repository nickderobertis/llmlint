# tests/npm-packaging/AGENTS.md

Journeys for the npm tooling in `npm/` (one set of scripts for `@llmlint/cli`
and `@llmlint/test`), driven as the release workflows drive it: real `node`,
real `npm`, against `registry.mjs`, an in-process stand-in registry (packument,
tarball, publish, whoami). Unix-only; Windows is proved by release.yml's
`verify-npm` lane.

- `build.test.mjs` — `npm/build.mjs` stamps five tarballs per package from
  release archives (checksums verified, binaries executable, os/cpu, version
  from Cargo.toml, floor from pyproject.toml), and builds nothing from a
  missing archive or one not matching its `.sha256`.
- `publish.test.mjs` — platform packages before the launcher, only versions
  npm lacks, a refused credential or unreachable registry fails, and
  `@llmlint/test` waits for a satisfying `@llmlint/cli`, ending unpublished
  (`published=false`) when none comes; `npm/pending.mjs` dispatches the
  recovery for the newest waiting release.
- `launchers.test.mjs` — args, streams and exit status pass through; each
  launcher wires its npm dependency's command (PATH + override variable) and
  leaves a user-set variable exactly as set; global and `npx` installs; an
  unsupported platform or missing platform package exits naming the routes.
- `verify.test.mjs` — `npm/verify.mjs` passes a good publish (version, smoke
  commands, dependency chain) and fails, naming package and version, on a
  version that never appears, another reported version, or a failing command.
- `e2e/real.test.mjs` (`e2e` target) — the real built binaries through the
  launchers, with the real `oneharness-cli` pinned to
  `llmlint-test/oneharness-version` and mirrored from npmjs into the stand-in.

`test` depends on `e2e`, so the gate runs both. Stand-ins are Node scripts,
not shell, so they never enter the shell coverage floor.
