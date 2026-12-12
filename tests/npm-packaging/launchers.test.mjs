// The launchers, installed from the stand-in registry the way a consumer
// installs them — globally, and as a project's dev dependency run through
// `npx` — into an isolated prefix and cache, with a PATH holding only Node, npm
// and the prefix's commands. Each runs the host's packaged executable (a
// stand-in that looks its dependency up as the real binary does) with the
// caller's arguments, streams and exit status, and wires its dependencies'
// commands in: @llmlint/cli's executable reaches the `oneharness` its
// oneharness-cli dependency installed, and @llmlint/test's reaches `llmlint`
// through the @llmlint/cli launcher, and through it `oneharness`.

import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { after, before, test } from 'node:test';

import { startRegistry } from './registry.mjs';
import {
  SKIP, binariesWith, build, calls, crateVersion, installGlobal, llmlintStandIn, llmlintTestStandIn, oneharnessCli,
  pyprojectFloor, releaseArchives, run, scratch, world,
} from './helpers.mjs';

const CLI = crateVersion('cli');
const TEST = crateVersion('test');
const ONEHARNESS = pyprojectFloor('cli');

let registry;
let shared;
before(async () => {
  if (SKIP) return;
  shared = mkdtempSync(join(tmpdir(), 'llmlint-npm-launchers-'));
  registry = await startRegistry();
  const { env } = world(shared, registry);
  const cli = await build('cli', releaseArchives(join(shared, 'cli'), 'cli', CLI, binariesWith(llmlintStandIn(CLI), 'cli')), shared, env);
  const tst = await build('test', releaseArchives(join(shared, 'test'), 'test', TEST, binariesWith(llmlintTestStandIn(TEST), 'test')), shared, env);
  for (const tgz of [...cli.tarballs, ...tst.tarballs]) registry.add(readFileSync(tgz));
  // An oneharness-cli below the floor beside one at it: the floor decides.
  registry.add(await oneharnessCli(shared, '0.0.1', env));
  registry.add(await oneharnessCli(shared, ONEHARNESS, env));
});
after(async () => {
  await registry?.close();
  if (shared) rmSync(shared, { recursive: true, force: true });
});

// A world with `specs` installed globally and its prefix's commands first on PATH.
async function globalWorld(t, specs, extra) {
  const w = world(scratch(t), registry);
  const installed = await installGlobal(w, specs, extra);
  assert.equal(installed.status, 0, installed.stderr);
  w.env.PATH = `${w.bin}${delimiter}${w.env.PATH}`;
  return w;
}

const manifest = (dir) => JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
const globalRoot = (w) => join(w.prefix, 'lib', 'node_modules');

test('@llmlint/cli installed globally runs its executable with the caller\'s arguments, streams and exit status', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  assert.deepEqual(readdirSync(w.bin), ['llmlint'], 'only the top-level command is linked');

  const version = await run('llmlint', ['--version'], { env: w.env });
  assert.equal(version.stdout, `llmlint ${CLI}\n`);
  const exited = await run('llmlint', ['exit', '7', 'a b', '--flag=c'], { env: w.env });
  assert.equal(exited.status, 7);
  assert.deepEqual(calls(w).at(-1).args, ['exit', '7', 'a b', '--flag=c']);
  const echoed = await run('llmlint', ['echo'], { env: w.env, input: 'from stdin\n' });
  assert.equal(echoed.status, 0);
  assert.equal(echoed.stdout, 'from stdin\n');
  assert.equal(echoed.stderr, 'echo on stderr\n');
});

test('an executable killed by a signal leaves the launcher killed by the same signal', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  for (const signal of ['SIGTERM', 'SIGINT']) {
    const killed = await run('llmlint', ['signal', signal], { env: w.env });
    assert.equal(killed.signal, signal, `${signal}: status ${killed.status}, stderr ${killed.stderr}`);
    assert.equal(killed.status, null);
  }
});

test('@llmlint/cli\'s executable reaches the oneharness its oneharness-cli dependency installed, at the pyproject.toml floor', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  const doctor = await run('llmlint', ['doctor'], { env: w.env });
  assert.equal(doctor.status, 0, doctor.stderr);
  assert.equal(doctor.stdout, `oneharness ${ONEHARNESS}\n`);

  const cli = join(globalRoot(w), '@llmlint', 'cli');
  assert.deepEqual(manifest(cli).dependencies, { 'oneharness-cli': `>=${ONEHARNESS}` });
  const oneharness = dirname(realpathSync(join(cli, 'node_modules', 'oneharness-cli', 'package.json')));
  // The registry holds one oneharness-cli below the floor and one at it.
  assert.equal(manifest(oneharness).version, ONEHARNESS);

  const [llmlint, harness] = calls(w);
  assert.equal(llmlint.program, 'llmlint');
  const linked = llmlint.env.LLMLINT_ONEHARNESS_BIN;
  assert.equal(linked, join(cli, 'node_modules', '.bin', 'oneharness'));
  assert.ok(llmlint.path.startsWith(`${dirname(linked)}${delimiter}`), 'its directory is first on the child\'s PATH');
  assert.equal(harness.program, 'oneharness');
  assert.equal(harness.version, ONEHARNESS);
  assert.deepEqual(harness.args, ['--version']);
});

