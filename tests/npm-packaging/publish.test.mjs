// npm/publish.mjs against the stand-in registry: platform packages before the
// launcher, only what the registry lacks (a re-run publishes nothing and
// succeeds), nothing at all when the registry refuses the credential or cannot
// be reached, and @llmlint/test only once an @llmlint/cli satisfying its floor
// is served; and the recovery (npm/pending.mjs) that publishes a waiting
// @llmlint/test once @llmlint/cli is published and verified.

import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { gunzipSync, gzipSync } from 'node:zlib';

import { startRegistry } from './registry.mjs';
import {
  SKIP, binariesWith, build, crateVersion, ghStandIn, llmlintStandIn, llmlintTestStandIn, node, oneharnessCli,
  pyprojectFloor, releaseArchives, scratch, world,
} from './helpers.mjs';

const CLI = crateVersion('cli');
const TEST = crateVersion('test');
const PLATFORMS = ['linux-x64', 'linux-arm64', 'darwin-arm64', 'win32-x64'];
const expected = (name, version) => [...PLATFORMS.map((p) => `${name}-${p}@${version}`), `${name}@${version}`];

async function registryFor(t, options) {
  const registry = await startRegistry(options);
  t.after(() => registry.close());
  return registry;
}

// Both packages built once from stand-in archives; publishing only reads them.
let built;
before(async () => {
  if (SKIP) return;
  const dir = mkdtempSync(join(tmpdir(), 'llmlint-npm-dists-'));
  const { env } = world(dir, 'http://127.0.0.1:9/');
  const cli = releaseArchives(join(dir, 'cli-archives'), 'cli', CLI, binariesWith(llmlintStandIn(CLI), 'cli'));
  const tst = releaseArchives(join(dir, 'test-archives'), 'test', TEST, binariesWith(llmlintTestStandIn(TEST), 'test'));
  built = {
    dir,
    cliArchives: cli,
    cli: (await build('cli', cli, dir, env)).out,
    test: (await build('test', tst, dir, env)).out,
    testArchives: tst,
  };
});
after(() => built && rmSync(built.dir, { recursive: true, force: true }));
const dists = async () => built;

const publish = (key, dist, env, extra = {}) => node('npm/publish.mjs', [key, '--dist', dist], {
  env: { LLMLINT_NPM_DEPENDENCY_ATTEMPTS: '2', LLMLINT_NPM_DEPENDENCY_DELAY: '0', ...env, ...extra },
});

test('the platform packages publish before the launcher, and a re-run publishes nothing and succeeds', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli } = await dists();
  const output = join(dir, 'github-output');
  const first = await publish('cli', cli, w.env, { GITHUB_OUTPUT: output });
  assert.equal(first.status, 0, first.stderr);
  assert.deepEqual(registry.published, expected('@llmlint/cli', CLI));
  assert.equal(readFileSync(output, 'utf8'), 'published=true\n');

  const again = await publish('cli', cli, w.env);
  assert.equal(again.status, 0, again.stderr);
  assert.deepEqual(registry.published, expected('@llmlint/cli', CLI), 'the re-run published nothing');
  assert.match(again.stdout, /@llmlint\/cli@[\d.]+ is already on npm; skipped/);
});

test('a re-run after a partial publish publishes only what the registry lacks, still launcher last', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli } = await dists();
  registry.add(readFileSync(join(cli, `llmlint-cli-linux-x64-${CLI}.tgz`)));
  const result = await publish('cli', cli, w.env);
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(registry.published, expected('@llmlint/cli', CLI).filter((s) => !s.includes('linux-x64')));
});

test('a registry that refuses the credential gets nothing published, and the run fails', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry, { token: 'not-the-token' });
  const { cli } = await dists();
  const result = await publish('cli', cli, w.env);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /npm refused the publishing credential .*E401.*published nothing/);
  assert.deepEqual(registry.published, []);
});

