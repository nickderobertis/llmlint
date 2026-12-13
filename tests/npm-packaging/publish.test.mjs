// npm/publish.mjs against the stand-in registry: platform packages before the
// launcher, only what the registry lacks (a re-run publishes nothing and
// succeeds), nothing at all when the registry refuses the credential or cannot
// be reached, nothing from a distribution build.mjs did not pack, and
// @llmlint/test only once an @llmlint/cli satisfying its floor is served; the
// recovery (npm/pending.mjs) that publishes a waiting @llmlint/test once
// @llmlint/cli is published and verified; and status 2 for an invocation
// refused before any work.

import assert from 'node:assert/strict';
import { chmodSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { gunzipSync, gzipSync } from 'node:zlib';

import { startRegistry } from './registry.mjs';
import {
  SKIP, binariesWith, build, checkoutAt, crateVersion, ghStandIn, llmlintStandIn, llmlintTestStandIn, node, oneharnessCli,
  pyprojectFloor, releaseArchives, scratch, tempDir, world,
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
  const dir = tempDir('llmlint-npm-dists-');
  const { env } = world(dir, 'http://127.0.0.1:9/');
  const cli = releaseArchives(join(dir, 'cli-archives'), 'cli', CLI, binariesWith(llmlintStandIn(CLI), 'cli'));
  const tst = releaseArchives(join(dir, 'test-archives'), 'test', TEST, binariesWith(llmlintTestStandIn(TEST), 'test'));
  built = {
    dir,
    cliArchives: cli,
    cli: (await build('cli', cli, dir, env)).out,
    test: (await build('test', tst, dir, env)).out,
  };
});
after(() => built && rmSync(built.dir, { recursive: true, force: true }));
const dists = async () => built;

const publish = (key, dist, env, extra = {}, root = undefined) => node('npm/publish.mjs', [key, '--dist', dist], {
  env: { LLMLINT_NPM_DEPENDENCY_ATTEMPTS: '2', LLMLINT_NPM_DEPENDENCY_DELAY: '0', ...env, ...extra }, root,
});

// The first llmlint-test release cut once its npm build reads the checksums a
// release uploads: the next after llmlint-test-v0.1.2, whose tag's npm build
// cannot (its release-llmlint-test.yml npm jobs check out the tag).
const FIRST_NPM_TEST = '0.1.3';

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
  const { cli } = await dists();

  // llmlint-test's release, as its workflow's npm jobs run it: from a checkout
  // of its tag and its own release archives.
  const tagged = checkoutAt(join(dir, 'tagged'), 'test', FIRST_NPM_TEST);
  const archives = releaseArchives(join(dir, 'test-archives'), 'test', FIRST_NPM_TEST, binariesWith(llmlintTestStandIn(FIRST_NPM_TEST), 'test'));
  const { out: dist } = await build('test', archives, join(dir, 'released'), w.env, tagged);

  // release-llmlint-test.yml's publish-npm, first: it waits, and publishes nothing.
  const waited = await publish('test', dist, w.env, {}, tagged);
  assert.equal(waited.status, 0, waited.stderr);
  assert.match(waited.stdout, /waits on its dependency @llmlint\/cli/);
  assert.deepEqual(registry.published, []);

  // release.yml's publish-npm and verify-npm, then its recovery step, with
  // llmlint-test-v0.1.2 (whose tag cannot build for npm) among the releases.
  assert.equal((await publish('cli', cli, w.env)).status, 0);
  const verified = await node('npm/verify.mjs', ['cli', CLI], { env: { ...w.env, LLMLINT_NPM_VERIFY_PROVENANCE: '0', LLMLINT_NPM_VERIFY_ATTEMPTS: '1' } });
  assert.equal(verified.status, 0, verified.stderr);
  const releases = join(dir, 'releases.json');
  writeFileSync(releases, JSON.stringify([
    { tagName: `v${CLI}` }, { tagName: 'llmlint-test-v0.1.2' }, { tagName: `llmlint-test-v${FIRST_NPM_TEST}` }, { tagName: 'v0.0.9' },
  ]));
  const dispatches = join(dir, 'dispatches');
  const env = { ...w.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches };
  const recovery = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env });
  assert.equal(recovery.status, 0, recovery.stderr);
  const dispatched = readFileSync(dispatches, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  assert.deepEqual(dispatched, [['release-llmlint-test.yml', '--repo', 'owner/llmlint', '-f', `tag=llmlint-test-v${FIRST_NPM_TEST}`]]);

  // The dispatched run: release-llmlint-test.yml's npm build and publish for
  // that tag, from a checkout of it and its own release archives.
  const tag = dispatched[0][4].slice('tag='.length);
  const checkout = checkoutAt(join(dir, 'dispatched-checkout'), 'test', tag.slice('llmlint-test-v'.length));
  const rebuilt = await build('test', archives, join(dir, 'dispatched'), w.env, checkout);
  const before = registry.published.length;
  const recovered = await publish('test', rebuilt.out, w.env, {}, checkout);
  assert.equal(recovered.status, 0, recovered.stderr);
  assert.deepEqual(registry.published.slice(before), expected('@llmlint/test', FIRST_NPM_TEST));

  // With @llmlint/test on npm, the recovery dispatches nothing more.
  const settled = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env });
  assert.equal(settled.status, 0, settled.stderr);
  assert.match(settled.stdout, /already on npm; nothing to dispatch/);
  assert.equal(readFileSync(dispatches, 'utf8').trim().split('\n').length, 1);
});

