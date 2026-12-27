// @llmlint/ui through the same scripts as the SDK: packed from what its build wrote at
// Cargo.toml's version, and published once, a rerun completing a publish that failed. The
// modules here are stand-ins for what its build writes: the real ones, and what they draw,
// are llmlint-ui-packaging's.

import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

import { exportedFiles, tarballContents } from '../../npm/packages.mjs';
import { REPO_ROOT, SKIP, checkoutAt, node, run, scratch, world } from './helpers.mjs';
import { startRegistry } from './registry.mjs';

const VERSION = '7.8.9';
const FROM = 'llmlint-ui/packages/ui';

test('@llmlint/ui needs no package of llmlint, and a rerun completes a failed publish and repeats none', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const registry = await startRegistry();
  t.after(() => registry.close());
  const root = checkoutAt(join(dir, 'checkout'), 'cli', VERSION);
  mkdirSync(join(root, FROM, 'dist'), { recursive: true });
  for (const file of ['package.json', 'README.md']) cpSync(join(REPO_ROOT, FROM, file), join(root, FROM, file));
  const { exports } = JSON.parse(readFileSync(join(root, FROM, 'package.json'), 'utf8'));
  const { env } = world(dir, registry);
  const script = (name, ...args) => node(`npm/${name}.mjs`, ['ui', ...args], { env, root });

  const dist = join(dir, 'dist');
  const unbuilt = await script('build', '--out', dist);
  assert.equal(unbuilt.status, 1);
  assert.match(unbuilt.stderr, /is missing; build it first \(bash scripts\/nx run ui:build\)/);
  for (const file of exportedFiles(exports).filter((name) => name.startsWith('dist/'))) writeFileSync(join(root, FROM, file), 'export {};\n');
  const built = await script('build', '--out', dist);
  assert.equal(built.status, 0, built.stderr);
  const { manifest, files } = tarballContents(readFileSync(built.stdout.trim()));
  assert.equal(`${manifest.name}@${manifest.version}`, `@llmlint/ui@${VERSION}`);
  assert.deepEqual(manifest.exports, exports);
  assert.ok(files.has('package/dist/styles.css'));
  for (const field of ['private', 'devDependencies', 'optionalDependencies']) assert.ok(!(field in manifest), field);

  registry.failNextPublish('@llmlint/ui');
  const failed = await script('publish', '--dist', dist);
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /npm could not publish @llmlint\/ui@7\.8\.9.*re-run the release/);
  assert.deepEqual(registry.published, []);
  for (const said of [/published @llmlint\/ui@7\.8\.9/, /already on npm; skipped/]) {
    const ran = await script('publish', '--dist', dist);
    assert.equal(ran.status, 0, ran.stderr);
    assert.match(ran.stdout, said);
  }
  assert.deepEqual(registry.published, [`@llmlint/ui@${VERSION}`]);
});

test('verifying it installs it beside React and draws with it, and one that draws nothing fails', { skip: SKIP }, async (t) => {
  for (const [drawn, status, said] of [['Failed', 0, /drew what a run came to[\s\S]*verified @llmlint\/ui@7\.8\.9 from npm\n/], ['nothing', 1, /the installed @llmlint\/ui did not answer/]]) {
    const dir = scratch(t);
    const registry = await startRegistry();
    t.after(() => registry.close());
    const root = checkoutAt(join(dir, 'checkout'), 'cli', VERSION);
    mkdirSync(join(root, FROM, 'dist'), { recursive: true });
    cpSync(join(REPO_ROOT, FROM, 'README.md'), join(root, FROM, 'README.md'));
    const manifest = JSON.parse(readFileSync(join(REPO_ROOT, FROM, 'package.json'), 'utf8'));
    // Its real dependencies would come from the public registry.
    writeFileSync(join(root, FROM, 'package.json'), JSON.stringify({ ...manifest, dependencies: {} }));
    for (const file of exportedFiles(manifest.exports).filter((name) => name.startsWith('dist/'))) writeFileSync(join(root, FROM, file), 'export {};\n');
    writeFileSync(join(root, FROM, 'dist/runs.mjs'), `export const OutcomeBar = () => '${drawn}';\n`);
    const { env } = world(dir, registry);
    const built = await node('npm/build.mjs', ['ui', '--out', join(dir, 'dist')], { env, root });
    assert.equal(built.status, 0, built.stderr);
    registry.add(readFileSync(built.stdout.trim()));
    // The React a consumer has, from this repository's own install of it.
    const react = createRequire(join(REPO_ROOT, FROM, 'package.json'));
    const scheduler = createRequire(react.resolve('react-dom/package.json'));
    for (const from of [react.resolve('react/package.json'), react.resolve('react-dom/package.json'), scheduler.resolve('scheduler/package.json')]) {
      const packed = await run('npm', ['pack', dirname(from), '--ignore-scripts', '--pack-destination', dir, '--json'], { env });
      assert.equal(packed.status, 0, packed.stderr);
      registry.add(readFileSync(join(dir, JSON.parse(packed.stdout)[0].filename)));
    }
    const verified = await node('npm/verify.mjs', ['ui', VERSION], { env: { ...env, LLMLINT_NPM_VERIFY_PROVENANCE: '0' }, root });
    assert.equal(verified.status, status, `${verified.stdout}${verified.stderr}`);
    assert.match(`${verified.stdout}${verified.stderr}`, said);
  }
});