test('an unreachable registry fails the run before anything is published', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const port = await new Promise((done) => {
    const server = createServer().listen(0, '127.0.0.1', () => { const p = server.address().port; server.close(() => done(p)); });
  });
  const w = world(dir, `http://127.0.0.1:${port}/`, { token: 'stand-in-token' });
  const { cli } = await dists();
  const result = await publish('cli', cli, w.env);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /npm-publish: cannot ask npm for @llmlint\/cli-linux-x64@[\d.]+: .*ECONNREFUSED/);
});

test('@llmlint/test publishes nothing while no @llmlint/cli satisfies its floor, and says it waits', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { test: dist } = await dists();
  const output = join(dir, 'github-output');
  const absent = await publish('test', dist, w.env, { GITHUB_OUTPUT: output });
  assert.equal(absent.status, 0, absent.stderr);
  const floor = pyprojectFloor('test');
  assert.match(absent.stdout, new RegExp(`::notice title=npm publish waits on @llmlint/cli::@llmlint/test@${TEST} waits on its dependency @llmlint/cli >=${floor.replaceAll('.', '\\.')}`));
  assert.match(absent.stdout, /attempt 1\/2: npm serves no @llmlint\/cli >=/);
  assert.equal(readFileSync(output, 'utf8'), 'published=false\n');
  assert.deepEqual(registry.published, []);

  // An @llmlint/cli below the floor does not satisfy it.
  const below = await registryFor(t);
  const w2 = world(join(dir, 'w2'), below);
  const old = join(dir, 'old-cli');
  const { status } = await node('npm/build.mjs', ['cli', '--archives', built.cliArchives, '--out', old], { env: w2.env });
  assert.equal(status, 0);
  const launcher = readFileSync(join(old, `llmlint-cli-${CLI}.tgz`));
  below.add(rewriteVersion(launcher, '0.0.1'));
  const stillWaiting = await publish('test', dist, w2.env);
  assert.equal(stillWaiting.status, 0, stillWaiting.stderr);
  assert.match(stillWaiting.stdout, /waits on its dependency/);
  assert.deepEqual(below.published, []);
});

test('an llmlint-test release ahead of @llmlint/cli waits, then the @llmlint/cli publish and verify dispatch its recovery, which publishes it', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const gh = ghStandIn(dir);
  const w = world(dir, registry, { path: [gh] });
  registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), w.env));
  const { cli, test: dist, testArchives } = await dists();

  // release-llmlint-test.yml's publish-npm, first: it waits, and publishes nothing.
  const waited = await publish('test', dist, w.env);
  assert.equal(waited.status, 0, waited.stderr);
  assert.match(waited.stdout, /waits on its dependency @llmlint\/cli/);
  assert.deepEqual(registry.published, []);

  // release.yml's publish-npm and verify-npm, then its recovery step.
  assert.equal((await publish('cli', cli, w.env)).status, 0);
  const verified = await node('npm/verify.mjs', ['cli', CLI], { env: { ...w.env, LLMLINT_NPM_VERIFY_PROVENANCE: '0', LLMLINT_NPM_VERIFY_ATTEMPTS: '1' } });
  assert.equal(verified.status, 0, verified.stderr);
  const releases = join(dir, 'releases.json');
  writeFileSync(releases, JSON.stringify([
    { tagName: `v${CLI}` }, { tagName: 'llmlint-test-v0.0.1' }, { tagName: `llmlint-test-v${TEST}` }, { tagName: 'v0.0.9' },
  ]));
  const dispatches = join(dir, 'dispatches');
  const env = { ...w.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches };
  const recovery = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env });
  assert.equal(recovery.status, 0, recovery.stderr);
  const dispatched = readFileSync(dispatches, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  assert.deepEqual(dispatched, [['release-llmlint-test.yml', '--repo', 'owner/llmlint', '-f', `tag=llmlint-test-v${TEST}`]]);

  // The dispatched run: release-llmlint-test.yml's npm build and publish for
  // that tag, from llmlint-test's own release archives.
  const tag = dispatched[0][4].slice('tag='.length);
  assert.equal(tag, `llmlint-test-v${TEST}`);
  const rebuilt = await build('test', testArchives, join(dir, 'dispatched'), w.env);
  const before = registry.published.length;
  const recovered = await publish('test', rebuilt.out, w.env);
  assert.equal(recovered.status, 0, recovered.stderr);
  assert.deepEqual(registry.published.slice(before), expected('@llmlint/test', TEST));

  // With @llmlint/test on npm, the recovery dispatches nothing more.
  const settled = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env });
  assert.equal(settled.status, 0, settled.stderr);
  assert.match(settled.stdout, /already on npm; nothing to dispatch/);
  assert.equal(readFileSync(dispatches, 'utf8').trim().split('\n').length, 1);
});

