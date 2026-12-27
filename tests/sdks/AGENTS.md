# tests/sdks/AGENTS.md: the sdks-conformance project

Every SDK asked what the command line is asked, over one history real lints
recorded, and held to the same document or refusal. The core that asks and compares
is `tools/typescript/src/conformance.ts`, which knows no tool; what is llmlint's is
here.

- **A case per option** (`cases.ts`). `unlike` is the options that must give another
  answer: without it, an SDK that drops the option would pass. `null` is for an
  option nothing in the document can show, and says why beside it.
- **A question or a flag the help lists and no case gives fails.** Add the option to
  both SDKs, to `src/main.rs`, which answers for the Rust library, and a case.
- A case that `changes` the history gives each asker a copy of its own.
