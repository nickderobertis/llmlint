// What the npm packaging journeys share: a scratch npm world (an isolated
// prefix, cache and user config, and a PATH holding only Node, npm and what a
// journey adds), release archives built from fixture binaries, the stand-in
// executables packed in place of llmlint and llmlint-test, a stand-in
// oneharness-cli, and a stand-in `gh`.
//
// The stand-ins look their dependency up the way the real binaries do (their
// override variable, then PATH) and run it, and append what they saw to
// $NPM_STANDIN_LOG, so a journey can say which command reached which.

import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { deflateRawSync, gzipSync } from 'node:zlib';

import { PACKAGES, REPO_ROOT, TARGETS } from '../../npm/packages.mjs';

export { PACKAGES, REPO_ROOT, TARGETS };

// The journeys drive bash-free Node tooling but POSIX executables (stand-ins
// with a `#!` line, npm's symlinked commands); Windows is proved by the release
// workflows' verify-npm job on windows-latest.
export const SKIP = process.platform === 'win32' && 'POSIX journeys; Windows is the release verify-npm job\'s';

// The crate version and pyproject floor, read here independently of the
// tooling under test.
export function crateVersion(key) {
  const text = readFileSync(join(REPO_ROOT, PACKAGES[key].cargo), 'utf8');
  return text.slice(text.indexOf('[package]')).match(/^version\s*=\s*"([^"]+)"/m)[1];
}

export function pyprojectFloor(key) {
  const { pyproject, dependency } = PACKAGES[key];
  const text = readFileSync(join(REPO_ROOT, pyproject), 'utf8');
  return text.match(new RegExp(`"${dependency.wheel}>=([0-9.]+)"`))[1];
}

// Canonical, so expectations match the paths the launchers report: macOS's
// temporary directory is a symlink into /private.
export function tempDir(prefix) {
  return realpathSync(mkdtempSync(join(tmpdir(), prefix)));
}

export function scratch(t) {
  const dir = tempDir('llmlint-npm-');
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

// npm's own entry scripts, beside the running Node.
function npmScript(name) {
  const beside = join(dirname(process.execPath), name);
  if (existsSync(beside)) return realpathSync(beside);
  return join(dirname(process.execPath), '..', 'lib', 'node_modules', 'npm', 'bin', `${name}-cli.js`);
}

// A directory holding only node, npm and npx.
export function tools(dir) {
  const bin = join(dir, 'tools');
  mkdirSync(bin, { recursive: true });
  symlinkSync(process.execPath, join(bin, 'node'));
  symlinkSync(npmScript('npm'), join(bin, 'npm'));
  symlinkSync(npmScript('npx'), join(bin, 'npx'));
  return bin;
}

// A clean npm world in `dir` talking to `registry` with `token`: nothing of
// this process's environment but what is set here.
export function world(dir, registry, { token = registry?.token, path = [] } = {}) {
  const home = join(dir, 'home');
  mkdirSync(home, { recursive: true });
  const npmrc = join(dir, 'npmrc');
  const url = typeof registry === 'string' ? registry : registry.url;
  const lines = [`registry=${url}`];
  if (token) lines.push(`${url.replace(/^https?:/, '')}:_authToken=${token}`);
  writeFileSync(npmrc, `${lines.join('\n')}\n`);
  writeFileSync(join(dir, 'globalnpmrc'), '');
  const prefix = join(dir, 'prefix');
  const env = {
    HOME: home,
    TMPDIR: dir,
    PATH: [...path, tools(dir)].join(delimiter),
    NPM_STANDIN_LOG: join(dir, 'standin.log'),
    npm_config_userconfig: npmrc,
    npm_config_globalconfig: join(dir, 'globalnpmrc'),
    npm_config_cache: join(dir, 'cache'),
    npm_config_update_notifier: 'false',
    npm_config_fund: 'false',
    npm_config_audit: 'false',
    npm_config_fetch_retries: '0',
    npm_config_loglevel: 'warn',
    // npm runs `npx` commands through a shell; an absolute one adds nothing to PATH.
    npm_config_script_shell: '/bin/sh',
  };
  return { dir, env, prefix, bin: join(prefix, 'bin'), log: env.NPM_STANDIN_LOG };
}

// `npm install --global` of `specs` into the world's own prefix.
export function installGlobal(w, specs, extra = []) {
  return run('npm', ['install', '--global', '--prefix', w.prefix, ...extra, ...specs], { env: w.env, cwd: w.dir });
}

// Run a program; resolves with its status and output (never rejects), so the
// in-process stand-in registry keeps answering while it runs.
export function run(program, args, { env, cwd, input } = {}) {
  return new Promise((done) => {
    const child = execFile(program, args, { env, cwd, encoding: 'utf8', maxBuffer: 64 << 20 }, (error, stdout, stderr) => {
      done({ status: error ? (typeof error.code === 'number' ? error.code : null) : 0, signal: error?.signal, stdout, stderr });
    });
    if (input !== undefined) child.stdin.end(input);
    else child.stdin.end();
  });
}

// Run one of the npm scripts as `node <root>/<script>`, from this checkout or
// one checkoutAt made.
export const node = (script, args, { root = REPO_ROOT, ...options } = {}) => run(process.execPath, [join(root, script), ...args], options);

// What a release workflow's `actions/checkout` of a release tag gives the npm
// jobs: npm/ and every file it reads, with `key`'s crate at `version`.
export function checkoutAt(dir, key, version) {
  for (const rel of ['npm', 'LICENSE', 'README.md', 'Cargo.toml', 'pyproject.toml', 'llmlint-test/README.md', 'llmlint-test/Cargo.toml', 'llmlint-test/pyproject.toml']) {
    cpSync(join(REPO_ROOT, rel), join(dir, rel), { recursive: true });
  }
  const manifest = join(dir, PACKAGES[key].cargo);
  const text = readFileSync(manifest, 'utf8');
  const at = text.indexOf('[package]');
  const stamped = text.slice(0, at) + text.slice(at).replace(/^version\s*=\s*"[^"]+"/m, `version = "${version}"`);
  writeFileSync(manifest, stamped);
  return dir;
}

// The lines the stand-ins appended to the world's log.
export function calls(w) {
  if (!existsSync(w.log)) return [];
  return readFileSync(w.log, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l));
}