// llmlint-test-v0.1.2 was released before npm/build.mjs read the checksum names
// a release uploads; a dispatch for it would check out that tag and fail its
// npm build. Once @llmlint/cli is on npm, the recovery leaves it, and any older
// release, alone.
test('with @llmlint/cli on npm, the recovery dispatches no llmlint-test release whose tag cannot build for npm', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const gh = ghStandIn(dir);
  const w = world(dir, registry, { path: [gh] });
  registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), w.env));
  assert.equal((await publish('cli', (await dists()).cli, w.env)).status, 0);
  const releases = join(dir, 'releases.json');
  const dispatches = join(dir, 'dispatches');
  for (const newest of ['0.1.2', '0.1.0']) {
    writeFileSync(releases, JSON.stringify([{ tagName: `v${CLI}` }, { tagName: 'llmlint-test-v0.1.0' }, { tagName: `llmlint-test-v${newest}` }]));
    const result = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env: { ...w.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches } });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, new RegExp(`llmlint-test-v${newest.replaceAll('.', '\\.')} predates npm publishing .*; nothing to dispatch`));
  }
  assert.throws(() => readFileSync(dispatches), /ENOENT/, 'nothing was dispatched');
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

  writeFileSync(releases, JSON.stringify([{ tagName: `llmlint-test-v${FIRST_NPM_TEST}` }]));
  const down = world(join(dir, 'down'), 'http://127.0.0.1:9/', { path: [gh], token: 'x' });
  const failed = await node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env: { ...down.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches } });
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /npm-pending: cannot ask npm for @llmlint\/test@/);
  assert.throws(() => readFileSync(dispatches), /ENOENT/, 'nothing was dispatched');
});

