// Each tool's npm SDK through the same scripts as the commands: packed from what its
// build wrote at its crate's version, needing its command's package of that version;
// published once, and only as build.mjs packed it; then installed and asked by
// verify.mjs. The modules here are stand-ins for what its build writes: the real
// ones, and what they answer, are the two sdks-packaging projects'.

import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { startRegistry } from './registry.mjs';
import {
  REPO_ROOT, SKIP, binariesWith, build, checkoutAt, crateVersion, llmlintStandIn, llmlintTestStandIn, node, oneharnessCli, pyprojectFloor, releaseArchives, run, scratch, world,
} from './helpers.mjs';
import { tarballContents } from '../../npm/packages.mjs';

const VERSION = '7.8.9';
const FILES = ['dist/index.mjs', 'dist/index.d.mts', 'dist/types.mjs', 'dist/types.d.mts'];
const REFUSED = 2;

// For each SDK: the crate it is released with, the package of the command it runs, the
// packages that takes to install, and a module that answers what asks it as the real one
// would, for as long as `answers`.
const SDKS = {
  sdk: {
    name: '@llmlint/sdk',
    at: 'sdks/typescript',
    crate: 'cli',
    cargo: 'Cargo.toml',
    command: '@llmlint/cli',
    module: (answers) => `
export class LlmlintError extends Error { exitCode = 2; }
export const ruleSet = async () => ({ rules: [{ name: '${answers ? 'small_functions' : 'another'}' }] });
export const historyOverview = async () => ({ totals: { runs: 0, rules: 0, failing_rules: 0 } });
export const historyRun = async () => { throw new LlmlintError('no run'); };
`,
  },
  'test-sdk': {
    name: '@llmlint/test-sdk',
    at: 'llmlint-test/sdks/typescript',
    crate: 'test',
    cargo: 'llmlint-test/Cargo.toml',
    command: '@llmlint/test',
    module: (answers) => `
export class LlmlintTestError extends Error { exitCode = 2; }
export const testSuites = async () => ({ rows: [], total: ${answers ? 0 : 1} });
export const testSuite = async () => { throw new LlmlintTestError('no suite run'); };
`,
  },
};
const each = (says, journey) => {
  for (const [key, sdk] of Object.entries(SDKS)) test(`${sdk.name}: ${says}`, { skip: SKIP }, (t) => journey(t, { key, ...sdk }));
};
const quoted = (text) => text.replace(/[/.]/g, '\\$&');

// A checkout of release VERSION whose SDK is built.
function released(dir, { at, crate, module }, answers) {
  const root = checkoutAt(join(dir, 'checkout'), crate, VERSION);
  for (const file of ['package.json', 'README.md']) cpSync(join(REPO_ROOT, at, file), join(root, at, file));
  const manifest = join(root, at, 'package.json');
  // Its real dependency would come from the public registry.
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest, 'utf8')), dependencies: {} }));
  mkdirSync(join(root, at, 'dist'));
  for (const file of FILES) writeFileSync(join(root, at, file), file.endsWith('index.mjs') ? module(answers) : 'export {};\n');
  return root;
}

async function started(t, sdk, answers = true) {
  const dir = scratch(t);
  const registry = await startRegistry();
  t.after(() => registry.close());
  const root = released(dir, sdk, answers);
  const w = world(dir, registry);
  const script = (name, args, env = {}) => node(`npm/${name}.mjs`, args, { env: { ...w.env, ...env }, root });
  const dist = join(dir, 'dist');
  const built = await script('build', [sdk.key, '--out', dist]);
  assert.equal(built.status, 0, built.stderr);
  return { dir, registry, root, w, script, dist, tarball: built.stdout.trim() };
}

