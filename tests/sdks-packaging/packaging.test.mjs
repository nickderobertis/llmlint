// Both SDKs as a person gets them: the package the release would publish,
// installed into an environment with nothing else in it, beside the built
// llmlint in the form its own package installs it.

import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { REPO_ROOT, SKIP, crateVersion, run, scratch } from '../npm-packaging/helpers.mjs';
import { browserPage, npmInstalled, succeeds, wheelInstalled } from '../npm-packaging/sdks.mjs';

const VERSION = crateVersion('cli');
const LLMLINT = join(REPO_ROOT, 'target/debug/llmlint');

test('the packed npm package, installed alone, answers through the @llmlint/cli it brings, and nothing of a UI', { skip: SKIP }, async (t) => {
  const installed = await npmInstalled(t, 'sdk', { cli: LLMLINT });
  const { project, env, brought, needs } = installed;
  copyFileSync(join(REPO_ROOT, 'npm/ask-sdk.mjs'), join(project, 'ask-sdk.mjs'));
  // Only Node is on PATH: the llmlint that answers is the one beside the SDK.
  const said = await succeeds('node', ['ask-sdk.mjs'], { env, cwd: project });
  assert.match(said, /answered with the llmlint it found/);
  assert.deepEqual(brought, ['@llmlint/cli', '@llmlint/sdk', 'oneharness-cli', ...needs].sort());

  // Component code: the types check, and what a browser loads has nothing of Node's.
  const page = await browserPage(installed, [
    'import type { HistoryRunsOptions, RunRow } from "@llmlint/sdk/types";',
    'import * as types from "@llmlint/sdk/types";',
    'export const failed = (row: RunRow): boolean => row.counts.fail > 0;',
    'export const asked: HistoryRunsOptions = { outcome: "fail", sort: "newest" };',
    '// @ts-expect-error: no run comes out "broken".',
    'export const wrong: HistoryRunsOptions = { outcome: "broken" };',
    'console.log(Object.keys(types).length, asked, failed);',
    '',
  ].join('\n'));
  assert.doesNotMatch(page, /node:|child_process|require\(/);
  assert.ok(page.includes('newest'), page);
});

test('the wheel, installed alone, is typed and answers through the llmlint-cli it brings, and nothing of a UI', { skip: SKIP }, async (t) => {
  const wheels = join(REPO_ROOT, 'dist/python/llmlint-sdk');
  const name = `llmlint_sdk-${VERSION}-py3-none-any.whl`;
  assert.deepEqual(readdirSync(wheels).filter((file) => file.endsWith('.whl')), [name]);
  const command = { name: 'llmlint-cli', version: VERSION, command: 'llmlint', binary: LLMLINT };
  const { asks, listed } = await wheelInstalled(t, 'llmlint-sdk', join(wheels, name), [command]);
  assert.match(await asks(join(REPO_ROOT, '.github/scripts/ask_sdk.py')), /answered with the llmlint it found/);

  const needed = ['annotated-types', 'llmlint-cli', 'llmlint-sdk', 'pydantic', 'pydantic-core', 'typing-extensions', 'typing-inspection'];
  assert.deepEqual(listed, needed);

  // As PEP 561 has it, a consumer's checker reads the types.
  assert.match(await asks('-m', 'zipfile', '-l', join(wheels, name)), /llmlint_sdk\/py\.typed/);
  const metadata = await asks('-c', 'from importlib.metadata import metadata as m; print(m("llmlint-sdk").items())');
  assert.ok(metadata.includes("('Classifier', 'Typing :: Typed')"), metadata);
  assert.ok(metadata.includes(`('Requires-Dist', 'llmlint-cli==${VERSION}')`), metadata);
});

test('a wheel is built alone at its program\'s version, and a build that fails says so', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const out = join(dir, 'dist');
  const sdk = join(dir, 'sdk');
  for (const folder of [out, join(sdk, 'made_up_sdk')]) mkdirSync(folder, { recursive: true });
  writeFileSync(join(sdk, 'made_up_sdk/__init__.py'), '');
  writeFileSync(join(dir, 'Cargo.toml'), '[package]\nname = "made-up"\nversion = "1.2.3"\n');
  writeFileSync(join(out, 'made_up_sdk-1.2.2-py3-none-any.whl'), 'an older one');
  const manifest = readFileSync(join(REPO_ROOT, 'sdks/python/pyproject.toml'), 'utf8').replaceAll('llmlint_sdk', 'made_up_sdk').replace('"llmlint-sdk"', '"made-up-sdk"').replace(/^readme = .*$/m, '');
  const wheel = (text) => {
    writeFileSync(join(sdk, 'pyproject.toml'), text);
    return run('bun', [join(REPO_ROOT, 'tools/python/uv.mjs'), 'run', 'python', '-m', 'sdk_tools.wheel', sdk, '--cargo', join(dir, 'Cargo.toml'), '--program', 'made-up-cli', '--out', out], { env: { ...process.env, UV_OFFLINE: '1' }, cwd: REPO_ROOT });
  };
  const built = await wheel(manifest);
  assert.equal(built.status, 0, built.stderr);
  assert.deepEqual(readdirSync(out).filter((file) => file.endsWith('.whl')), ['made_up_sdk-1.2.3-py3-none-any.whl']);

  const broken = await wheel(manifest.replace('hatchling.build', 'absent.build'));
  assert.equal(broken.status, 1);
  assert.match(broken.stderr, /sdk-wheel: .*returned non-zero exit status.*; mend that, then build again/);
});
