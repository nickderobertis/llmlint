// The route predicts `cross` and the Mac lane from the justfile's check-portable
// recipe itself, so the prediction and the recipe cannot name different targets
// or exclusions; a recipe whose two Nx lines disagree is refused, not guessed.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { root } from '../workflow-graph.mjs';
import { portableTier } from '../ci-route.mjs';

const repo = fileURLToPath(root);

test('the route reads check-portable\'s targets and exclusions from the recipe', () => {
  assert.deepEqual(portableTier(repo), { targets: ['format', 'lint', 'test'], excluded: ['coverage-driver', 'shell-tools', 'release-plz', 'history-scale', 'llmlint-test-history-scale', 'ui-e2e', 'llmlint-ui-explorer-e2e', 'llmlint-ui-packaging'] });
});

test('a check-portable recipe whose sweep and affected lines disagree is refused', () => {
  const dir = mkdtempSync(join(process.env.ONEPIPELINE_NODE_SCRATCH_DIR ?? tmpdir(), 'portable-'));
  try {
    const justfile = readFileSync(join(repo, 'justfile'), 'utf8');
    const drifted = justfile.replace(/(affected --base="\$tier" -t format lint test --exclude=coverage-driver,shell-tools,release-plz,history-scale,llmlint-test-history-scale,ui-e2e,llmlint-ui-explorer-e2e,llmlint-ui-packaging)/, '$1,bench');
    assert.notEqual(drifted, justfile, 'the fixture edits the affected line');
    writeFileSync(join(dir, 'justfile'), drifted);
    assert.throws(() => portableTier(dir), /justfile check-portable: expected one/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
