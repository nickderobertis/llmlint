# llmlint-test/tests/history-scale/AGENTS.md

`llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS]` writes a
made-up history of suite runs into `DIR`: by default 500 of 40 repositories, over 10,000
lint runs. With `one-suite SUITE_RUNS CASES CASE_RUNS` in place of `RUNS` it writes one
repository's suite, run that often: once whole and else a few of its cases, one of them
every time.

- The lint runs are `GENERATOR`'s, the built `llmlint-history-scale`
  (`tests/history-scale`), and the suite runs go through `History::record`, so both
  stores are always ones the current tools write. Neither crate of llmlint's is
  linked: both are programs here.
- It measures nothing and holds no budget. What times the questions over this
  history gets it by running this program.
- Every tenth suite run judged every rule, as `run --all-rules` does; the others only
  what their cases expect.
