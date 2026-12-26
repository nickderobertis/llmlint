# tests/e2e/released/AGENTS.md

What history promises about tools llmlint does not build, each driven as
released, at the justfile's pins:

- **`older-llmlint-cli-version`**: an llmlint from before history moved lists and
  deletes records in the same directory. Never raise the pin past 0.4.25, the
  last one that does.
- **`oneharness-cli-report-version`**: its own history store and `history show`,
  with only the provider process doubled (oneharness's deterministic responder).
- **`onevcs-cli-version`**: `onevcs link`, held to `llmlint::history::MIN_ONEVCS`.

**Offline, in the gate.** `just bootstrap` installs the three under `.dev/`; a
missing one fails naming that command, never a skip. The stand-ins for broken
installs are `tests/e2e/history_links.rs`'s.