test('a distribution that is not exactly what build.mjs packs is refused before anything is published', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli } = await dists();
  const variant = (name, edit) => {
    const copy = join(dir, name);
    cpSync(cli, copy, { recursive: true });
    edit(copy);
    return copy;
  };
  const platform = (d) => join(d, `llmlint-cli-linux-x64-${CLI}.tgz`);
  const launcherOf = (d) => join(d, `llmlint-cli-${CLI}.tgz`);
  const cases = [
    ['missing', variant('missing', (d) => rmSync(platform(d))), /holds .*; expected exactly .*@llmlint\/cli-linux-x64/],
    ['unexpected', variant('unexpected', (d) => writeFileSync(join(d, 'other.tgz'), rewriteName(readFileSync(platform(d)), '@llmlint/cli-darwin-x64'))), /holds .*@llmlint\/cli-darwin-x64.*; expected exactly/],
    ['duplicate', variant('duplicate', (d) => cpSync(platform(d), join(d, 'again.tgz'))), /holds @llmlint\/cli-linux-x64 twice/],
    ['wrong version', variant('wrong-version', (d) => writeFileSync(platform(d), rewriteVersion(readFileSync(platform(d)), '0.0.1'))), /is @llmlint\/cli-linux-x64@0\.0\.1, but Cargo\.toml is at/],
    ['launcher missing a platform package', variant('optional', (d) => writeFileSync(launcherOf(d), rewriteManifest(readFileSync(launcherOf(d)), (m) => ({ ...m, optionalDependencies: { ...m.optionalDependencies, '@llmlint/cli-win32-x64': undefined } })))), /has optionalDependencies .*; expected .*@llmlint\/cli-win32-x64/],
    ['launcher at another floor', variant('floor', (d) => writeFileSync(launcherOf(d), rewriteManifest(readFileSync(launcherOf(d)), (m) => ({ ...m, dependencies: { 'oneharness-cli': '*' } })))), /has dependencies \{"oneharness-cli":"\*"\}; expected \{"oneharness-cli":">=/],
    ['launcher with a non-string range', variant('range', (d) => writeFileSync(launcherOf(d), rewriteManifest(readFileSync(launcherOf(d)), (m) => ({ ...m, dependencies: { 'oneharness-cli': 1 } })))), /is not a package manifest/],
    ['platform package for another os', variant('os', (d) => writeFileSync(platform(d), rewriteManifest(readFileSync(platform(d)), (m) => ({ ...m, os: ['darwin'] })))), /llmlint-cli-linux-x64-.*\.tgz has os \["darwin"\]; expected \["linux"\]/],
    ['platform package for every cpu', variant('cpu', (d) => writeFileSync(platform(d), rewriteManifest(readFileSync(platform(d)), (m) => ({ ...m, cpu: undefined })))), /llmlint-cli-linux-x64-.*\.tgz has cpu undefined; expected \["x64"\]/],
    ['platform package without its binary', variant('binary', (d) => writeFileSync(platform(d), rewriteEntry(readFileSync(platform(d)), 'package/bin/llmlint', () => null))), /llmlint-cli-linux-x64-.*\.tgz holds no package\/bin\/llmlint/],
    ['platform package with a binary not executable', variant('mode', (d) => writeFileSync(platform(d), rewriteEntry(readFileSync(platform(d)), 'package/bin/llmlint', ({ body }) => ({ body, mode: 0o644 })))), /llmlint-cli-linux-x64-.*\.tgz's package\/bin\/llmlint is not executable/],
    ['launcher naming another command', variant('bin', (d) => writeFileSync(launcherOf(d), rewriteManifest(readFileSync(launcherOf(d)), (m) => ({ ...m, bin: { other: 'bin/llmlint.js' } })))), /has bin \{"other":"bin\/llmlint\.js"\}; expected \{"llmlint":"bin\/llmlint\.js"\}/],
    ['launcher without its command script', variant('script', (d) => writeFileSync(launcherOf(d), rewriteEntry(readFileSync(launcherOf(d)), 'package/bin/llmlint.js', () => null))), /llmlint-cli-[\d.]+\.tgz holds no package\/bin\/llmlint\.js/],
    ['launcher without launch.js', variant('launch', (d) => writeFileSync(launcherOf(d), rewriteEntry(readFileSync(launcherOf(d)), 'package/lib/launch.js', () => null))), /llmlint-cli-[\d.]+\.tgz holds no package\/lib\/launch\.js/],
    ['corrupt', variant('corrupt', (d) => writeFileSync(platform(d), Buffer.from('not a tarball'))), /cannot read .*llmlint-cli-linux-x64-.*\.tgz: .*rebuild it with npm\/build\.mjs/],
  ];
  for (const [name, dist, message] of cases) {
    const result = await publish('cli', dist, w.env);
    assert.equal(result.status, 1, `${name}: ${result.stdout}`);
    assert.match(result.stderr, message, name);
  }
  assert.deepEqual(registry.published, []);
  assert.ok(!registry.requests.some((r) => r.startsWith('PUT')), 'no publish was attempted');
});

test('a publish npm fails part way fails the run, and a re-run completes it, launcher last', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli } = await dists();
  registry.failNextPublish('@llmlint/cli-darwin-arm64');
  const failed = await publish('cli', cli, w.env);
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /npm-publish: npm could not publish @llmlint\/cli-darwin-arm64@[\d.]+: .*503.*re-run the release/);
  const all = expected('@llmlint/cli', CLI);
  assert.deepEqual(registry.published, all.slice(0, 2), 'it stopped at the failure, before the launcher');

  const rerun = await publish('cli', cli, w.env);
  assert.equal(rerun.status, 0, rerun.stderr);
  assert.deepEqual(registry.published, all);
});

