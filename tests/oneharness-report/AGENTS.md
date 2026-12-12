# tests/oneharness-report/AGENTS.md

The gate's proof that llmlint reads the `oneharness config` report of the
newest release a fresh install resolves: the built `llmlint fingerprint` (and
`--judgment`) must exit 0 against the released oneharness at the justfile's
`oneharness-cli-report-version` pin. The reader must admit top-level report
entries it does not know, since oneharness adds them without a schema bump.

- **Offline, in the gate.** `just bootstrap` installs the pin under `.dev/`
  (`tests/real-oneharness/install-oneharness.sh oneharness-cli-report-version`);
  a missing install fails naming that command, never a skip.
- **Its own project, apart from `real-oneharness`.** It drives a real host
  tool, so it sits behind its own inputs: llmlint (the reader it exercises) and
  the justfile (the pin). An edit to the installer or that tier's offline shell
  tests never runs it.
- **Raise the pin** when a newer oneharness ships a report shape; the captured
  reports in `tests/fixtures/oneharness_config/` hold the unit-level reader.
