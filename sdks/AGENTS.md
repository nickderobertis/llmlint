# sdks/AGENTS.md: the sdk-typescript and sdk-python projects

`@llmlint/sdk` and `llmlint-sdk`: one typed function for each question `llmlint
history` and `llmlint rules --all` answer. The Rust SDK is the crate's own
`llmlint::history`.

- **An SDK runs the program and nothing else.** It reimplements no question, reads
  no store, config or plugin registration, and opens no path from a record: a
  setting it is not given is the program's to find. What a caller needs beyond that
  belongs in the command first.
- **Same names everywhere.** An option is its flag's name with underscores, in
  TypeScript too, as the documents spell their members; a function is its command's
  words. `tests/sdks/` reads both off the built program's help, so a question or a
  flag added to the command fails there until both SDKs and a case have it.
- **`generated` is written, never edited**: the types and schemas from
  `tests/fixtures/document_schemas/bundle.json`, and the source that finds and runs
  a program from `tools/`. Regenerate with `bun sdks/typescript/scripts/generate.ts`
  and `bun tools/python/uv.mjs run python sdks/python/generate.py`. What is copied
  names no tool, because llmlint-test's SDKs are made from it too.
- **`@llmlint/sdk/types` reaches no module that imports Node's**, not even for a
  type: a component library writes these declarations into its own.
- **Versions are stamped when packed** (`npm/build.mjs sdk`,
  `tools/python/sdk_tools/wheel.py`): the manifests here hold none, and each
  package needs the llmlint of exactly its own version. The crate packages these
  sources so that release-plz releases a change to one SDK alone; a new source
  folder goes in `Cargo.toml`'s `include`.
- Python here is 3.12, the oldest llmlint-sdk supports, so that nothing newer slips
  in.
