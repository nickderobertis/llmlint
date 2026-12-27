// What a release must refuse before it publishes, and what its check of the installed
// program must not let pass. Offline: a scratch checkout, and a program that lacks one thing.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../../..', import.meta.url));

function scratch(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'llmlint-ui-refusals-')));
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

// A program that is an installed llmlint-ui but for what `being` changes of it.
const PROGRAM = `#!/usr/bin/env node
const { createServer } = require('node:http');
const being = JSON.parse(require('node:fs').readFileSync(__filename + '.json', 'utf8'));
if (process.argv[2] === '--version') {
  if (being.version === null) process.exit(1);
  console.log(being.version);
} else if (being.ends) {
  console.error(being.ends);
  process.exit(3);
} else {
  createServer((asked, answer) => {
    const body = being.answers[asked.url];
    answer.writeHead(typeof body === 'string' ? 200 : 500);
    answer.end(body ?? undefined);
  }).listen(0, '127.0.0.1', function () { console.log('llmlint-ui: http://127.0.0.1:' + this.address().port + '/'); });
}
`;
const ANSWERS = {
  '/': '<title>llmlint</title><script src="/assets/index-1.js"></script>',
  '/assets/index-1.js': 'draw()',
  '/api/runs': '{"rows":[]}',
  '/api/links': '{"state":"ready"}',
};

test('the check of an installed program passes a whole one, and says what any other lacks', (t) => {
  const program = join(scratch(t), 'llmlint-ui');
  writeFileSync(program, PROGRAM, { mode: 0o755 });
  const check = (change, answers = {}) => {
    const being = { version: 'llmlint-ui 7.8.9', ...change, answers: { ...ANSWERS, ...answers } };
    writeFileSync(`${program}.json`, JSON.stringify(being));
    return spawnSync('bash', [join(ROOT, '.github/scripts/smoke-ui.sh'), '7.8.9', program], { encoding: 'utf8' });
  };
  const passed = check({});
  assert.deepEqual([passed.status, passed.stdout], [0, 'smoke test passed for llmlint-ui 7.8.9: links ready\n'], passed.stderr);

  for (const [change, answers, why] of [
    [{ version: null }, {}, /--version failed/],
    [{ version: 'llmlint-ui 7.8.8' }, {}, /says 'llmlint-ui 7\.8\.8', not 'llmlint-ui 7\.8\.9'/],
    [{ ends: 'no such address' }, {}, /it has ended and printed no address.*it said 'no such address'/],
    [{}, { '/': null }, /its page was not served/],
    [{}, { '/': 'the API is at /api' }, /it was built without its page/],
    [{}, { '/': '<title>llmlint</title>' }, /its page names no script/],
    [{}, { '/assets/index-1.js': null }, /names \/assets\/index-1\.js, which it does not serve/],
    [{}, { '/assets/index-1.js': '' }, /serves \/assets\/index-1\.js empty/],
    [{}, { '/api/runs': null }, /its API did not answer/],
    [{}, { '/api/runs': '{"rows":[{}]}' }, /listed something other than no runs/],
    [{}, { '/api/links': null }, /\/api\/links did not answer/],
    [{}, { '/api/links': '{}' }, /\/api\/links gave no state: \{\}/],
  ]) {
    const { status, stdout, stderr } = check(change, answers);
    assert.deepEqual([status, stdout, why.test(stderr)], [1, '', true], `${why}: ${stderr}`);
  }
});
