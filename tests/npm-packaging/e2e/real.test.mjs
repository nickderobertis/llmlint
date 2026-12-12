// The real thing, end to end: llmlint and llmlint-test built for the host,
// packed by the npm tooling from release-shaped archives, published to the
// stand-in registry, and installed with the real oneharness-cli into an
// isolated prefix and cache with a clean PATH, once globally and once as a
// project's dev dependency. oneharness-cli is the release `just bootstrap`
// keeps (llmlint-test/oneharness-version, as llmlint-test's PyPI packaging
// journey pins its wheel): its launcher and host platform package are fetched
// from npm (the network) at that pinned version, checked against the sha512
// integrity npm publishes for it, and served by the stand-in, so the journey proves the
// wiring rather than following whatever oneharness npm calls newest.
// The installed commands print the crates' versions, and `llmlint-test check`
// (no model turn) runs the installed llmlint, which runs the installed
// oneharness (`llmlint doctor` names the one it ran).
//
// The `e2e` target, reached through npm-packaging's `test` (dependsOn): only
// an edit to the npm tooling or this suite runs it, never a source change.

import assert from 'node:assert/strict';
import { spawnSync, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { after, before, test } from 'node:test';

import { startRegistry } from '../registry.mjs';
import {
  REPO_ROOT, binariesWith, build, crateVersion, hostTarget, installGlobal, releaseArchives, run, world,
} from '../helpers.mjs';

const SKIP = process.platform !== 'linux' || !hostTarget()
  ? 'the Linux gate runs the real-binary journey; Windows and macOS installs are the release verify jobs\''
  : false;
const CLI = crateVersion('cli');
const TEST = crateVersion('test');

// The executable cargo built for `args`, from its JSON messages.
function cargoBuild(args) {
  const built = spawnSync('cargo', ['build', '--locked', '--message-format=json-render-diagnostics', ...args], {
    cwd: REPO_ROOT, encoding: 'utf8', maxBuffer: 256 << 20, stdio: ['ignore', 'pipe', 'inherit'],
  });
  assert.equal(built.status, 0, `cargo build ${args.join(' ')} failed (above)`);
  const executables = built.stdout.split('\n').filter(Boolean).map((l) => JSON.parse(l))
    .filter((m) => m.reason === 'compiler-artifact' && m.executable).map((m) => m.executable);
  assert.equal(executables.length, 1, `cargo build ${args.join(' ')} built ${executables.join(', ')}`);
  return executables[0];
}

let dir;
let registry;
before(async () => {
  if (SKIP) return;
  dir = mkdtempSync(join(tmpdir(), 'llmlint-npm-e2e-'));
  const llmlint = cargoBuild(['-p', 'llmlint', '--bin', 'llmlint']);
  const llmlintTest = cargoBuild(['--manifest-path', 'llmlint-test/Cargo.toml', '--bin', 'llmlint-test']);
  registry = await startRegistry();
  const kept = readFileSync(join(REPO_ROOT, 'llmlint-test/oneharness-version'), 'utf8').trim();
  const npmjs = world(join(dir, 'npmjs'), 'https://registry.npmjs.org/');
  for (const spec of [`oneharness-cli@${kept}`, `@oneharness/cli-${process.platform}-${process.arch}@${kept}`]) {
    // Pinned, and held to the integrity npm publishes for that version before
    // the stand-in serves it.
    const published = await run('npm', ['view', spec, 'dist.integrity'], { env: npmjs.env, cwd: npmjs.dir });
    assert.equal(published.status, 0, `npm view ${spec}: ${published.stderr}`);
    const integrity = published.stdout.trim();
    assert.match(integrity, /^sha512-[A-Za-z0-9+/]+=*$/, `${spec} publishes no sha512 integrity`);
    const fetched = await run('npm', ['pack', spec, '--pack-destination', npmjs.dir, '--json'], { env: npmjs.env, cwd: npmjs.dir });
    assert.equal(fetched.status, 0, `npm pack ${spec}: ${fetched.stderr}`);
    const bytes = readFileSync(join(npmjs.dir, JSON.parse(fetched.stdout)[0].filename));
    assert.equal(`sha512-${createHash('sha512').update(bytes).digest('base64')}`, integrity, `${spec} does not match its published integrity`);
    registry.add(bytes);
  }
  const { env } = world(join(dir, 'build'), registry);
  const cli = await build('cli', releaseArchives(join(dir, 'cli'), 'cli', CLI, binariesWith(readFileSync(llmlint), 'cli')), dir, env);
  const tst = await build('test', releaseArchives(join(dir, 'test'), 'test', TEST, binariesWith(readFileSync(llmlintTest), 'test')), dir, env);
  for (const tgz of [...cli.tarballs, ...tst.tarballs]) registry.add(readFileSync(tgz));
});
after(async () => {
  await registry?.close();
  if (dir) rmSync(dir, { recursive: true, force: true });
});

// A world installing from the stand-in, with git (for the scratch repository)
// beside Node and npm on PATH.
function realWorld(name) {
  const root = join(dir, name);
  const git = join(root, 'git-bin');
  mkdirSync(git, { recursive: true });
  symlinkSync(execFileSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).trim(), join(git, 'git'));
  const w = world(root, registry, { path: [git] });
  w.env.GIT_CONFIG_NOSYSTEM = '1';
  return w;
}