test('@llmlint/test publishes once @llmlint/cli appears while it waits, and a prerelease never satisfies its floor', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli, test: dist } = await dists();
  const launcher = readFileSync(join(cli, `llmlint-cli-${CLI}.tgz`));

  // Only a prerelease above the floor: npm's semver does not let it satisfy.
  const floor = pyprojectFloor('test');
  const [major, minor, patch] = floor.split('.').map(Number);
  registry.add(rewriteVersion(launcher, `${major}.${minor}.${patch + 1}-rc.1`));
  const prerelease = await publish('test', dist, w.env);
  assert.equal(prerelease.status, 0, prerelease.stderr);
  assert.match(prerelease.stdout, /waits on its dependency @llmlint\/cli/);
  assert.deepEqual(registry.published, []);

  // @llmlint/cli arrives during the wait: the publish goes ahead.
  const waiting = publish('test', dist, w.env, { LLMLINT_NPM_DEPENDENCY_ATTEMPTS: '30', LLMLINT_NPM_DEPENDENCY_DELAY: '1' });
  await new Promise((done) => setTimeout(done, 2500));
  registry.add(launcher);
  const result = await waiting;
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /attempt 1\/30: npm serves no @llmlint\/cli >=/);
  assert.match(result.stdout, new RegExp(`@llmlint/cli ${CLI.replaceAll('.', '\\.')} satisfies >=`));
  assert.deepEqual(registry.published, expected('@llmlint/test', TEST));
});

test('an invocation the scripts cannot act on is refused with status 2, before any work', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const w = world(dir, registry);
  const { cli } = await dists();
  for (const [script, args, env, message] of [
    ['npm/publish.mjs', ['constructor', '--dist', cli], {}, /unknown package 'constructor'; pass one of: cli, test/],
    ['npm/publish.mjs', ['cli', '--out', cli], {}, /usage: node npm\/publish\.mjs/],
    ['npm/publish.mjs', ['test', '--dist', cli], { LLMLINT_NPM_DEPENDENCY_ATTEMPTS: '1e9' }, /LLMLINT_NPM_DEPENDENCY_ATTEMPTS="1e9" is not a whole number from 0 to 10000/],
    ['npm/publish.mjs', ['test', '--dist', cli], { LLMLINT_NPM_DEPENDENCY_DELAY: '99999999' }, /LLMLINT_NPM_DEPENDENCY_DELAY="99999999" is not a whole number/],
    ['npm/build.mjs', ['cli', '--archives'], {}, /unexpected argument '--archives'/],
    ['npm/verify.mjs', ['cli', '1.2.3-01'], {}, /"1\.2\.3-01" is not a semver version/],
    ['npm/pending.mjs', ['--repo', 'not a repo'], {}, /usage: node npm\/pending\.mjs/],
  ]) {
    const result = await node(script, args, { env: { ...w.env, ...env } });
    assert.equal(result.status, 2, `${script} ${args.join(' ')}: ${result.stderr}`);
    assert.match(result.stderr, message);
  }
  assert.deepEqual(registry.requests, [], 'nothing reached the registry');
});

