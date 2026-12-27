// Questions a consumer asks the @llmlint/test-sdk installed in this file's project,
// answered by the llmlint-test it finds there: npm/verify.mjs copies this into the
// project it installs the published package into, and llmlint-test's sdks-packaging
// journeys into one with the package they packed. Exits non-zero where an answer is
// not llmlint-test's.
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { LlmlintTestError, testSuite, testSuites } from '@llmlint/test-sdk';
import '@llmlint/test-sdk/types';

const folder = mkdtempSync(join(tmpdir(), 'llmlint-test-sdk-ask-'));
try {
  const nowhere = { dir: join(folder, 'history'), discovery: [] };
  const { rows, total } = await testSuites(nowhere);
  assert.deepEqual({ rows, total }, { rows: [], total: 0 });
  await assert.rejects(testSuite('none', nowhere), (error) => error instanceof LlmlintTestError && error.exitCode === 2);
  console.log('@llmlint/test-sdk answered with the llmlint-test it found');
} finally {
  rmSync(folder, { recursive: true, force: true });
}
