#!/usr/bin/env node
// Install a just-published package from npm the way a consumer does, and prove
// it works:
//
//   node npm/verify.mjs <cli|test|sdk|ui> <version>
//
// Both release workflows' verify-npm jobs run this, on Linux and on Windows.
// It waits for npm to serve the launcher and the host's platform package at
// <version>, installs the launcher globally into a scratch prefix (a fresh
// cache, so nothing cached stands in for the registry), and runs the installed
// command with only that prefix's commands, Node and git on PATH:
//
//   * `--version` must print exactly `<bin> <version>`;
//   * the smoke commands each workflow's verify-pypi runs (`llmlint --help`,
//     `init` and `config` in a scratch directory; `llmlint-test schema config`);
//   * the dependency chain, with no model turn: `llmlint doctor`, in which the
//     installed llmlint runs the installed oneharness; and for @llmlint/test,
//     `llmlint-test check` in a scratch repository, in which llmlint-test runs
//     the installed llmlint and that llmlint runs the installed oneharness.
//
// @llmlint/sdk has no command: it is installed into a scratch project, where
// npm/ask-sdk.mjs asks it questions, which the @llmlint/cli installed with it
// answers. @llmlint/ui has none either: npm/draw-ui.mjs draws one of its components there,
// with React beside it as a consumer has.
//
// Then, unless LLMLINT_NPM_VERIFY_PROVENANCE=0 (a registry that signs nothing,
// as the test suite's stand-in), it installs the package into a scratch
// project and requires `npm audit signatures` to verify the registry
// signatures and provenance attestations of what it installed, its own and
// its platform package's among them.
//
// Any failure exits non-zero naming the package and version. Reads
// LLMLINT_NPM_VERIFY_ATTEMPTS (default 60) and LLMLINT_NPM_VERIFY_DELAY
// (seconds, default 10) for the wait; the registry is npm's own configuration.

import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';

import {
  PACKAGES, REPO_ROOT, Refusal, cmdArg, envCount, fail, isVersion, npmError, npm, packageOf, refuseUsage, served, sleep,
} from './packages.mjs';

const SCRIPT = 'npm-verify';
const USAGE = 'usage: node npm/verify.mjs <cli|test|sdk|ui> <version>';
const windows = process.platform === 'win32';

// The directory holding `program` on PATH, or null.
function onPath(program) {
  for (const dir of (process.env.PATH ?? process.env.Path ?? '').split(delimiter)) {
    for (const ext of windows ? ['.exe', '.cmd', ''] : ['']) {
      const result = spawnSync(join(dir, program + ext), ['--version'], { stdio: 'ignore', shell: false });
      if (!result.error && result.status === 0) return dir;
    }
  }
  return null;
}

function waitFor(specs, attempts, delay) {
  let last = '';
  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    try {
      const missing = specs.filter((spec) => !served(spec));
      if (!missing.length) return;
      last = `npm does not serve ${missing.join(', ')} yet`;
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      last = error.message;
    }
    if (attempt < attempts) {
      process.stdout.write(`attempt ${attempt}/${attempts}: ${last}; waiting ${delay}s...\n`);
      sleep(delay);
    }
  }
  throw new Refusal(`did not appear on npm within ${attempts} attempts (${last})`);
}

// Install the command globally and run it with only what that install brings.
function verifyCommand(pkg, version, { scratch, cache }) {
  const spec = `${pkg.name}@${version}`;
  const prefix = join(scratch, 'prefix');
  const installed = npm(['install', '--global', '--prefix', prefix, '--cache', cache, '--prefer-online', '--no-audit', '--no-fund', spec]);
  if (installed.status !== 0) throw new Refusal(`npm install --global failed: ${npmError(installed.stderr)}`);

  const bin = windows ? prefix : join(prefix, 'bin');
  const git = onPath('git');
  const env = { ...process.env };
  for (const name of Object.keys(env)) if (name.toUpperCase() === 'PATH') delete env[name];
  env.PATH = [bin, dirname(process.execPath), ...(git ? [git] : [])].join(delimiter);
  const run = (args, cwd = scratch) => {
    const command = join(bin, windows ? `${pkg.bin}.cmd` : pkg.bin);
    // The installed `.cmd` shim runs only through cmd.exe: its path and
    // arguments are quoted, and refused if cmd.exe would change them.
    const result = spawnSync(windows ? cmdArg(command) : command, windows ? args.map(cmdArg) : args, {
      cwd, env, encoding: 'utf8', shell: windows, maxBuffer: 64 << 20,
    });
    const said = `${result.stdout ?? ''}${result.stderr ?? ''}${result.error ? result.error.message : ''}`.trim();
    if (result.status !== 0) throw new Refusal(`\`${pkg.bin} ${args.join(' ')}\` exited ${result.status ?? result.signal}: ${said}`);
    process.stdout.write(`$ ${pkg.bin} ${args.join(' ')}\n${said ? `${said}\n` : ''}`);
    return (result.stdout ?? '').trim();
  };

  const reported = run(['--version']);
  if (reported !== `${pkg.bin} ${version}`) throw new Refusal(`the installed \`${pkg.bin} --version\` printed ${JSON.stringify(reported)}, not "${pkg.bin} ${version}"`);
  const work = join(scratch, 'work');
  mkdirSync(work);
  if (pkg.key === 'cli') {
    run(['--help']);
    run(['init'], work);
    run(['config'], work);
    run(['doctor'], work);
  } else {
    run(['schema', 'config']);
    // llmlint-test reads the repository's HEAD commit.
    for (const args of [['init', '-q'], ['-c', 'user.name=npm-verify', '-c', 'user.email=npm-verify@example.invalid', '-c', 'commit.gpgsign=false', 'commit', '-q', '--allow-empty', '-m', 'start']]) {
      const step = spawnSync('git', args, { cwd: work, env, encoding: 'utf8', shell: false });
      if (step.status !== 0) throw new Refusal(`git ${args.join(' ')} failed in the scratch repository: ${step.stderr || step.error?.message}`);
    }
    writeFileSync(join(work, 'llmlint.yml'), 'version: 1\nfiles:\n  include: ["**"]\nrules:\n  - { name: small_functions, description: "Functions are small." }\n');
    writeFileSync(join(work, 'oneharness.llmlint.toml'), 'harnesses = ["claude-code"]\n');
    run(['check'], work);
  }
}

