# llmlint-test/tests/discovery-plugin/AGENTS.md

A discovery plugin over a folder of made-up suite runs from another machine: `bun
plugin.mjs <folder> [options]`. `plugin.mjs` is llmlint-test's README's worked example,
so it stays short, needs nothing but `bun` or `node`, and knows only what `llmlint-test
schema` prints; everything a test asks of it beyond that is `misbehave.mjs`'s.

`documents/` holds two suite runs. One is outside any repository, and its case ended
before llmlint ran. The other is of `github.com/acme/shop`: its case has a lint run, a
diff and a conversation, and llmlint also judged a rule the case expects nothing of. The
rules, wordings and repository are those of the journeys' own shop
(`tests/e2e/journeys/history.rs`), so that both sides test one rule. The dates are fixed:
ask with `--since`.

Options that are the same whatever a plugin gives come from llmlint's own
`tests/discovery-plugin/misbehave.mjs`, an input here and no edge. A new one goes there
unless it names llmlint-test's documents.
