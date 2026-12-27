# llmlint-test/tests/history-scale/AGENTS.md

`llmlint-test-history-scale generate DIR LLMLINT GENERATOR [RUNS|one-suite]` writes a
made-up history of suite runs into `DIR`: by default 500 of 40 repositories, over 10,000
lint runs; with `one-suite`, 500 runs of one repository's 200 cases, 5,000 case runs in
all, one run being the whole suite and one case being in every run.

- The lint runs are `GENERATOR`'s, the built `llmlint-history-scale`
  (`tests/history-scale`), and the suite runs go through `History::record`, so both
  stores are always ones the current tools write. Neither crate of llmlint's is
  linked: both are programs here.
- It measures nothing and holds no budget. What times the questions over this
  history gets it by running this program.
- Every tenth suite run judged every rule, as `run --all-rules` does; the others only
  what their cases expect.