each('the package has its modules, its exports and its command of its own version', async (t, sdk) => {
  const { script, dir, root, tarball } = await started(t, sdk);
  const { manifest, files } = tarballContents(readFileSync(tarball));
  assert.equal(`${manifest.name}@${manifest.version}`, `${sdk.name}@${VERSION}`);
  assert.deepEqual(manifest.optionalDependencies, { [sdk.command]: VERSION });
  assert.deepEqual(manifest.exports['./types'], { types: './dist/types.d.mts', import: './dist/types.mjs' });
  for (const field of ['private', 'devDependencies', 'publishConfig']) assert.ok(!(field in manifest), field);
  assert.deepEqual([...files.keys()].sort(), ['LICENSE', 'README.md', 'package.json', ...FILES].map((file) => `package/${file}`).sort());

  const archives = await script('build', [sdk.key, '--archives', dir, '--out', join(dir, 'other')]);
  assert.deepEqual([archives.status, /usage/.test(archives.stderr)], [REFUSED, true]);
  rmSync(join(root, sdk.at, 'dist/types.mjs'));
  const unbuilt = await script('build', [sdk.key, '--out', join(dir, 'other')]);
  assert.equal(unbuilt.status, 1);
  assert.match(unbuilt.stderr, new RegExp(`${quoted(sdk.at)}/dist/types\\.mjs is missing; build it first`));
});

each('it is published once, a re-run completes a failed publish, and only as it was packed', async (t, sdk) => {
  const { script, registry, dist, dir, tarball, w } = await started(t, sdk);
  const publish = (from = dist) => script('publish', [sdk.key, '--dist', from]);
  const spec = quoted(`${sdk.name}@${VERSION}`);
  registry.failNextPublish(sdk.name);
  const failed = await publish();
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, new RegExp(`npm could not publish ${spec}.*re-run the release`));
  assert.deepEqual(registry.published, []);
  for (const said of [new RegExp(`published ${spec}`), /already on npm; skipped/]) {
    const ran = await publish();
    assert.equal(ran.status, 0, ran.stderr);
    assert.match(ran.stdout, said);
  }
  assert.deepEqual(registry.published, [`${sdk.name}@${VERSION}`]);

  // As somebody packing it by hand would.
  for (const [change, why] of [
    [(m) => ({ ...m, optionalDependencies: {} }), /has optionalDependencies \{\}; expected/],
    [(m) => ({ ...m, exports: './src/index.ts' }), /holds no package\/src\/index\.ts/],
    [({ exports: _, ...m }) => m, /holds no module to import/],
    [(m) => ({ ...m, exports: { ...m.exports, './more': { import: 42 } } }), /exports 42, which is no file/],
    [(m) => ({ ...m, version: '7.8.8' }), new RegExp(`but ${quoted(sdk.cargo)} is at 7\\.8\\.9`)],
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

each('verifying it installs it with its command and asks it, and another answer than its tool\'s fails', async (t, sdk) => {
  for (const answers of [true, false]) {
    const { dir, registry, root, script, dist, w } = await started(t, sdk, answers);
    const verify = () => script('verify', [sdk.key, VERSION], { LLMLINT_NPM_VERIFY_ATTEMPTS: '1', LLMLINT_NPM_VERIFY_DELAY: '0', LLMLINT_NPM_VERIFY_PROVENANCE: '0' });
    assert.equal((await script('publish', [sdk.key, '--dist', dist])).status, 0);
    const alone = await verify();
    assert.equal(alone.status, 1);
    assert.match(alone.stderr, new RegExp(`does not serve ${quoted(sdk.command)}@7\\.8\\.9 yet`));

    registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), w.env));
    // llmlint's own command stays at its version where llmlint-test is what is released.
    const commands = { cli: llmlintStandIn(VERSION), ...(sdk.crate === 'test' ? { test: llmlintTestStandIn(VERSION) } : {}) };
    for (const [key, standIn] of Object.entries(commands)) {
      const version = key === sdk.crate ? VERSION : crateVersion(key);
      const archives = releaseArchives(join(dir, `archives-${key}`), key, version, binariesWith(standIn, key));
      for (const tarball of (await build(key, archives, dir, w.env, root)).tarballs) registry.add(readFileSync(tarball));
    }
    const verified = await verify();
    assert.equal(verified.status, answers ? 0 : 1, verified.stderr);
    const spec = quoted(`${sdk.name}@${VERSION}`);
    if (answers) assert.match(verified.stdout, new RegExp(`verified ${spec} from npm with @llmlint/cli and oneharness-cli`));
    else assert.match(verified.stderr, new RegExp(`the installed ${quoted(sdk.name)} did not answer`));
  }
});