test('an override variable the caller set reaches the executable unchanged', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  const custom = join(w.dir, 'custom-oneharness');
  writeFileSync(custom, '#!/usr/bin/env node\nrequire("node:fs").appendFileSync(process.env.NPM_STANDIN_LOG, JSON.stringify({ program: "custom" }) + "\\n");\n', { mode: 0o755 });
  const doctor = await run('llmlint', ['doctor'], { env: { ...w.env, LLMLINT_ONEHARNESS_BIN: custom } });
  assert.equal(doctor.status, 0, doctor.stderr);
  const [llmlint, reached] = calls(w);
  assert.equal(llmlint.env.LLMLINT_ONEHARNESS_BIN, custom);
  assert.deepEqual(reached, { program: 'custom' });

  // Set, even empty, is left as set: the executable falls back to PATH.
  rmSync(w.log);
  const empty = await run('llmlint', ['doctor'], { env: { ...w.env, LLMLINT_ONEHARNESS_BIN: '' } });
  assert.equal(empty.status, 0, empty.stderr);
  assert.equal(calls(w)[0].env.LLMLINT_ONEHARNESS_BIN, '');
  assert.equal(calls(w)[1].program, 'oneharness');
});

test('@llmlint/test installed globally reaches llmlint through the @llmlint/cli launcher, and through it oneharness', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/test@${TEST}`]);
  assert.deepEqual(readdirSync(w.bin), ['llmlint-test'], 'neither llmlint nor oneharness is linked onto the prefix');

  const version = await run('llmlint-test', ['--version'], { env: w.env });
  assert.equal(version.stdout, `llmlint-test ${TEST}\n`);
  const check = await run('llmlint-test', ['check'], { env: w.env });
  assert.equal(check.status, 0, check.stderr);
  assert.equal(check.stdout, `oneharness ${ONEHARNESS}\n`);

  const testDir = join(globalRoot(w), '@llmlint', 'test');
  const floor = pyprojectFloor('test');
  assert.deepEqual(manifest(testDir).dependencies, { '@llmlint/cli': `>=${floor}` });
  const cliDir = dirname(realpathSync(join(testDir, 'node_modules', '@llmlint', 'cli', 'package.json')));
  assert.equal(manifest(cliDir).version, CLI);

  const [tester, llmlint, harness] = calls(w);
  assert.equal(tester.program, 'llmlint-test');
  assert.equal(tester.env.LLMLINT_TEST_LLMLINT__BIN, join(testDir, 'node_modules', '.bin', 'llmlint'));
  assert.match(tester.env.LLMLINT_TEST_JUDGE__ONEHARNESS_BIN, /node_modules[\\/]\.bin[\\/]oneharness$/);
  assert.ok(existsSync(tester.env.LLMLINT_TEST_JUDGE__ONEHARNESS_BIN));
  assert.equal(llmlint.program, 'llmlint');
  assert.deepEqual(llmlint.args, ['doctor']);
  assert.match(llmlint.env.LLMLINT_ONEHARNESS_BIN, /node_modules[\\/]\.bin[\\/]oneharness$/);
  assert.equal(harness.program, 'oneharness');

  // The caller's own setting wins over the wiring.
  rmSync(w.log);
  const own = await run('llmlint-test', ['check'], { env: { ...w.env, LLMLINT_TEST_LLMLINT__BIN: '' } });
  assert.equal(own.status, 0, own.stderr);
  assert.equal(calls(w)[0].env.LLMLINT_TEST_LLMLINT__BIN, '');
  assert.equal(calls(w)[1].program, 'llmlint', 'found on the PATH the launcher prepended');

  // So does its own judge harness, while llmlint is still wired.
  rmSync(w.log);
  const judge = join(w.dir, 'judge-oneharness');
  const judged = await run('llmlint-test', ['check'], { env: { ...w.env, LLMLINT_TEST_JUDGE__ONEHARNESS_BIN: judge } });
  assert.equal(judged.status, 0, judged.stderr);
  assert.equal(calls(w)[0].env.LLMLINT_TEST_JUDGE__ONEHARNESS_BIN, judge);
  assert.equal(calls(w)[0].env.LLMLINT_TEST_LLMLINT__BIN, join(testDir, 'node_modules', '.bin', 'llmlint'));
});

test('as a dev dependency run through npx, both launchers reach their dependencies', { skip: SKIP }, async (t) => {
  const w = world(scratch(t), registry);
  const project = join(w.dir, 'project');
  mkdirSync(project);
  writeFileSync(join(project, 'package.json'), '{ "name": "consumer", "private": true }\n');
  const installed = await run('npm', ['install', '--save-dev', `@llmlint/test@${TEST}`], { env: w.env, cwd: project });
  assert.equal(installed.status, 0, installed.stderr);
  assert.ok(!existsSync(w.prefix), 'nothing was installed globally');

  const check = await run('npx', ['--no-install', 'llmlint-test', 'check'], { env: w.env, cwd: project });
  assert.equal(check.status, 0, check.stderr);
  assert.equal(check.stdout, `oneharness ${ONEHARNESS}\n`);
  const [tester, llmlint, harness] = calls(w);
  assert.equal(tester.env.LLMLINT_TEST_LLMLINT__BIN, join(project, 'node_modules', '.bin', 'llmlint'));
  assert.equal(llmlint.env.LLMLINT_ONEHARNESS_BIN, join(project, 'node_modules', '.bin', 'oneharness'));
  assert.equal(harness.program, 'oneharness');

  rmSync(w.log);
  const exited = await run('npx', ['--no-install', 'llmlint', 'exit', '5', 'x'], { env: w.env, cwd: project });
  assert.equal(exited.status, 5);
  assert.deepEqual(calls(w)[0].args, ['exit', '5', 'x']);
});

test('with its dependency or its command link gone, the launcher wires nothing and the executable finds the caller\'s own', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  const cli = join(globalRoot(w), '@llmlint', 'cli');
  const own = join(w.dir, 'own-bin');
  mkdirSync(own);
  writeFileSync(join(own, 'oneharness'), '#!/usr/bin/env node\nrequire("node:fs").appendFileSync(process.env.NPM_STANDIN_LOG, JSON.stringify({ program: "own" }) + "\\n");\n', { mode: 0o755 });
  const env = { ...w.env, PATH: `${w.env.PATH}${delimiter}${own}` };
  for (const [what, remove] of [
    ['the .bin link', join(cli, 'node_modules', '.bin', 'oneharness')],
    ['the oneharness-cli package', join(cli, 'node_modules', 'oneharness-cli')],
  ]) {
    rmSync(remove, { recursive: true });
    rmSync(w.log, { force: true });
    const doctor = await run('llmlint', ['doctor'], { env });
    assert.equal(doctor.status, 0, `${what}: ${doctor.stderr}`);
    const [llmlint, reached] = calls(w);
    assert.equal(llmlint.env.LLMLINT_ONEHARNESS_BIN, null, `${what}: no override is set`);
    assert.ok(!llmlint.path.includes(join(cli, 'node_modules', '.bin')), `${what}: nothing is prepended`);
    assert.deepEqual(reached, { program: 'own' }, `${what}: the caller's oneharness ran`);
  }

  // With none on the caller's PATH either, the executable's own error stands.
  const none = await run('llmlint', ['doctor'], { env: w.env });
  assert.equal(none.status, 3);
  assert.match(none.stderr, /llmlint: oneharness not found/);
});