// A repository `llmlint-test check` prepares, with no case and no model turn.
function repository(w) {
  const repo = join(w.dir, 'repo');
  mkdirSync(repo);
  const git = (...args) => execFileSync('git', args, { cwd: repo, env: w.env });
  git('init', '-q', '-b', 'main');
  git('-c', 'user.name=e2e', '-c', 'user.email=e2e@example.invalid', '-c', 'commit.gpgsign=false', 'commit', '-q', '--allow-empty', '-m', 'start');
  writeFileSync(join(repo, 'llmlint.yml'), 'version: 1\nfiles:\n  include: ["**"]\nrules:\n  - { name: small_functions, description: "Functions are small." }\n');
  writeFileSync(join(repo, 'oneharness.llmlint.toml'), 'harnesses = ["claude-code"]\n');
  return repo;
}

function chainHolds(check, doctor, installedUnder) {
  assert.equal(check.status, 0, `llmlint-test check: ${check.stdout}${check.stderr}`);
  assert.match(check.stdout, /0 case\(s\): 0 ready, 0 refused, 0 errored/);
  assert.equal(doctor.status, 0, `llmlint doctor: ${doctor.stdout}${doctor.stderr}`);
  const ran = doctor.stdout.match(/^oneharness: oneharness \S+ \((.+)\)$/m);
  assert.ok(ran, doctor.stdout);
  assert.ok(ran[1].startsWith(installedUnder) && /node_modules[\\/]\.bin[\\/]oneharness$/.test(ran[1]), `llmlint ran ${ran[1]}`);
}

test('installed globally, the real llmlint-test reaches the real llmlint, which reaches the real oneharness', { skip: SKIP, timeout: 600000 }, async () => {
  const w = realWorld('global');
  const installed = await installGlobal(w, [`@llmlint/test@${TEST}`]);
  assert.equal(installed.status, 0, installed.stderr);
  assert.deepEqual(readdirSync(w.bin), ['llmlint-test']);
  w.env.PATH = `${w.bin}${delimiter}${w.env.PATH}`;

  assert.equal((await run('llmlint-test', ['--version'], { env: w.env })).stdout, `llmlint-test ${TEST}\n`);
  const llmlint = join(w.prefix, 'lib', 'node_modules', '@llmlint', 'test', 'node_modules', '.bin', 'llmlint');
  assert.equal((await run(llmlint, ['--version'], { env: w.env })).stdout, `llmlint ${CLI}\n`);

  const repo = repository(w);
  chainHolds(
    await run('llmlint-test', ['check'], { env: w.env, cwd: repo }),
    await run(llmlint, ['doctor'], { env: w.env, cwd: repo }),
    w.prefix,
  );
});

test('as a dev dependency run through npx, the real llmlint-test reaches the real llmlint and oneharness', { skip: SKIP, timeout: 600000 }, async () => {
  const w = realWorld('local');
  const repo = repository(w);
  writeFileSync(join(repo, 'package.json'), '{ "name": "consumer", "private": true }\n');
  const installed = await run('npm', ['install', '--save-dev', `@llmlint/test@${TEST}`], { env: w.env, cwd: repo });
  assert.equal(installed.status, 0, installed.stderr);

  const npx = (...args) => run('npx', ['--no-install', ...args], { env: w.env, cwd: repo });
  assert.equal((await npx('llmlint-test', '--version')).stdout, `llmlint-test ${TEST}\n`);
  assert.equal((await npx('llmlint', '--version')).stdout, `llmlint ${CLI}\n`);
  chainHolds(await npx('llmlint-test', 'check'), await npx('llmlint', 'doctor'), repo);
});
