#!/usr/bin/env node
// Build and pack one package's npm packages from its release archives:
//
//   node npm/build.mjs <cli|test> --archives <dir> --out <dir>
//
// <dir> holds the four release archives the release workflow attached to the
// GitHub release (`<bin>-v<version>-<target>.tar.gz`, `.zip` for Windows), each
// beside its `<bin>-v<version>-<target>.sha256` (packages.mjs's releaseAssets).
// For each target this checks the archive against its
// checksum, takes the binary out of it, and stages a platform package
// (`@llmlint/cli-linux-x64`, …) holding it at bin/<bin>[.exe] with `os`/`cpu`
// naming that target; then it stages the launcher from its template (npm/cli,
// npm/test) with npm/launch.js, its version, its four platform packages at
// exactly that version, and its dependency at the floor pyproject.toml gives
// the matching wheel. Every package's version is the crate's Cargo.toml
// version. Each is packed with `npm pack` into --out, and the tarballs' paths
// are printed, platform packages first. Nothing here publishes (publish.mjs).
//
//   node npm/build.mjs <sdk|test-sdk> --out <dir>
//
// packs @llmlint/sdk or @llmlint/test-sdk from what its own project's `build` wrote
// (its `dist`): its package.json with the version stamped, the exports it publishes,
// and the package of the command it runs at exactly that version.
//
//   node npm/build.mjs ui --out <dir>
//
// packs @llmlint/ui the same way from llmlint-ui/packages/ui (the ui project's `build`).
// It runs no command, so it needs no package of llmlint's.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gunzipSync, inflateRawSync } from 'node:zlib';

import {
  REPO_ROOT, Refusal, TARGETS, cargoVersion, dependencyFloor, exportedFiles, fail, packageManifest, packageOf, platformName, refuseUsage, releaseAssets, untar,
} from './packages.mjs';

const SCRIPT = 'npm-build';
const USAGE = 'usage: node npm/build.mjs <cli|test> --archives <dir> --out <dir>, or node npm/build.mjs <sdk|test-sdk|ui> --out <dir>';

