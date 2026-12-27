# tests/history-scale/AGENTS.md

What history costs at a real size, and the two budgets that hold it.

- **`generate DIR [RUNS [REPOSITORIES]]`** (`src/lib.rs`) writes a made-up history, of
  10,000 runs over 40 repositories unless told other numbers, through
  `llmlint::history::History::record`, the recorder a real `lint` ends in, so it is
  always a history the current llmlint writes. Any project that needs a large
  history uses it rather than a store of its own.
- **`measure`** records `telemetry/history.json`: the disk 200 real runs of the
  binary leave (never the generator's), and the seconds each question takes over
  the generated history. It checks that every answer is whole and judges no figure;
  `budgets.yaml` does.
- The `build` target makes optimized binaries in `target/history-scale`, because the
  figure is what a person waits for and a debug build takes several times as long.
