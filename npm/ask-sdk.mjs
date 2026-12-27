// Questions a consumer asks the @llmlint/sdk installed in this file's project,
// answered by the llmlint it finds there: npm/verify.mjs copies this into the
// project it installs the published package into, and tests/sdks-packaging into
// one with the package it packed. Exits non-zero where an answer is not llmlint's.
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { LlmlintError, historyOverview, historyRun, ruleSet } from '@llmlint/sdk';
import '@llmlint/sdk/types';

const cwd = mkdtempSync(join(tmpdir(), 'llmlint-sdk-ask-'));
try {
  writeFileSync(join(cwd, 'llmlint.yml'), 'version: 1\nrules:\n  - { name: small_functions, description: Functions are small. }\n');
  const { rules } = await ruleSet({ cwd });
  assert.deepEqual(rules.map((rule) => rule.name), ['small_functions']);
  const nowhere = { dir: join(cwd, 'history'), discovery: [] };
  const { totals } = await historyOverview(nowhere);
  assert.deepEqual(totals, { runs: 0, rules: 0, failing_rules: 0 });
  await assert.rejects(historyRun('none', nowhere), (error) => error instanceof LlmlintError && error.exitCode === 2);
  console.log('@llmlint/sdk answered with the llmlint it found');
} finally {
  rmSync(cwd, { recursive: true, force: true });
}
