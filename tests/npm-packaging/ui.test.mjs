// @llmlint/ui through the same scripts as the SDK: packed from what its build wrote at
// Cargo.toml's version, and published once, a rerun completing a publish that failed. The
// modules here are stand-ins for what its build writes: the real ones, and what they draw,
// are llmlint-ui-packaging's.

import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { exportedFiles, tarballContents } from '../../npm/packages.mjs';
import { REPO_ROOT, SKIP, checkoutAt, node, scratch, world } from './helpers.mjs';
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
