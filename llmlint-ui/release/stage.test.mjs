// What stage.mjs refuses before anything is published, over a scratch checkout.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../..', import.meta.url));

function scratch(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'llmlint-ui-stage-')));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test('no crate or wheel is laid out without its page, over other files, or from a manifest it cannot stamp', (t) => {
  const dir = scratch(t);
  const root = join(dir, 'checkout');
  const own = ['src', 'build.rs', 'README.md', 'pyproject.toml', 'Cargo.lock', 'Cargo.toml', 'release'].map((name) => `llmlint-ui/${name}`);
  for (const path of ['npm', 'Cargo.toml', 'LICENSE', ...own]) cpSync(join(ROOT, path), join(root, path), { recursive: true });
  const stage = (kind, out) => spawnSync('node', [join(root, 'llmlint-ui/release/stage.mjs'), kind, '--out', out], { encoding: 'utf8' });
  const refused = (out, why) => {
    const { status, stderr } = stage('crate', out);
    assert.deepEqual([status, why.test(stderr)], [1, true], stderr);
  };

  refused(join(dir, 'unbuilt'), /the page is not built; run `bash scripts\/nx run ui-explorer:build`/);
  assert.ok(!existsSync(join(dir, 'unbuilt')));

  mkdirSync(join(root, 'llmlint-ui/page/dist'), { recursive: true });
  writeFileSync(join(root, 'llmlint-ui/page/dist/index.html'), '<title>llmlint</title>');
  const used = join(dir, 'used');
  mkdirSync(used);
  writeFileSync(join(used, 'left.txt'), 'of an earlier release');
  refused(used, /is not empty; stage into a new directory/);
  assert.deepEqual(readdirSync(used), ['left.txt']);
  assert.equal(readFileSync(join(used, 'left.txt'), 'utf8'), 'of an earlier release');

  const manifest = join(root, 'llmlint-ui/Cargo.toml');
  const whole = readFileSync(manifest, 'utf8');
  for (const [at, text] of [whole.replace('version = "0.0.0"', 'version = "0.0.1"'), `${whole}\n[package.metadata.more]\nversion = "0.0.0"\n`].entries()) {
    writeFileSync(manifest, text);
    refused(join(dir, `stamped-${at}`), /does not hold .*version = .* once/);
    assert.ok(!existsSync(join(dir, `stamped-${at}`, 'Cargo.toml')));
  }
  writeFileSync(manifest, whole);
  assert.equal(stage('crate', join(dir, 'whole')).status, 0);
});
