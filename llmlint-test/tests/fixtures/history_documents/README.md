# Example history documents

Made-up examples of every document `src/documents.rs` declares, which its tests,
both SDKs under `sdks/` and mock pages read. A file is named for its document, with
what sets it apart after the first dot (`test-suite.errored.json` is a
`test-suite`).

They continue the story of llmlint's own examples
(`tests/fixtures/history_documents/` at the repository root): the same
repositories and the same rules under the same ids, so a rule's tests here join
to its history there.

| Suite run | Repository | Came through | Cases |
| --- | --- | --- | --- |
| `20260706T101500Z-a1b2c` | storefront | `local` | one passes with every kind of expectation but `relevant`; one fails, since llmlint let a bare error code pass |
| `20260706T112005Z-b2c3d` | billing | `build-server` | one passes while llmlint also fails a rule it expects nothing of; one ends before llmlint runs, with its reason |