test('with @llmlint/cli already on npm, @llmlint/test publishes at once', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli, test: dist } = await dists();
  assert.equal((await publish('cli', cli, w.env)).status, 0);
  const result = await publish('test', dist, w.env, { LLMLINT_NPM_DEPENDENCY_ATTEMPTS: '1' });
  assert.equal(result.status, 0, result.stderr);
  assert.doesNotMatch(result.stdout, /waits|attempt/);
  assert.deepEqual(registry.published, [...expected('@llmlint/cli', CLI), ...expected('@llmlint/test', TEST)]);
});

test('the recovery dispatches nothing with no llmlint-test release, and fails when it cannot read npm', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const gh = ghStandIn(dir);
  const registry = await registryFor(t);
  const w = world(dir, registry, { path: [gh] });
  const releases = join(dir, 'releases.json');
  const dispatches = join(dir, 'dispatches');
  writeFileSync(releases, JSON.stringify([{ tagName: `v${CLI}` }]));
  const none = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env: { ...w.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches } });
  assert.equal(none.status, 0, none.stderr);
  assert.match(none.stdout, /no llmlint-test-v\* release; nothing to dispatch/);

  writeFileSync(releases, JSON.stringify([{ tagName: `llmlint-test-v${TEST}` }]));
  const down = world(join(dir, 'down'), 'http://127.0.0.1:9/', { path: [gh], token: 'x' });
  const failed = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env: { ...down.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches } });
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /npm-pending: cannot ask npm for @llmlint\/test@/);
  assert.throws(() => readFileSync(dispatches), /ENOENT/, 'nothing was dispatched');
});

// A copy of an npm tarball with its manifest's version replaced.
function rewriteVersion(tgz, version) {
  const tar = gunzipSync(tgz);
  const out = Buffer.from(tar);
  for (let offset = 0; offset + 512 <= out.length;) {
    const name = out.subarray(offset, offset + 100).toString('utf8').replace(/\0.*$/s, '');
    if (!name) break;
    const size = Number.parseInt(out.subarray(offset + 124, offset + 136).toString('utf8').replace(/\0.*$/s, '').trim(), 8);
    if (name === 'package/package.json') {
      const manifest = JSON.parse(out.subarray(offset + 512, offset + 512 + size).toString('utf8'));
      const body = Buffer.from(JSON.stringify({ ...manifest, version }));
      const header = Buffer.from(out.subarray(offset, offset + 512));
      header.write(`${body.length.toString(8).padStart(11, '0')}\0`, 124);
      header.write('        ', 148);
      let sum = 0;
      for (const b of header) sum += b;
      header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
      const pad = Buffer.alloc((512 - (body.length % 512)) % 512);
      return gzipSync(Buffer.concat([out.subarray(0, offset), header, body, pad, out.subarray(offset + 512 + Math.ceil(size / 512) * 512)]));
    }
    offset += 512 + Math.ceil(size / 512) * 512;
  }
  throw new Error('no package/package.json');
}