function tarEntry(name, bytes, mode, type = '0') {
  const header = Buffer.alloc(512);
  header.write(name, 0, 100, 'utf8');
  header.write(`${mode.toString(8).padStart(7, '0')}\0`, 100);
  header.write('0000000\0', 108);
  header.write('0000000\0', 116);
  header.write(`${bytes.length.toString(8).padStart(11, '0')}\0`, 124);
  header.write('00000000000\0', 136);
  header.write('        ', 148);
  header.write(type, 156);
  header.write('ustar\0', 257);
  header.write('00', 263);
  let sum = 0;
  for (const b of header) sum += b;
  header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
  const pad = Buffer.alloc((512 - (bytes.length % 512)) % 512);
  return Buffer.concat([header, bytes, pad]);
}

// A tar.gz of `files`. A name past ustar's 100 bytes needs `long`: 'gnu'
// writes GNU tar's ././@LongLink entry ahead of it, 'pax' a pax extended
// header with its path, each as those tars write one.
export function targz(files) {
  const entries = files.flatMap(({ name, bytes, mode = 0o644, long }) => {
    if (long === 'gnu') return [tarEntry('././@LongLink', Buffer.from(`${name}\0`), 0o644, 'L'), tarEntry(name, bytes, mode)];
    if (long === 'pax') {
      const record = (n) => `${n} path=${name}\n`;
      let length = record(0).length;
      while (record(length).length !== length) length = record(length).length;
      return [tarEntry('PaxHeaders/entry', Buffer.from(record(length)), 0o644, 'x'), tarEntry(name, bytes, mode)];
    }
    return [tarEntry(name, bytes, mode)];
  });
  return gzipSync(Buffer.concat([...entries, Buffer.alloc(1024)]));
}

const CRC = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

// A zip as a Windows release archive: stored entries, or deflated ones (method
// 8) with `deflate`, as the release job's archiver writes them.
export function zip(files, { deflate = false } = {}) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, bytes } of files) {
    const n = Buffer.from(name);
    const data = deflate ? deflateRawSync(bytes) : bytes;
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(deflate ? 8 : 0, 8);
    local.writeUInt32LE(crc32(bytes), 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(bytes.length, 22);
    local.writeUInt16LE(n.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(deflate ? 8 : 0, 10);
    central.writeUInt32LE(crc32(bytes), 16);
    central.writeUInt32LE(data.length, 20);
    central.writeUInt32LE(bytes.length, 24);
    central.writeUInt16LE(n.length, 28);
    central.writeUInt32LE(offset, 42);
    locals.push(local, n, data);
    centrals.push(central, n);
    offset += 30 + n.length + data.length;
  }
  const directory = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, directory, end]);
}

