// Both of llmlint-test's SDKs as a person gets them: the package the release would
// publish, installed into an environment with nothing else in it, beside the built
// llmlint-test and llmlint in the form their own packages install them.

import assert from 'node:assert/strict';
import { copyFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { REPO_ROOT, SKIP, crateVersion, pyprojectFloor } from '../../../tests/npm-packaging/helpers.mjs';
import { browserPage, npmInstalled, succeeds, wheelInstalled } from '../../../tests/npm-packaging/sdks.mjs';

const VERSION = crateVersion('test');
const LLMLINT = join(REPO_ROOT, 'target/debug/llmlint');
const LLMLINT_TEST = join(REPO_ROOT, 'target/debug/llmlint-test');

test('the packed npm package, installed alone, answers through the @llmlint/test it brings, and nothing of llmlint\'s SDK', { skip: SKIP }, async (t) => {
  const installed = await npmInstalled(t, 'test-sdk', { cli: LLMLINT, test: LLMLINT_TEST });
  const { project, env, brought, needs } = installed;
  copyFileSync(join(REPO_ROOT, 'npm/ask-test-sdk.mjs'), join(project, 'ask-test-sdk.mjs'));
  // Only Node is on PATH: the llmlint-test that answers is the one beside the SDK.
  const said = await succeeds('node', ['ask-test-sdk.mjs'], { env, cwd: project });
  assert.match(said, /answered with the llmlint-test it found/);
  assert.deepEqual(brought, ['@llmlint/cli', '@llmlint/test', '@llmlint/test-sdk', 'oneharness-cli', ...needs].sort());

  // Component code: the types check, llmlint's documents inside among them, and what a
  // browser loads has nothing of Node's.
  const page = await browserPage(installed, [
    'import type { CaseRow, TestCasesOptions, TestLint } from "@llmlint/test-sdk/types";',
    'import * as types from "@llmlint/test-sdk/types";',
    'export const wrong = (row: CaseRow): boolean => !row.passed;',
    'export const judged = (lint: TestLint): number => lint.run?.outcomes.length ?? 0;',
    'export const asked: TestCasesOptions = { as_expected: "no", sort: "unexpected" };',
    '// @ts-expect-error: a case answered as expected or it did not.',
    'export const maybe: TestCasesOptions = { as_expected: "maybe" };',
    'console.log(Object.keys(types).length, asked, wrong, judged);',
    '',
  ].join('\n'));
  assert.doesNotMatch(page, /node:|child_process|require\(/);
  assert.ok(page.includes('unexpected'), page);
});

test('the wheel, installed alone, is typed and answers through the llmlint-test-cli it brings, and nothing of llmlint\'s SDK', { skip: SKIP }, async (t) => {
  const wheels = join(REPO_ROOT, 'dist/python/llmlint-test-sdk');
  const name = `llmlint_test_sdk-${VERSION}-py3-none-any.whl`;
  assert.deepEqual(readdirSync(wheels).filter((file) => file.endsWith('.whl')), [name]);
  const { asks, listed } = await wheelInstalled(t, 'llmlint-test-sdk', join(wheels, name), [
    { name: 'llmlint-cli', version: crateVersion('cli'), command: 'llmlint', binary: LLMLINT },
    { name: 'llmlint-test-cli', version: VERSION, command: 'llmlint-test', binary: LLMLINT_TEST, needs: [`llmlint-cli>=${pyprojectFloor('test')}`] },
  ]);
  assert.match(await asks(join(REPO_ROOT, '.github/scripts/ask_test_sdk.py')), /answered with the llmlint-test it found/);

  const others = ['annotated-types', 'pydantic', 'pydantic-core', 'typing-extensions', 'typing-inspection'];
  assert.deepEqual(listed, ['llmlint-cli', 'llmlint-test-cli', 'llmlint-test-sdk', ...others].sort());

  // As PEP 561 has it, a consumer's checker reads the types.
  assert.match(await asks('-m', 'zipfile', '-l', join(wheels, name)), /llmlint_test_sdk\/py\.typed/);
  const metadata = await asks('-c', 'from importlib.metadata import metadata as m; print(m("llmlint-test-sdk").items())');
  assert.ok(metadata.includes("('Classifier', 'Typing :: Typed')"), metadata);
  assert.ok(metadata.includes(`('Requires-Dist', 'llmlint-test-cli==${VERSION}')`), metadata);
});
