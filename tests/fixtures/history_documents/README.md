# Example history documents

Made-up examples of every document `src/history/documents.rs` declares, which
its tests, `sdks/typescript` and mock pages read. A file is named for its
document, with what sets it apart after the first dot
(`history-run.errored.json` is a `history-run`).

They tell one story, so an id, a count or a digest in one file means the same in
every other. Three repositories use the rules of `acme/shared-rules`;
`acme/storefront` and `acme/billing` each add a rule named `money_is_exact`, and
the two stay two rules.

| Run | Repository | Came through | What it shows |
| --- | --- | --- | --- |
| `20260612T080000Z-0a1b2` | never recorded | `local` | an older llmlint's record, most facts missing |
| `20260701T101530Z-1c2d3` | storefront | `local` | two rules skipped; the old wording of `docs_match_behavior` |
| `20260702T164500Z-2e3f4` | shared-rules | `laptop-archive` | whole files judged, a rule ignored; the plugin has since become unavailable |
| `20260705T142210Z-3a4b5` | storefront | `local` | the working tree judged: a split vote that fails, a pass, a rule not relevant |
| `20260706T091244Z-4c5d6` | billing | `build-server` | a failure, a judge that never answered, a diff whose text was not kept |

`history-list.first-page.json` has a page after it: the same history as a machine
with no discovery plugin lists it, one row at a time.