// Write the checksum of release archive `name` (holding `bytes`) into `dir` as
// a release uploads it: the archive's extension replaced by `.sha256`
// (llmlint-v1.2.3-<target>.sha256), never appended to it. Spelled here, apart
// from npm/packages.mjs, so a wrong name there fails these journeys.
export function writeChecksum(dir, name, bytes) {
  const stem = name.replace(/\.(tar\.gz|zip)$/, '');
  if (stem === name) throw new Error(`${name} is not a release archive name`);
  const file = join(dir, `${stem}.sha256`);
  writeFileSync(file, `${createHash('sha256').update(bytes).digest('hex')}  ${name}\n`);
  return file;
}

// The four release archives of `key` at `version` in `dir`, each beside its
// checksum, holding `binaries[target]` as the release's binary plus the
// companions the real archives carry; the Windows zip is deflated, as 7-Zip
// writes it in the release job.
export function releaseArchives(dir, key, version, binaries) {
  mkdirSync(dir, { recursive: true });
  const { bin } = PACKAGES[key];
  for (const [target, { exe }] of Object.entries(TARGETS)) {
    const files = [
      { name: `${bin}${exe}`, bytes: Buffer.from(binaries[target]), mode: 0o755 },
      { name: 'README.md', bytes: Buffer.from('# readme\n') },
      { name: 'LICENSE', bytes: Buffer.from('MIT\n') },
    ];
    const name = `${bin}-v${version}-${target}.${exe ? 'zip' : 'tar.gz'}`;
    const bytes = exe ? zip(files, { deflate: true }) : targz(files);
    writeFileSync(join(dir, name), bytes);
    writeChecksum(dir, name, bytes);
  }
  return dir;
}

// The host's release target among the four, or null.
export function hostTarget() {
  return Object.keys(TARGETS).find((t) => TARGETS[t].os === process.platform && TARGETS[t].cpu === process.arch) ?? null;
}

// A Node program standing in for a release binary. `--version` prints
// `<name> <version>`; `exit N` exits N; `signal S` kills itself with signal S;
// `echo` copies stdin to stdout; anything
// else records what it saw and runs its dependency (`dep`, found through
// `env`, then PATH) with `depArgs`, exiting with its status. It fails on a
// command named in $NPM_STANDIN_FAIL.
export function standIn({ name, version, dep, env, depArgs, record = [] }) {
  return `#!/usr/bin/env node
'use strict';
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const args = process.argv.slice(2);
if (args[0] === '--version') { process.stdout.write(${JSON.stringify(`${name} ${version}`)} + '\\n'); process.exit(0); }
if (args[0] === 'signal') { process.kill(process.pid, args[1]); setTimeout(() => process.exit(99), 5000); return; }
if (args[0] === 'echo') { process.stdout.write(fs.readFileSync(0)); process.stderr.write('echo on stderr\\n'); process.exit(0); }
const watched = ${JSON.stringify([env, ...record])};
const seen = {};
for (const key of watched) seen[key] = process.env[key] === undefined ? null : process.env[key];
fs.appendFileSync(process.env.NPM_STANDIN_LOG, JSON.stringify({ program: ${JSON.stringify(name)}, args, env: seen, path: process.env.PATH }) + '\\n');
if (args[0] === 'exit') process.exit(Number(args[1]));
if (process.env.NPM_STANDIN_FAIL && process.env.NPM_STANDIN_FAIL === args[0]) { process.stderr.write(${JSON.stringify(name)} + ': failed on purpose\\n'); process.exit(4); }
function locate() {
  if (process.env[${JSON.stringify(env)}]) return process.env[${JSON.stringify(env)}];
  for (const dir of (process.env.PATH || '').split(path.delimiter)) {
    const file = path.join(dir, ${JSON.stringify(dep)});
    try { fs.accessSync(file, fs.constants.X_OK); if (fs.statSync(file).isFile()) return file; } catch {}
  }
  return null;
}
const found = locate();
if (!found) { process.stderr.write(${JSON.stringify(`${name}: ${dep} not found`)} + '\\n'); process.exit(3); }
const result = spawnSync(found, ${JSON.stringify(depArgs)}, { stdio: 'inherit' });
process.exit(result.status === null ? 1 : result.status);
`;
}