test('a platform package whose binary cannot run fails with the launcher\'s own diagnostic', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  const binary = join(globalRoot(w), '@llmlint', 'cli', 'node_modules', '@llmlint', `cli-${process.platform}-${process.arch}`, 'bin', 'llmlint');
  chmodSync(binary, 0o644);
  const unexecutable = await run('llmlint', ['--version'], { env: w.env });
  assert.equal(unexecutable.status, 1);
  assert.match(unexecutable.stderr, new RegExp(`^llmlint: could not run ${binary.replaceAll(/[.*+?^${}()|[\]\\/]/g, '\\$&')}: .*EACCES`));
  rmSync(binary);
  const missing = await run('llmlint', ['--version'], { env: w.env });
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /^llmlint: could not run .*: .*ENOENT/);
});

test('on a platform with no package, or without its platform package, the launcher says how else to install', { skip: SKIP }, async (t) => {
  const w = await globalWorld(t, [`@llmlint/cli@${CLI}`]);
  const preload = join(w.dir, 'riscv.cjs');
  writeFileSync(preload, "Object.defineProperty(process, 'arch', { value: 'riscv64' });\n");
  const launcher = join(globalRoot(w), '@llmlint', 'cli', 'bin', 'llmlint.js');
  const elsewhere = await run(process.execPath, ['--require', preload, launcher, '--version'], { env: w.env });
  assert.equal(elsewhere.status, 1);
  assert.match(elsewhere.stderr, new RegExp(`llmlint: no prebuilt llmlint for ${process.platform}-riscv64; npm packages exist for linux-x64, linux-arm64, darwin-arm64, win32-x64`));
  assert.match(elsewhere.stderr, /pip install llmlint-cli.*cargo install llmlint --locked.*scripts\/install\.sh/);

  // What a skipped optional dependency leaves (npm installs a global
  // package's optional dependencies even under --omit=optional).
  rmSync(join(globalRoot(w), '@llmlint', 'cli', 'node_modules', '@llmlint'), { recursive: true });
  const bare = w;
  const missing = await run('llmlint', ['--version'], { env: bare.env });
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, new RegExp(`the platform package @llmlint/cli-${process.platform}-${process.arch} is not installed`));
  assert.match(missing.stderr, /pip install llmlint-cli/);
});
