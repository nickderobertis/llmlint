# packages/ui

- Each entry point has one folder under `src/`, which stands for the React shape's `src/features/<feature>`; what
  several share is in `src/shared/`, and in `src/diff/` for diffs.
- **Answers are held to the tools' own schemas**: `src/generated/` is written by `scripts/generate.ts` from
  the bundles both tools commit, and `lint` fails where it is stale.
- **Only `src/tests/` may know llmlint-test.** No other folder imports from it, or holds a word, type or
  route of llmlint-test's: the explorer knows `TestParts` (`src/explorer/parts.ts`) alone, whose words
  come with the parts. `ui-e2e/tests/package.spec.ts` reads every file each entry point reaches.
- **Every address is drawn by `ExternalLink` or `OwnLink`** (`src/shared/ui.tsx`): the first links only http
  and https and holds the arrow's room, so links that arrive after their rows move nothing.
- **Layouts follow a view's own width**: container queries on `.llmlint-view`, or `useWidth` where what is
  shown differs. Never a media query.
- **A diff's copied text is its own.** What is shown beside it carries `ASIDE`, and what stands for lines of
  the patch shown another way carries `data-llmlint-copy` (`src/diff/copy.ts`).
- A filter is sent under its command-line name with `_` for `-` (`discovered_by`, `as_expected`).
- `test/` runs in happy-dom, which lays nothing out: what depends on size, colour or focus order is
  `ui-e2e`'s, over the packed package (`just ui-browser` installs its browser). Both read the histories in `ui-fixtures`.