function main(argv) {
  const [key, version, ...extra] = argv;
  if (!key || !version || extra.length) refuseUsage(SCRIPT, USAGE);
  const pkg = packageOf(SCRIPT, key);
  if (!isVersion(version)) refuseUsage(SCRIPT, `${JSON.stringify(version)} is not a semver version; ${USAGE}`);
  const spec = `${pkg.name}@${version}`;
  const scratch = mkdtempSync(join(tmpdir(), 'llmlint-npm-verify-'));
  try {
    // What must be served with it: its binary for this machine, or what it runs.
    const host = pkg.library ? pkg.dependency?.npm : `${pkg.name}-${process.platform}-${process.arch}`;
    const specs = host ? [spec, `${host}@${version}`] : [spec];
    waitFor(specs, envCount('LLMLINT_NPM_VERIFY_ATTEMPTS', 60, SCRIPT), envCount('LLMLINT_NPM_VERIFY_DELAY', 10, SCRIPT));

    const cache = join(scratch, 'cache');
    if (!pkg.library) verifyCommand(pkg, version, { scratch, cache });

    const provenance = process.env.LLMLINT_NPM_VERIFY_PROVENANCE !== '0';
    const project = join(scratch, 'project');
    if (pkg.library || provenance) {
      mkdirSync(project);
      writeFileSync(join(project, 'package.json'), '{ "name": "llmlint-npm-verify", "private": true }\n');
      const local = npm(['install', '--save-dev', '--cache', cache, '--no-audit', '--no-fund', spec, ...(pkg.key === 'ui' ? ['react@19', 'react-dom@19'] : [])], { cwd: project });
      if (local.status !== 0) throw new Refusal(`npm install --save-dev failed: ${npmError(local.stderr)}`);
    }
    if (pkg.library) {
      const script = pkg.key === 'ui' ? 'draw-ui.mjs' : 'ask-sdk.mjs';
      copyFileSync(join(REPO_ROOT, 'npm', script), join(project, script));
      const asked = spawnSync(process.execPath, [script], { cwd: project, encoding: 'utf8' });
      const said = `${asked.stdout ?? ''}${asked.stderr ?? ''}`.trim();
      if (asked.status !== 0) throw new Refusal(`the installed ${pkg.name} did not answer: ${said}`);
      process.stdout.write(`${said}\n`);
    }
    if (provenance) {
      for (const name of host ? [pkg.name, host] : [pkg.name]) {
        const attested = npm(['view', `${name}@${version}`, 'dist.attestations.provenance.predicateType', '--prefer-online'], { cwd: project });
        if (attested.status !== 0 || !attested.stdout.trim()) throw new Refusal(`npm serves no provenance attestation for ${name}@${version}`);
      }
      const audit = npm(['audit', 'signatures'], { cwd: project });
      process.stdout.write(audit.stdout);
      if (audit.status !== 0) throw new Refusal(`npm audit signatures failed: ${npmError(audit.stderr || audit.stdout)}`);
    }
    const beside = { cli: ' with oneharness-cli', ui: '' }[pkg.key] ?? ` with ${PACKAGES.cli.name} and oneharness-cli`;
    process.stdout.write(`verified ${spec} from npm${beside}\n`);
  } catch (error) {
    if (error instanceof Refusal) fail(SCRIPT, `${spec}: ${error.message}`);
    throw error;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

main(process.argv.slice(2));
