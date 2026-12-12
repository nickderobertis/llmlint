// npm/verify.mjs, the verifier both release workflows run, pointed at the
// stand-in registry: it succeeds when the published launcher installs globally
// and its command reports the expected version, passes its smoke commands and
// reaches its dependency chain, including after waiting out a registry error
// and a release npm does not serve yet; and it fails, naming the package and
// version, when the version never appears, when an install fails, when the
// installed command reports another version, when a smoke command or the
// scratch repository's git fails, or when provenance is missing or does not
// verify.

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { execFileSync } from 'node:child_process';

import { Refusal, cmdArg } from '../../npm/packages.mjs';
import { startRegistry } from './registry.mjs';
import {
  SKIP, binariesWith, build, calls, crateVersion, llmlintStandIn, llmlintTestStandIn, node, oneharnessCli,
  pyprojectFloor, releaseArchives, scratch, tempDir, world,
} from './helpers.mjs';

const CLI = crateVersion('cli');
const TEST = crateVersion('test');

let shared;
let good;
let lying;
let attested;
let cliTarballs;
let harness;
before(async () => {
  if (SKIP) return;
  shared = tempDir('llmlint-npm-verify-');
  good = await startRegistry();
  lying = await startRegistry();
  attested = await startRegistry({ attested: true });
  const { env } = world(shared, good);
  harness = await oneharnessCli(shared, pyprojectFloor('cli'), env);
  const cli = await build('cli', releaseArchives(join(shared, 'cli'), 'cli', CLI, binariesWith(llmlintStandIn(CLI), 'cli')), shared, env);
  const tst = await build('test', releaseArchives(join(shared, 'test'), 'test', TEST, binariesWith(llmlintTestStandIn(TEST), 'test')), shared, env);
  cliTarballs = cli.tarballs.map((tgz) => readFileSync(tgz));
  for (const tgz of [...cli.tarballs, ...tst.tarballs]) {
    good.add(readFileSync(tgz));
    attested.add(readFileSync(tgz));
  }
  good.add(harness);
  attested.add(harness);
  // A release whose packaged executable reports a version other than its package's.
  const other = join(shared, 'other');
  const wrong = await build('cli', releaseArchives(join(other, 'cli'), 'cli', CLI, binariesWith(llmlintStandIn('0.0.0'), 'cli')), other, env);
  for (const tgz of wrong.tarballs) lying.add(readFileSync(tgz));
  lying.add(harness);
});
after(async () => {
  await good?.close();
  await lying?.close();
  await attested?.close();
  if (shared) rmSync(shared, { recursive: true, force: true });
});

// A world whose PATH holds Node, npm and git (llmlint-test's chain runs in a
// scratch repository), and a short wait.
function verifier(t, registry, { gitScript } = {}) {
  const dir = scratch(t);
  const git = join(dir, 'git-bin');
  mkdirSync(git);
  if (gitScript) writeFileSync(join(git, 'git'), gitScript, { mode: 0o755 });
  else symlinkSync(execFileSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).trim(), join(git, 'git'));
  const w = world(dir, registry, { path: [git] });
  Object.assign(w.env, { LLMLINT_NPM_VERIFY_PROVENANCE: '0', LLMLINT_NPM_VERIFY_ATTEMPTS: '2', LLMLINT_NPM_VERIFY_DELAY: '0' });
  return w;
}

test('a published @llmlint/cli installs, reports its version, passes its smoke commands and reaches oneharness', { skip: SKIP }, async (t) => {
  const w = verifier(t, good);
  const result = await node('npm/verify.mjs', ['cli', CLI], { env: w.env });
  assert.equal(result.status, 0, result.stderr);
  for (const command of ['--version', '--help', 'init', 'config', 'doctor']) {
    assert.match(result.stdout, new RegExp(`^\\$ llmlint ${command}$`, 'm'));
  }
  assert.match(result.stdout, new RegExp(`verified @llmlint/cli@${CLI} from npm`));
  assert.deepEqual(calls(w).map((c) => c.program).slice(-2), ['llmlint', 'oneharness'], 'doctor reached oneharness');
});

test('a published @llmlint/test installs and its llmlint-test reaches llmlint, and through it oneharness', { skip: SKIP }, async (t) => {
  const w = verifier(t, good);
  const result = await node('npm/verify.mjs', ['test', TEST], { env: w.env });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^\$ llmlint-test schema config$/m);
  assert.match(result.stdout, /^\$ llmlint-test check$/m);
  assert.deepEqual(calls(w).slice(-3).map((c) => c.program), ['llmlint-test', 'llmlint', 'oneharness']);
});

test('a version that never appears fails, naming the package and version', { skip: SKIP }, async (t) => {
  const w = verifier(t, good);
  const result = await node('npm/verify.mjs', ['cli', '9.9.9'], { env: w.env });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /npm-verify: @llmlint\/cli@9\.9\.9: did not appear on npm within 2 attempts \(npm does not serve @llmlint\/cli@9\.9\.9, @llmlint\/cli-\w+-\w+@9\.9\.9 yet\)/);
});

// A registry starts out lacking the release and then failing outright, as npm
// does while a publish propagates; the wait outlasts both.
test('a version that appears during the wait, after a registry error, is verified', { skip: SKIP }, async (t) => {
  const late = await startRegistry();
  t.after(() => late.close());
  late.failRequests('GET @llmlint/cli');
  const w = verifier(t, late);
  const running = node('npm/verify.mjs', ['cli', CLI], { env: { ...w.env, LLMLINT_NPM_VERIFY_ATTEMPTS: '60', LLMLINT_NPM_VERIFY_DELAY: '1' } });
  // The 500, then a 404: the release is absent, not yet published.
  while (late.requests.filter((r) => r === 'GET @llmlint/cli').length < 2) await new Promise((tick) => setTimeout(tick, 50));
  for (const bytes of cliTarballs) late.add(bytes);
  late.add(harness);
  const result = await running;
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, new RegExp(`^attempt 1/60: cannot ask npm for @llmlint/cli@${CLI}: .*500`, 'm'));
  assert.match(result.stdout, new RegExp(`^attempt 2/60: npm does not serve @llmlint/cli@${CLI}`, 'm'));
  assert.match(result.stdout, new RegExp(`verified @llmlint/cli@${CLI} from npm`));
});

