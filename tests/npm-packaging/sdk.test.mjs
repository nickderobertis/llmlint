// @llmlint/sdk through the same scripts as the commands: packed from what its
// build wrote at Cargo.toml's version, needing the @llmlint/cli of that version;
// published once, and only as build.mjs packed it; then installed and asked by
// verify.mjs. The modules here are stand-ins for what its build writes: the real
// ones, and what they answer, are sdks-packaging's.

import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { startRegistry } from './registry.mjs';
import {
  REPO_ROOT, SKIP, binariesWith, build, checkoutAt, llmlintStandIn, node, oneharnessCli, pyprojectFloor, releaseArchives, run, scratch, world,
} from './helpers.mjs';
import { tarballContents } from '../../npm/packages.mjs';

const VERSION = '7.8.9';
const FILES = ['dist/index.mjs', 'dist/index.d.mts', 'dist/types.mjs', 'dist/types.d.mts'];
const REFUSED = 2;

// Answers npm/ask-sdk.mjs as the real module would, for as long as `answers`.
const module = (answers) => `
export class LlmlintError extends Error { exitCode = 2; }
export const ruleSet = async () => ({ rules: [{ name: '${answers ? 'small_functions' : 'another'}' }] });
export const historyOverview = async () => ({ totals: { runs: 0, rules: 0, failing_rules: 0 } });
export const historyRun = async () => { throw new LlmlintError('no run'); };
`;

// A checkout of release VERSION whose SDK is built.
function released(dir, { answers = true } = {}) {
  const root = checkoutAt(join(dir, 'checkout'), 'cli', VERSION);
  for (const file of ['package.json', 'README.md']) cpSync(join(REPO_ROOT, 'sdks/typescript', file), join(root, 'sdks/typescript', file));
  const manifest = join(root, 'sdks/typescript/package.json');
  // Its real dependency would come from the public registry.
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest, 'utf8')), dependencies: {} }));
  mkdirSync(join(root, 'sdks/typescript/dist'));
  for (const file of FILES) writeFileSync(join(root, 'sdks/typescript', file), file.endsWith('index.mjs') ? module(answers) : 'export {};\n');
  return root;
}

async function started(t, options) {
  const dir = scratch(t);
  const registry = await startRegistry();
  t.after(() => registry.close());
  const root = released(dir, options);
  const w = world(dir, registry);
  const script = (name, args, env = {}) => node(`npm/${name}.mjs`, args, { env: { ...w.env, ...env }, root });
  const dist = join(dir, 'dist');
  const built = await script('build', ['sdk', '--out', dist]);
  assert.equal(built.status, 0, built.stderr);
  return { dir, registry, root, w, script, dist, tarball: built.stdout.trim() };
}

test('the package has its modules, its exports and the @llmlint/cli of its own version', { skip: SKIP }, async (t) => {
  const { script, dir, root, tarball } = await started(t);
  const { manifest, files } = tarballContents(readFileSync(tarball));
  assert.equal(`${manifest.name}@${manifest.version}`, `@llmlint/sdk@${VERSION}`);
  assert.deepEqual(manifest.optionalDependencies, { '@llmlint/cli': VERSION });
  assert.deepEqual(manifest.exports['./types'], { types: './dist/types.d.mts', import: './dist/types.mjs' });
  for (const field of ['private', 'devDependencies', 'publishConfig']) assert.ok(!(field in manifest), field);
  assert.deepEqual([...files.keys()].sort(), ['LICENSE', 'README.md', 'package.json', ...FILES].map((file) => `package/${file}`).sort());

  const archives = await script('build', ['sdk', '--archives', dir, '--out', join(dir, 'other')]);
  assert.deepEqual([archives.status, /usage/.test(archives.stderr)], [REFUSED, true]);
  rmSync(join(root, 'sdks/typescript/dist/types.mjs'));
  const unbuilt = await script('build', ['sdk', '--out', join(dir, 'other')]);
  assert.equal(unbuilt.status, 1);
  assert.match(unbuilt.stderr, /sdks\/typescript\/dist\/types\.mjs is missing; build it first/);
});

test('it is published once, a re-run completes a failed publish, and only as it was packed', { skip: SKIP }, async (t) => {
  const { script, registry, dist, dir, tarball, w } = await started(t);
  const publish = (from = dist) => script('publish', ['sdk', '--dist', from]);
  registry.failNextPublish('@llmlint/sdk');
  const failed = await publish();
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /npm could not publish @llmlint\/sdk@7\.8\.9.*re-run the release/);
  assert.deepEqual(registry.published, []);
  for (const said of [/published @llmlint\/sdk@7\.8\.9/, /already on npm; skipped/]) {
    const ran = await publish();
    assert.equal(ran.status, 0, ran.stderr);
    assert.match(ran.stdout, said);
  }
  assert.deepEqual(registry.published, [`@llmlint/sdk@${VERSION}`]);

  // As somebody packing it by hand would.
  for (const [change, why] of [
    [(m) => ({ ...m, optionalDependencies: {} }), /has optionalDependencies \{\}; expected/],
    [(m) => ({ ...m, exports: './src/index.ts' }), /holds no package\/src\/index\.ts/],
    [({ exports: _, ...m }) => m, /holds no module to import/],
    [(m) => ({ ...m, exports: { ...m.exports, './more': { import: 42 } } }), /exports 42, which is no file/],
    [(m) => ({ ...m, version: '7.8.8' }), /but Cargo\.toml is at 7\.8\.9/],
  ]) {
    const by = join(dir, 'by-hand');
    rmSync(by, { recursive: true, force: true });
    mkdirSync(by);
    assert.equal((await run('tar', ['-xzf', tarball, '-C', by], { env: process.env })).status, 0);
    const manifest = join(by, 'package/package.json');
    writeFileSync(manifest, JSON.stringify(change(JSON.parse(readFileSync(manifest, 'utf8')))));
    const packed = await run('npm', ['pack', join(by, 'package'), '--pack-destination', by], { env: w.env });
    assert.equal(packed.status, 0, packed.stderr);
    const refused = await publish(by);
    assert.equal(refused.status, 1);
    assert.match(refused.stderr, why);
  }
});

test('verifying it installs it with its command and asks it, and an answer that is not llmlint\'s fails', { skip: SKIP }, async (t) => {
  for (const answers of [true, false]) {
    const { dir, registry, root, script, dist, w } = await started(t, { answers });
    const verify = () => script('verify', ['sdk', VERSION], { LLMLINT_NPM_VERIFY_ATTEMPTS: '1', LLMLINT_NPM_VERIFY_DELAY: '0', LLMLINT_NPM_VERIFY_PROVENANCE: '0' });
    assert.equal((await script('publish', ['sdk', '--dist', dist])).status, 0);
    const alone = await verify();
    assert.equal(alone.status, 1);
    assert.match(alone.stderr, /does not serve @llmlint\/cli@7\.8\.9 yet/);

    registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), w.env));
    const archives = releaseArchives(join(dir, 'archives'), 'cli', VERSION, binariesWith(llmlintStandIn(VERSION), 'cli'));
    for (const tarball of (await build('cli', archives, dir, w.env, root)).tarballs) registry.add(readFileSync(tarball));
    const verified = await verify();
    assert.equal(verified.status, answers ? 0 : 1, verified.stderr);
    if (answers) assert.match(verified.stdout, /verified @llmlint\/sdk@7\.8\.9 from npm with @llmlint\/cli and oneharness-cli/);
    else assert.match(verified.stderr, /the installed @llmlint\/sdk did not answer/);
  }
});
