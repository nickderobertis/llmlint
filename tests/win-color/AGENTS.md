# tests/win-color/AGENTS.md

## Windows color-rendering tier (`win-console-color.ps1`)

Color has two separable questions: does llmlint **emit** the right ANSI, and does
a terminal **render** it? The first is platform-independent and already covered —
the hermetic e2e (`color_is_off_when_piped_but_forced_by_color_always`) and the
screenshot tooling both assert the escape bytes. The second is the one that can
actually break on Windows: a legacy console (no virtual-terminal processing)
prints bare ANSI as `<-[31m` garbage. llmlint routes its report through anstream's
`AutoStream` (enable VT, else translate to Win32 console attribute calls) so it
renders; this tier proves that end result.

- **What it covers that nothing else does:** a *real Windows console*
  interpreting llmlint's color — the release binary against the mock-oneharness
  fixture, read back cell by cell. A pre-`AutoStream` build (bare ANSI, VT off)
  leaves raw escapes in the buffer and fails here.
- **It is a gate, not informational.** A Windows rendering regression is a hard
  failure. Run it with `just win-color`; CI runs it on `windows-latest`
  (`.github/workflows/win-color.yml`). It needs no harness CLI, auth, or
  oneharness — only the binary + the fixture — so unlike the live tier it is free;
  it runs on every PR whose change selects the `win-color` project (the
  workflow's `route` job).