export function llmlintStandIn(version) {
  return standIn({ name: 'llmlint', version, dep: 'oneharness', env: 'LLMLINT_ONEHARNESS_BIN', depArgs: ['--version'] });
}

export function llmlintTestStandIn(version) {
  return standIn({
    name: 'llmlint-test', version, dep: 'llmlint', env: 'LLMLINT_TEST_LLMLINT__BIN', depArgs: ['doctor'],
    record: ['LLMLINT_TEST_JUDGE__ONEHARNESS_BIN'],
  });
}

// Binaries for every target: the host's is `host`, each other one a
// distinguishable placeholder.
export function binariesWith(host, key) {
  return Object.fromEntries(Object.keys(TARGETS).map((t) => [t, t === hostTarget() ? host : `${key} placeholder binary for ${t}\n`]));
}

// A packed stand-in oneharness-cli at `version`: its `oneharness` command
// records its call and prints its version.
export async function oneharnessCli(dir, version, env) {
  const pkg = join(dir, `oneharness-cli-${version}`);
  mkdirSync(join(pkg, 'bin'), { recursive: true });
  writeFileSync(join(pkg, 'package.json'), JSON.stringify({
    name: 'oneharness-cli', version, bin: { oneharness: 'bin/oneharness.js' }, files: ['bin/oneharness.js'],
  }));
  writeFileSync(join(pkg, 'bin/oneharness.js'), `#!/usr/bin/env node
'use strict';
require('node:fs').appendFileSync(process.env.NPM_STANDIN_LOG, JSON.stringify({ program: 'oneharness', version: ${JSON.stringify(version)}, args: process.argv.slice(2), file: __filename }) + '\\n');
process.stdout.write('oneharness ${version}\\n');
`);
  chmodSync(join(pkg, 'bin/oneharness.js'), 0o755);
  const packed = await run('npm', ['pack', pkg, '--pack-destination', dir, '--json'], { env });
  if (packed.status !== 0) throw new Error(`npm pack oneharness-cli: ${packed.stderr}`);
  return readFileSync(join(dir, JSON.parse(packed.stdout)[0].filename));
}

// A stand-in `gh` in its own directory: `release list` prints the releases in
// $GH_RELEASES; `workflow run` appends its arguments to $GH_DISPATCHES. Either
// fails, as gh does on an API error, when $GH_FAIL names its first word.
export function ghStandIn(dir) {
  const bin = join(dir, 'gh-bin');
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, 'gh'), `#!/usr/bin/env node
'use strict';
const fs = require('node:fs');
const args = process.argv.slice(2);
if (process.env.GH_FAIL === args[0]) { process.stderr.write('HTTP 502: Bad Gateway (gh stand-in)\\n'); process.exit(1); }
if (args[0] === 'release' && args[1] === 'list') { process.stdout.write(fs.readFileSync(process.env.GH_RELEASES, 'utf8')); process.exit(0); }
if (args[0] === 'workflow' && args[1] === 'run') { fs.appendFileSync(process.env.GH_DISPATCHES, JSON.stringify(args.slice(2)) + '\\n'); process.exit(0); }
process.stderr.write('gh stand-in: unexpected ' + args.join(' ') + '\\n');
process.exit(1);
`);
  chmodSync(join(bin, 'gh'), 0o755);
  return bin;
}

// Build `key`'s packages from `archives` into a fresh directory under `dir`,
// with the build.mjs of `root`; returns the directory and the tarballs build.mjs printed.
export async function build(key, archives, dir, env, root = REPO_ROOT) {
  const out = join(dir, `dist-${key}`);
  const built = await node('npm/build.mjs', [key, '--archives', archives, '--out', out], { env, root });
  if (built.status !== 0) throw new Error(`npm/build.mjs ${key}: ${built.stderr}`);
  return { out, tarballs: built.stdout.trim().split('\n') };
}
