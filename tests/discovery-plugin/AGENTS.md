# tests/discovery-plugin/AGENTS.md

A discovery plugin over a folder of made-up documents from another machine:
`bun plugin.mjs <folder> [options]`. `plugin.mjs` is the README's worked example, so
it stays short, needs nothing but `bun` or `node`, and knows only what `llmlint
schema` prints; everything a test asks of it beyond that is `misbehave.mjs`'s.

`documents/` holds a run whose id is of the older form, one with a diff and a
conversation, one outside any repository, and a rule set no run was judged by. None
has a checkout here. The dates are fixed: ask with `--since`.

Options, each given in the entry's `command`:

- `--as MODE`: `unreachable`, `hang` (with a process of its own), `hang-after-first`
  (once it has a cursor), `leave-behind` (answers, and leaves a process running), `crash`, `fail-after-answering`, `invalid`, `cut-short`,
  `endless` (over the size limit), `unknown-version`, `stuck` (more, and no
  cursor to get it by), `of-another` (another run's text), or an error kind (`config`,
  `auth`, `rate-limited`, `unavailable`). Each also writes a marked credential to
  standard error, and beside an error's kind, for a test to look for.
- `--answer TEXT`: that, exactly, whatever is asked.
- `--at-once N`: runs in one answer, the rest left as `more`.
- `--path FILE` and `--session ID`: name that file in every path, directory and
  store, that session in every conversation, and `file:` and `javascript:` addresses.
- `--grown`: members nobody declared, in every object.
- `--log FILE`: a line for each start with its request, arguments, environment and
  directory, and the processes it hangs in or leaves.