test('the recovery dispatches the newest plain llmlint-test release, and fails when gh does', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const gh = ghStandIn(dir);
  const registry = await registryFor(t);
  const w = world(dir, registry, { path: [gh] });
  const releases = join(dir, 'releases.json');
  const dispatches = join(dir, 'dispatches');
  const env = { ...w.env, GH_RELEASES: releases, GH_DISPATCHES: dispatches };
  const pending = (extra = {}) => node('npm/pending.mjs', ['--repo', 'owner/llmlint'], { env: { ...env, ...extra } });

  // Unordered, with llmlint's own tags, prereleases and build metadata the
  // dispatch guard refuses, malformed versions, and a version that sorts
  // wrongly as text (0.10.0 is newer than 0.9.0).
  writeFileSync(releases, JSON.stringify([
    { tagName: 'llmlint-test-v0.9.0' }, { tagName: 'v9.9.9' }, { tagName: 'llmlint-test-v0.10.0' },
    { tagName: 'llmlint-test-v0.11.0-rc.1' }, { tagName: 'llmlint-test-v0.12.0+build' }, { tagName: 'llmlint-test-v01.0.0' },
    { tagName: 'llmlint-test-vlatest' }, { tagName: 'llmlint-test-v0.2.0' },
  ]));
  const chosen = await pending();
  assert.equal(chosen.status, 0, chosen.stderr);
  assert.deepEqual(JSON.parse(readFileSync(dispatches, 'utf8').trim()), ['release-llmlint-test.yml', '--repo', 'owner/llmlint', '-f', 'tag=llmlint-test-v0.10.0']);
  rmSync(dispatches);

  // Components past 2^53, which would tie as Numbers.
  writeFileSync(releases, JSON.stringify([
    { tagName: 'llmlint-test-v0.9007199254740993.0' }, { tagName: 'llmlint-test-v0.9007199254740992.0' },
  ]));
  const large = await pending();
  assert.equal(large.status, 0, large.stderr);
  assert.deepEqual(JSON.parse(readFileSync(dispatches, 'utf8').trim()).at(-1), 'tag=llmlint-test-v0.9007199254740993.0');
  rmSync(dispatches);

  for (const [what, extra, message] of [
    ['listing fails', { GH_FAIL: 'release' }, /gh release list .* failed: HTTP 502/],
    ['dispatch fails', { GH_FAIL: 'workflow' }, /gh workflow run release-llmlint-test\.yml .* failed: HTTP 502/],
  ]) {
    const result = await pending(extra);
    assert.equal(result.status, 1, what);
    assert.match(result.stderr, message, what);
  }
  for (const [body, message] of [
    ['not json', /gh release list answered something that is not JSON/],
    ['{"tagName":"llmlint-test-v1.0.0"}', /not a list of releases with tag names/],
    ['[{"tagName":1}]', /not a list of releases with tag names/],
    ['[null]', /not a list of releases with tag names/],
  ]) {
    writeFileSync(releases, body);
    const result = await pending();
    assert.equal(result.status, 1, body);
    assert.match(result.stderr, message, body);
  }
  assert.throws(() => readFileSync(dispatches), /ENOENT/, 'no failing run dispatched anything');
});

