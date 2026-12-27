# tests/discovery-plugin/AGENTS.md

A discovery plugin over a folder of made-up documents from another machine:
`bun plugin.mjs <folder> [options]`. `plugin.mjs` is the README's worked example, so
it stays short, needs nothing but `bun` or `node`, and knows only what `llmlint
schema` prints; everything a test asks of it beyond that is `misbehave.mjs`'s.

`documents/` holds a run whose id is of the older form, one with a diff and a
conversation, one outside any repository, and a rule set no run was judged by. The
last two of those runs each have a rule another file overrides, one of them giving
that place an address of its own. None has a checkout here. The dates are fixed: ask with `--since`.

What a test can tell it to be, by options in the entry's `command`, is at the head of
`misbehave.mjs`. Whatever fails also writes a marked credential to standard error,
so that a journey can look for it everywhere llmlint writes.