// Every file of a zip archive (stored or deflated entries), by name. Every
// offset and length the archive states is held inside the archive before it is
// read, and each entry must come out at the size its directory records.
function unzip(buffer) {
  const within = (start, length, what) => {
    if (start < 0 || length < 0 || start + length > buffer.length) throw new Refusal(`its ${what} runs past the end of the archive`);
  };
  let end = buffer.length - 22;
  while (end >= 0 && buffer.readUInt32LE(end) !== 0x06054b50) end -= 1;
  if (end < 0) throw new Refusal('it is not a zip archive (no end of central directory)');
  const count = buffer.readUInt16LE(end + 10);
  let offset = buffer.readUInt32LE(end + 16);
  const files = new Map();
  for (let i = 0; i < count; i += 1) {
    within(offset, 46, 'central directory');
    if (buffer.readUInt32LE(offset) !== 0x02014b50) throw new Refusal('its central directory is damaged');
    const method = buffer.readUInt16LE(offset + 10);
    const compressed = buffer.readUInt32LE(offset + 20);
    const size = buffer.readUInt32LE(offset + 24);
    const nameLength = buffer.readUInt16LE(offset + 28);
    const extraLength = buffer.readUInt16LE(offset + 30);
    const commentLength = buffer.readUInt16LE(offset + 32);
    const local = buffer.readUInt32LE(offset + 42);
    within(offset + 46, nameLength + extraLength + commentLength, 'central directory');
    const name = buffer.subarray(offset + 46, offset + 46 + nameLength).toString('utf8');
    within(local, 30, `local header for ${name}`);
    if (buffer.readUInt32LE(local) !== 0x04034b50) throw new Refusal(`its local header for ${name} is damaged`);
    const start = local + 30 + buffer.readUInt16LE(local + 26) + buffer.readUInt16LE(local + 28);
    within(start, compressed, `entry ${name}`);
    const data = buffer.subarray(start, start + compressed);
    if (!name.endsWith('/')) {
      if (files.has(name)) throw new Refusal(`it holds ${name} twice`);
      let bytes;
      if (method === 0) bytes = Buffer.from(data);
      else if (method === 8) bytes = inflateRawSync(data);
      else throw new Refusal(`its entry ${name} uses compression method ${method}, which is neither stored nor deflate`);
      if (bytes.length !== size) throw new Refusal(`its entry ${name} holds ${bytes.length} bytes, but its directory says ${size}`);
      files.set(name, { bytes, mode: 0 });
    }
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return files;
}

// The binary in one release archive, checked against its checksum asset.
function binaryFrom(dir, { archive: base, checksum }, file) {
  const archive = join(dir, base);
  if (!existsSync(archive)) throw new Refusal(`${archive} is missing; download every release archive into ${dir}`);
  const bytes = readFileSync(archive);
  const sumFile = join(dir, checksum);
  if (!existsSync(sumFile)) throw new Refusal(`${sumFile} is missing; download the release's .sha256 assets beside its archives`);
  const expected = readFileSync(sumFile, 'utf8').trim().split(/\s+/)[0].toLowerCase();
  const actual = createHash('sha256').update(bytes).digest('hex');
  if (expected !== actual) throw new Refusal(`${archive} has sha256 ${actual}, but ${checksum} says ${expected}; download it again`);
  let files;
  try {
    files = base.endsWith('.zip') ? unzip(bytes) : untar(gunzipSync(bytes));
  } catch (error) {
    throw new Refusal(`cannot read ${archive}: ${error.message}`);
  }
  const named = [...files.keys()].filter((name) => name.split('/').pop() === file);
  if (named.length !== 1) throw new Refusal(`${archive} holds ${named.length} files named ${file}, not one`);
  return files.get(named[0]).bytes;
}

function writeJson(path, value) {
  writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
}

function stagePlatform(pkg, target, version, bytes, stage) {
  const { os, cpu, exe } = TARGETS[target];
  const name = platformName(pkg, target);
  const dir = join(stage, name.replace('/', '+'));
  const binary = `bin/${pkg.bin}${exe}`;
  mkdirSync(join(dir, 'bin'), { recursive: true });
  writeFileSync(join(dir, binary), bytes);
  if (!exe) chmodSync(join(dir, binary), 0o755);
  cpSync(join(REPO_ROOT, 'LICENSE'), join(dir, 'LICENSE'));
  writeFileSync(
    join(dir, 'README.md'),
    `# ${name}\n\nThe prebuilt \`${pkg.bin}\` binary for ${os} ${cpu} (\`${target}\`). ` +
      `It is a platform dependency of [\`${pkg.name}\`](https://www.npmjs.com/package/${pkg.name}); install that instead.\n`,
  );
  writeJson(join(dir, 'package.json'), {
    name,
    version,
    description: `The prebuilt ${pkg.bin} binary for ${os} ${cpu}; install ${pkg.name} instead.`,
    homepage: 'https://github.com/nickderobertis/llmlint',
    repository: { type: 'git', url: 'git+https://github.com/nickderobertis/llmlint.git' },
    license: 'MIT',
    // npm installs a package only where both match, so a launcher's four
    // optional dependencies install exactly the host's one.
    os: [os],
    cpu: [cpu],
    files: [binary],
  });
  return dir;
}

function stageLauncher(pkg, version, floor, stage) {
  const template = join(REPO_ROOT, pkg.template);
  const dir = join(stage, pkg.name.replace('/', '+'));
  cpSync(template, dir, { recursive: true });
  mkdirSync(join(dir, 'lib'), { recursive: true });
  cpSync(join(REPO_ROOT, 'npm/launch.js'), join(dir, 'lib/launch.js'));
  cpSync(join(REPO_ROOT, 'LICENSE'), join(dir, 'LICENSE'));
  cpSync(join(REPO_ROOT, pkg.cargo.replace(/Cargo\.toml$/, 'README.md')), join(dir, 'README.md'));
  const manifest = packageManifest(readFileSync(join(dir, 'package.json'), 'utf8'), `${pkg.template}/package.json`);
  const platforms = Object.keys(TARGETS).map((target) => platformName(pkg, target)).sort();
  const declared = Object.keys(manifest.optionalDependencies ?? {}).sort();
  if (manifest.name !== pkg.name || JSON.stringify(declared) !== JSON.stringify(platforms)) {
    throw new Refusal(`${pkg.template}/package.json must be ${pkg.name} with optionalDependencies ${platforms.join(', ')}`);
  }
  if (Object.keys(manifest.dependencies ?? {}).join() !== pkg.dependency.npm) {
    throw new Refusal(`${pkg.template}/package.json must depend on exactly ${pkg.dependency.npm}`);
  }
  manifest.version = version;
  manifest.dependencies[pkg.dependency.npm] = `>=${floor}`;
  for (const name of declared) manifest.optionalDependencies[name] = version;
  writeJson(join(dir, 'package.json'), manifest);
  return dir;
}

function stageLibrary(pkg, version, stage) {
  const source = join(REPO_ROOT, pkg.template);
  const dir = join(stage, pkg.name.replace('/', '+'));
  const { private: _, devDependencies: __, publishConfig, ...manifest } = packageManifest(readFileSync(join(source, 'package.json'), 'utf8'), `${pkg.template}/package.json`);
  // One whose built files are its exports as they stand publishes those.
  const exports = publishConfig?.exports ?? (pkg.dependency ? undefined : manifest.exports);
  const missing = exportedFiles(exports).find((file) => !existsSync(join(source, file)));
  if (manifest.name !== pkg.name || !exports) throw new Refusal(`${pkg.template}/package.json must be ${pkg.name} with the exports it publishes in publishConfig`);
  if (missing) throw new Refusal(`${pkg.template}/${missing} is missing; build it first (bash scripts/nx run ${pkg.project}:build)`);
  mkdirSync(dir, { recursive: true });
  for (const file of ['dist', 'README.md']) cpSync(join(source, file), join(dir, file), { recursive: true });
  cpSync(join(REPO_ROOT, 'LICENSE'), join(dir, 'LICENSE'));
  const runs = pkg.dependency ? { optionalDependencies: { [pkg.dependency.npm]: version } } : {};
  writeJson(join(dir, 'package.json'), { ...manifest, version, exports, ...runs });
  return dir;
}

function pack(dir, out) {
  let said;
  try {
    said = execFileSync('npm', ['pack', dir, '--pack-destination', out, '--json'], {
      encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
    });
  } catch (error) {
    throw new Refusal(`npm pack ${dir} failed: ${String(error.stderr || error.message).trim()}`);
  }
  let packed;
  try {
    packed = JSON.parse(said);
  } catch {
    throw new Refusal(`npm pack ${dir} answered something that is not JSON: ${JSON.stringify(said.slice(0, 200))}`);
  }
  const filename = Array.isArray(packed) && packed.length === 1 ? packed[0]?.filename : undefined;
  if (typeof filename !== 'string' || !/^[\w.@+-]+\.tgz$/.test(filename) || !existsSync(join(out, filename))) {
    throw new Refusal(`npm pack ${dir} did not report the one tarball it wrote into ${out}: ${JSON.stringify(packed).slice(0, 200)}`);
  }
  return join(out, filename);
}

function main(argv) {
  const [key, ...rest] = argv;
  const args = {};
  for (let i = 0; i < rest.length; i += 2) {
    if (!['--archives', '--out'].includes(rest[i]) || rest[i + 1] === undefined) refuseUsage(SCRIPT, `unexpected argument '${rest[i]}'; ${USAGE}`);
    args[rest[i].slice(2)] = rest[i + 1];
  }
  if (!key) refuseUsage(SCRIPT, USAGE);
  const pkg = packageOf(SCRIPT, key);
  if (!args.out || !args.archives !== Boolean(pkg.library)) refuseUsage(SCRIPT, USAGE);
  const out = resolve(args.out);
  try {
    const version = cargoVersion(pkg);
    mkdirSync(out, { recursive: true });
    const stale = readdirSync(out).filter((f) => f.endsWith('.tgz'));
    if (stale.length) throw new Refusal(`${out} already holds ${stale.join(', ')}; build into an empty directory`);
    const stage = join(out, '.stage');
    rmSync(stage, { recursive: true, force: true });
    const dirs = [];
    if (pkg.library) {
      dirs.push(stageLibrary(pkg, version, stage));
    } else {
      const floor = dependencyFloor(pkg);
      for (const [target, { exe }] of Object.entries(TARGETS)) {
        const bytes = binaryFrom(resolve(args.archives), releaseAssets(pkg, version, target), `${pkg.bin}${exe}`);
        dirs.push(stagePlatform(pkg, target, version, bytes, stage));
      }
      dirs.push(stageLauncher(pkg, version, floor, stage));
    }
    const tarballs = dirs.map((dir) => pack(dir, out));
    rmSync(stage, { recursive: true, force: true });
    process.stdout.write(`${tarballs.join('\n')}\n`);
  } catch (error) {
    if (error instanceof Refusal) fail(SCRIPT, error.message);
    throw error;
  }
}

main(process.argv.slice(2));