// An `npm` ahead of the real one on PATH whose `npm view` answers
// $NPM_VIEW_ANSWER, as a broken registry or npm release could; every other
// command is the real npm's.
function npmWithViewAnswer(dir, real) {
  const bin = join(dir, 'npm-view-bin');
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, 'npm'), `#!/usr/bin/env node
'use strict';
const args = process.argv.slice(2);
if (args[0] === 'view') { process.stdout.write(process.env.NPM_VIEW_ANSWER); process.exit(0); }
const result = require('node:child_process').spawnSync(${JSON.stringify(real)}, args, { stdio: 'inherit' });
process.exit(result.status === null ? 1 : result.status);
`);
  chmodSync(join(bin, 'npm'), 0o755);
  return bin;
}

test('an npm answer that is not versions fails the run before anything is published', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await registryFor(t);
  const plain = world(join(dir, 'plain'), registry);
  const real = join(plain.env.PATH.split(':').at(-1), 'npm');
  const w = world(dir, registry, { path: [npmWithViewAnswer(dir, real)] });
  const { cli } = await dists();
  for (const [answer, message] of [
    ['not json', /npm-publish: npm answered @llmlint\/cli-linux-x64@[\d.]+ with something that is not JSON/],
    ['{"version":"1.0.0"}', /npm-publish: npm answered @llmlint\/cli-linux-x64@[\d.]+ with \{"version":"1\.0\.0"\}, not versions/],
    ['["1.0.0", "latest"]', /not versions/],
    ['null', /not versions/],
  ]) {
    const result = await publish('cli', cli, w.env, { NPM_VIEW_ANSWER: answer });
    assert.equal(result.status, 1, answer);
    assert.match(result.stderr, message, answer);
  }
  assert.deepEqual(registry.published, []);
});

function rewriteName(tgz, name) {
  return rewriteManifest(tgz, (manifest) => ({ ...manifest, name }));
}

function rewriteVersion(tgz, version) {
  return rewriteManifest(tgz, (manifest) => ({ ...manifest, version }));
}

// A copy of an npm tarball with its package.json passed through `edit`.
function rewriteManifest(tgz, edit) {
  return rewriteEntry(tgz, 'package/package.json', ({ body }) => ({ body: Buffer.from(JSON.stringify(edit(JSON.parse(body.toString('utf8'))))) }));
}

// A copy of an npm tarball whose entry `name` is replaced by what `edit`
// returns ({ body, mode? }), or dropped when it returns null; each rewritten
// header carries a checksum that holds.
function rewriteEntry(tgz, name, edit) {
  const out = gunzipSync(tgz);
  for (let offset = 0; offset + 512 <= out.length;) {
    const entry = out.subarray(offset, offset + 100).toString('utf8').replace(/\0.*$/s, '');
    if (!entry) break;
    const size = Number.parseInt(out.subarray(offset + 124, offset + 136).toString('utf8').replace(/\0.*$/s, '').trim(), 8);
    const next = offset + 512 + Math.ceil(size / 512) * 512;
    if (entry === name) {
      const header = Buffer.from(out.subarray(offset, offset + 512));
      const mode = Number.parseInt(header.subarray(100, 108).toString('utf8').replace(/\0.*$/s, '').trim(), 8);
      const edited = edit({ body: out.subarray(offset + 512, offset + 512 + size), mode });
      if (!edited) return gzipSync(Buffer.concat([out.subarray(0, offset), out.subarray(next)]));
      const { body, mode: newMode = mode } = edited;
      header.write(`${newMode.toString(8).padStart(6, '0')} \0`, 100);
      header.write(`${body.length.toString(8).padStart(11, '0')}\0`, 124);
      header.write('        ', 148);
      let sum = 0;
      for (const b of header) sum += b;
      header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
      const pad = Buffer.alloc((512 - (body.length % 512)) % 512);
      return gzipSync(Buffer.concat([out.subarray(0, offset), header, body, pad, out.subarray(next)]));
    }
    offset = next;
  }
  throw new Error(`no ${name}`);
}
