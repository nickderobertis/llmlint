// Both SDKs as a person gets them: the package the release would publish,
// installed into an environment with nothing else in it, beside the built
// llmlint in the form its own package installs it.

import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

import { startRegistry } from '../npm-packaging/registry.mjs';
import {
  REPO_ROOT, SKIP, binariesWith, build, crateVersion, node, oneharnessCli, pyprojectFloor, releaseArchives, run, scratch, world,
} from '../npm-packaging/helpers.mjs';

const VERSION = crateVersion('cli');
const LLMLINT = join(REPO_ROOT, 'target/debug/llmlint');

async function succeeds(program, args, options) {
  const ran = await run(program, args, options);
  assert.equal(ran.status, 0, `${program} ${args.join(' ')}: ${ran.stdout}${ran.stderr}`);
  return ran.stdout;
}

// The packages of `name` and what they need, from where this repository's own
// install of them put each.
function installedTree(name, from) {
  const manifest = createRequire(from).resolve(`${name}/package.json`);
  const { version, dependencies = {} } = JSON.parse(readFileSync(manifest, 'utf8'));
  return [{ name, version, dir: dirname(manifest) }, ...Object.keys(dependencies).flatMap((each) => installedTree(each, manifest))];
}

test('the packed npm package, installed alone, answers through the @llmlint/cli it brings, and nothing of a UI', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await startRegistry();
  t.after(() => registry.close());
  const w = world(dir, registry);
  registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), w.env));
  const archives = releaseArchives(join(dir, 'archives'), 'cli', VERSION, binariesWith(readFileSync(LLMLINT), 'cli'));
  const cli = await build('cli', archives, dir, w.env);
  const packed = join(dir, 'sdk');
  const built = await node('npm/build.mjs', ['sdk', '--out', packed], { env: w.env });
  assert.equal(built.status, 0, built.stderr);
  const tree = installedTree('ajv', join(REPO_ROOT, 'sdks/typescript/package.json'));
  for (const { dir: from } of tree) {
    const [{ filename }] = JSON.parse(await succeeds('npm', ['pack', from, '--ignore-scripts', '--pack-destination', dir, '--json'], { env: w.env }));
    registry.add(readFileSync(join(dir, filename)));
  }
  for (const tarball of [...cli.tarballs, built.stdout.trim()]) registry.add(readFileSync(tarball));

  const project = join(dir, 'project');
  mkdirSync(project);
  writeFileSync(join(project, 'package.json'), '{ "name": "consumer", "private": true }\n');
  await succeeds('npm', ['install', `@llmlint/sdk@${VERSION}`], { env: w.env, cwd: project });
  copyFileSync(join(REPO_ROOT, 'npm/ask-sdk.mjs'), join(project, 'ask-sdk.mjs'));
  // Only Node is on PATH: the llmlint that answers is the one beside the SDK.
  const said = await succeeds('node', ['ask-sdk.mjs'], { env: w.env, cwd: project });
  assert.match(said, /answered with the llmlint it found/);

  const lock = JSON.parse(readFileSync(join(project, 'package-lock.json'), 'utf8'));
  const brought = Object.entries(lock.packages).filter(([path, { optional, os }]) => path && !(optional && os)).map(([path]) => path.replace(/^.*node_modules\//, ''));
  assert.deepEqual(brought.sort(), ['@llmlint/cli', '@llmlint/sdk', 'oneharness-cli', ...tree.map(({ name }) => name)].sort());

  // Component code: the types check, and what a browser loads has nothing of Node's.
  writeFileSync(join(project, 'page.ts'), [
    'import type { HistoryRunsOptions, RunRow } from "@llmlint/sdk/types";',
    'import * as types from "@llmlint/sdk/types";',
    'export const failed = (row: RunRow): boolean => row.counts.fail > 0;',
    'export const asked: HistoryRunsOptions = { outcome: "fail", sort: "newest" };',
    '// @ts-expect-error: no run comes out "broken".',
    'export const wrong: HistoryRunsOptions = { outcome: "broken" };',
    'console.log(Object.keys(types).length, asked, failed);',
    '',
  ].join('\n'));
  const compiled = ['--noEmit', '--strict', '--module', 'preserve', '--moduleResolution', 'bundler', '--target', 'es2022', '--lib', 'es2022,dom', 'page.ts'];
  await succeeds(process.execPath, [join(REPO_ROOT, 'node_modules/typescript/bin/tsc'), ...compiled], { env: w.env, cwd: project });
  const { PATH } = process.env;
  await succeeds('bun', ['build', 'page.ts', '--target', 'browser', '--outfile', 'page.js'], { env: { ...w.env, PATH }, cwd: project });
  const page = readFileSync(join(project, 'page.js'), 'utf8');
  assert.doesNotMatch(page, /node:|child_process|require\(/);
  assert.ok(page.includes('newest'), page);
});

// llmlint-cli's wheel as maturin lays out a binary's: the command among its scripts.
const CLI_WHEEL = `
import sys, zipfile
out, version, binary = sys.argv[1:]
info = f"llmlint_cli-{version}.dist-info"
with zipfile.ZipFile(f"{out}/llmlint_cli-{version}-py3-none-any.whl", "w") as wheel:
    script = zipfile.ZipInfo(f"llmlint_cli-{version}.data/scripts/llmlint")
    script.external_attr = 0o100755 << 16
    wheel.writestr(script, open(binary, "rb").read())
    wheel.writestr(f"{info}/METADATA", f"Metadata-Version: 2.1\\nName: llmlint-cli\\nVersion: {version}\\n")
    wheel.writestr(f"{info}/WHEEL", "Wheel-Version: 1.0\\nGenerator: test\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n")
    wheel.writestr(f"{info}/RECORD", "")
`;

test('the wheel, installed alone, is typed and answers through the llmlint-cli it brings, and nothing of a UI', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const wheels = join(REPO_ROOT, 'dist/python/llmlint-sdk');
  const name = `llmlint_sdk-${VERSION}-py3-none-any.whl`;
  assert.deepEqual(readdirSync(wheels).filter((file) => file.endsWith('.whl')), [name]);
  const env = { ...process.env, UV_PROJECT_ENVIRONMENT: join(dir, 'venv'), VIRTUAL_ENV: join(dir, 'venv') };
  delete env.LLMLINT_BIN;
  const uv = (...args) => succeeds('bun', [join(REPO_ROOT, 'tools/python/uv.mjs'), 'uv', ...args], { env, cwd: REPO_ROOT });
  // What it needs of others, at the locked versions `just bootstrap` fetched.
  await uv('sync', '--quiet', '--offline', '--frozen', '--no-dev', '--no-install-workspace', '--package', 'llmlint-sdk');
  await succeeds(join(dir, 'venv/bin/python'), ['-c', CLI_WHEEL, dir, VERSION, LLMLINT], { env });
  await uv('pip', 'install', '--quiet', '--offline', '--no-index', '--find-links', dir, join(wheels, name));

  const python = join(dir, 'venv/bin/python');
  const bare = { HOME: dir, PATH: '/nonexistent' };
  const said = await succeeds(python, [join(REPO_ROOT, '.github/scripts/ask_sdk.py')], { env: bare, cwd: dir });
  assert.match(said, /answered with the llmlint it found/);

  const listed = JSON.parse(await uv('pip', 'list', '--format', 'json')).map((each) => each.name);
  const needed = ['annotated-types', 'llmlint-cli', 'llmlint-sdk', 'pydantic', 'pydantic-core', 'typing-extensions', 'typing-inspection'];
  assert.deepEqual(listed.sort(), needed);

  // As PEP 561 has it, a consumer's checker reads the types.
  const inside = await succeeds(python, ['-m', 'zipfile', '-l', join(wheels, name)], { env: bare });
  assert.match(inside, /llmlint_sdk\/py\.typed/);
  const metadata = await succeeds(python, ['-c', 'from importlib.metadata import metadata as m; print(m("llmlint-sdk").items())'], { env: bare });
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