test('a launcher whose install fails, globally or in the provenance project, fails naming the package and version', { skip: SKIP }, async (t) => {
  // npm serves the launcher and its platform package but no oneharness-cli.
  const partial = await startRegistry();
  t.after(() => partial.close());
  for (const bytes of cliTarballs) partial.add(bytes);
  const global = await node('npm/verify.mjs', ['cli', CLI], { env: verifier(t, partial).env });
  assert.equal(global.status, 1, global.stdout);
  assert.match(global.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: npm install --global failed: .*oneharness-cli`));

  // The global install succeeds; the provenance project's install then finds
  // the registry failing.
  const flaky = await startRegistry();
  t.after(() => flaky.close());
  for (const bytes of cliTarballs) flaky.add(bytes);
  flaky.add(harness);
  flaky.failRequests('GET oneharness-cli', { after: 1, times: 100 });
  const w = verifier(t, flaky);
  const local = await node('npm/verify.mjs', ['cli', CLI], { env: { ...w.env, LLMLINT_NPM_VERIFY_PROVENANCE: '1' } });
  assert.equal(local.status, 1, local.stdout);
  assert.match(local.stdout, /^\$ llmlint doctor$/m, 'the global install ran');
  assert.match(local.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: npm install --save-dev failed: .*500`));
});

test('a scratch repository git cannot create fails @llmlint/test\'s verify, naming the git step', { skip: SKIP }, async (t) => {
  const w = verifier(t, good, { gitScript: '#!/bin/sh\n[ "$1" = --version ] && exit 0\necho "fatal: stand-in git refuses" >&2\nexit 128\n' });
  const result = await node('npm/verify.mjs', ['test', TEST], { env: w.env });
  assert.equal(result.status, 1, result.stdout);
  assert.match(result.stderr, new RegExp(`npm-verify: @llmlint/test@${TEST}: git init -q failed in the scratch repository: fatal: stand-in git refuses`));
});

test('an installed command reporting another version fails, naming the package and version', { skip: SKIP }, async (t) => {
  const w = verifier(t, lying);
  const result = await node('npm/verify.mjs', ['cli', CLI], { env: w.env });
  assert.equal(result.status, 1);
  assert.match(result.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: the installed \`llmlint --version\` printed "llmlint 0.0.0", not "llmlint ${CLI}"`));
});

test('a failing smoke command fails, naming the package, version and command', { skip: SKIP }, async (t) => {
  const w = verifier(t, good);
  const result = await node('npm/verify.mjs', ['cli', CLI], { env: { ...w.env, NPM_STANDIN_FAIL: 'init' } });
  assert.equal(result.status, 1);
  assert.match(result.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: \`llmlint init\` exited 4: llmlint: failed on purpose`));

  const chain = await node('npm/verify.mjs', ['test', TEST], { env: { ...w.env, NPM_STANDIN_FAIL: 'check' } });
  assert.equal(chain.status, 1);
  assert.match(chain.stderr, new RegExp(`npm-verify: @llmlint/test@${TEST}: \`llmlint-test check\` exited 4`));
});

// The passing provenance path needs npm's own Sigstore-signed attestations,
// so it is proved by release.yml's verify-npm on a real release; offline, each
// way it can fail is.
test('a package with no provenance attestation, or whose signatures npm cannot verify, fails', { skip: SKIP }, async (t) => {
  const unattested = verifier(t, good);
  const missing = await node('npm/verify.mjs', ['cli', CLI], { env: { ...unattested.env, LLMLINT_NPM_VERIFY_PROVENANCE: '1' } });
  assert.equal(missing.status, 1, missing.stdout);
  assert.match(missing.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: npm serves no provenance attestation for @llmlint/cli@${CLI}`));

  const unverifiable = verifier(t, attested);
  const audit = await node('npm/verify.mjs', ['cli', CLI], { env: { ...unverifiable.env, LLMLINT_NPM_VERIFY_PROVENANCE: '1' } });
  assert.equal(audit.status, 1, audit.stdout);
  assert.match(audit.stderr, new RegExp(`npm-verify: @llmlint/cli@${CLI}: npm audit signatures failed: `));
});

// On Windows npm and the installed launcher are `.cmd` shims run through
// cmd.exe, so every argument the tooling hands one is quoted, and one cmd.exe
// would expand (%NAME%) or split (a quote, a line break) is refused rather
// than passed on changed. Pure, so it runs on every host.
test('a cmd.exe argument is quoted, and one cmd.exe would change is refused', () => {
  assert.equal(cmdArg('C:\\Users\\a b\\prefix'), '"C:\\Users\\a b\\prefix"');
  assert.equal(cmdArg('@llmlint/cli@1.2.3 & ^|<>'), '"@llmlint/cli@1.2.3 & ^|<>"');
  for (const bad of ['C:\\Temp\\%USERPROFILE%\\x', 'say "hi"', 'a\nb', 'a\rb']) {
    assert.throws(() => cmdArg(bad), (error) => error instanceof Refusal && /cannot pass .* through cmd\.exe/.test(error.message), bad);
  }
});
