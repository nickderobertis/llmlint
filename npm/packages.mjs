// The facts every npm script here shares: the packages this repository publishes
// to npm, the four release targets each command ships a platform package for, and
// the readers for the manifests they are stamped from. build.mjs,
// publish.mjs, verify.mjs and pending.mjs import this module, so every
// package is built, published and verified by one set of rules.
//
// Nothing here is a second source of a version or a dependency floor: the
// version is each crate's Cargo.toml [package] version (release-plz drives it),
// and each launcher's dependency floor is the one its pyproject.toml gives the
// matching wheel, which the crates' own tests hold to oneharness::MIN_VERSION
// and MIN_LLMLINT.

import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

// Rust target triple (release.yml's and release-llmlint-test.yml's archives) ->
// the npm `os`/`cpu` pair its platform package is installed on. The launcher's
// PLATFORMS map (npm/launch.js) is keyed by the same pairs.
export const TARGETS = {
  'x86_64-unknown-linux-gnu': { os: 'linux', cpu: 'x64', exe: '' },
  'aarch64-unknown-linux-gnu': { os: 'linux', cpu: 'arm64', exe: '' },
  'aarch64-apple-darwin': { os: 'darwin', cpu: 'arm64', exe: '' },
  'x86_64-pc-windows-msvc': { os: 'win32', cpu: 'x64', exe: '.exe' },
};

// The two assets a release uploads for one target: the archive (`.zip` where
// the binary is a Windows `.exe`, else `.tar.gz`) and its checksum, named by
// replacing the archive's extension with `.sha256` rather than appending it.
// That is the name upload-rust-binary-action (`checksum: sha256`),
// scripts/release-packages.sh and llmlint-test/release/package.sh write and
// scripts/install.sh reads; tests/npm-packaging/build.test.mjs fails when they
// and this part ways.
export function releaseAssets(pkg, version, target) {
  const stem = `${pkg.bin}-v${version}-${target}`;
  return { archive: `${stem}.${TARGETS[target].exe ? 'zip' : 'tar.gz'}`, checksum: `${stem}.sha256` };
}

// The packages. `dependency` is the llmlint package one runs, by its npm name, and for a
// launcher the wheel whose floor in `pyproject` it takes.
export const PACKAGES = {
  cli: {
    name: '@llmlint/cli',
    bin: 'llmlint',
    template: 'npm/cli',
    cargo: 'Cargo.toml',
    pyproject: 'pyproject.toml',
    dependency: { npm: 'oneharness-cli', wheel: 'oneharness-cli' },
    tagPrefix: 'v',
  },
  test: {
    name: '@llmlint/test',
    bin: 'llmlint-test',
    template: 'npm/test',
    cargo: 'llmlint-test/Cargo.toml',
    pyproject: 'llmlint-test/pyproject.toml',
    dependency: { npm: '@llmlint/cli', wheel: 'llmlint-cli' },
    tagPrefix: 'llmlint-test-v',
    // The first release whose tag's npm/build.mjs reads the checksum names its
    // release uploads (releaseAssets). An earlier tag's npm build is bound to
    // fail, so pending.mjs never dispatches one.
    firstNpmRelease: '0.1.3',
  },
  sdk: {
    name: '@llmlint/sdk',
    template: 'sdks/typescript',
    cargo: 'Cargo.toml',
    dependency: { npm: '@llmlint/cli' },
    tagPrefix: 'v',
    // One tarball of what its own build wrote, with no binary: it runs the
    // command of its dependency, which it needs at exactly its own version.
    library: true,
    // The project whose `build` writes it, and what asks it once it is installed.
    project: 'sdk-typescript',
    asks: 'npm/ask-sdk.mjs',
  },
  'test-sdk': {
    name: '@llmlint/test-sdk',
    template: 'llmlint-test/sdks/typescript',
    cargo: 'llmlint-test/Cargo.toml',
    dependency: { npm: '@llmlint/test' },
    tagPrefix: 'llmlint-test-v',
    library: true,
    project: 'llmlint-test-sdk-typescript',
    asks: 'npm/ask-test-sdk.mjs',
  },
  ui: {
    name: '@llmlint/ui',
    template: 'llmlint-ui/packages/ui',
    cargo: 'Cargo.toml',
    tagPrefix: 'v',
    // Components alone: they run no command, and what they need of npm is in their own
    // manifest.
    library: true,
    project: 'ui',
    asks: 'npm/draw-ui.mjs',
  },
};

export class Refusal extends Error {}

// Every file a manifest's `exports` give a consumer, as paths in the package: none
// where it has no `exports`.
export function exportedFiles(exports) {
  if (exports === undefined) return [];
  if (typeof exports === 'string') return [exports.replace(/^\.\//, '')];
  if (exports === null || typeof exports !== 'object') throw new Refusal(`package.json exports ${JSON.stringify(exports)}, which is no file`);
  return Object.values(exports).flatMap(exportedFiles);
}

// Every script here answers with one of three exit statuses, and says why on
// one stderr line, `<script>: <what is wrong and the next action>`:
//
//   0  it did its work (or found nothing to do);
//   1  the work failed: an archive, a registry, npm, gh or a command it drove;
//   2  its invocation was refused before any work: arguments, a package key,
//      or an LLMLINT_NPM_* environment value.
export const FAILED = 1;
export const USAGE_REFUSED = 2;

export function fail(script, message, status = FAILED) {
  process.stderr.write(`${script}: ${message}\n`);
  process.exit(status);
}

export const refuseUsage = (script, message) => fail(script, message, USAGE_REFUSED);

export function packageOf(script, key) {
  if (!Object.hasOwn(PACKAGES, key ?? '')) {
    refuseUsage(script, `unknown package '${key}'; pass one of: ${Object.keys(PACKAGES).join(', ')}`);
  }
  return { key, ...PACKAGES[key] };
}

export function platformName(pkg, target) {
  const { os, cpu } = TARGETS[target];
  return `${pkg.name}-${os}-${cpu}`;
}

// The lines of one TOML table, from its header to the next header.
function table(text, header, origin) {
  const start = text.split('\n').findIndex((line) => line.trim() === `[${header}]`);
  if (start === -1) throw new Refusal(`${origin} has no [${header}] table`);
  const lines = [];
  for (const line of text.split('\n').slice(start + 1)) {
    if (/^\s*\[/.test(line)) break;
    lines.push(line);
  }
  return lines.join('\n');
}

// semver.org's own grammar (its recommended expression): no empty or
// leading-zero numeric prerelease identifier, no empty build identifier.
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;
// A release with no prerelease or build part: what a release tag names.
const RELEASE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

// The crate's [package] version: the version every npm package of it carries.
export function cargoVersion(pkg, root = REPO_ROOT) {
  const text = readFileSync(join(root, pkg.cargo), 'utf8');
  const match = table(text, 'package', pkg.cargo).match(/^\s*version\s*=\s*"([^"]+)"\s*$/m);
  if (!match) throw new Refusal(`${pkg.cargo} [package] carries no literal version`);
  if (!SEMVER.test(match[1])) throw new Refusal(`${pkg.cargo} [package] version ${JSON.stringify(match[1])} is not semver`);
  return match[1];
}

// The `>=X.Y.Z` floor pyproject.toml's [project] dependencies give the wheel
// the launcher's npm dependency stands for. Anything but one plain floor is
// refused: npm would read another specifier differently from pip.
export function dependencyFloor(pkg, root = REPO_ROOT) {
  const text = readFileSync(join(root, pkg.pyproject), 'utf8');
  const project = table(text, 'project', pkg.pyproject);
  const array = project.match(/^\s*dependencies\s*=\s*\[([^\]]*)\]/m);
  if (!array) throw new Refusal(`${pkg.pyproject} [project] has no dependencies array`);
  const entries = [...array[1].matchAll(/"([^"]*)"/g)].map((m) => m[1].replace(/\s+/g, ''));
  const wheel = pkg.dependency.wheel;
  const named = entries.filter((e) => e.split(/[<>=!~;[]/)[0] === wheel);
  if (named.length !== 1) throw new Refusal(`${pkg.pyproject} names ${wheel} ${named.length} times in [project] dependencies, not once`);
  // pip reads 01.2.3 as 1.2.3 but npm refuses it, so the floor must be a
  // release npm accepts as written.
  const floor = named[0].slice(wheel.length).match(/^>=(.*)$/);
  if (!floor || !RELEASE.test(floor[1])) throw new Refusal(`${pkg.pyproject} gives ${wheel} ${JSON.stringify(named[0].slice(wheel.length))}, not one >=X.Y.Z floor`);
  return floor[1];
}

// The [major, minor, patch] of a plain release version, else null. Release
// tags carry only these, so ordering them needs nothing of npm's prerelease
// precedence; whether a published version satisfies a range is asked of npm
// itself (servedVersions with a range). BigInt, because a tag's component
// past 2^53 would round as a Number and tie with its neighbour.
export function releaseCore(version) {
  const m = RELEASE.exec(version);
  return m && [BigInt(m[1]), BigInt(m[2]), BigInt(m[3])];
}

export function compareReleases(a, b) {
  const x = releaseCore(a);
  const y = releaseCore(b);
  for (let i = 0; i < 3; i += 1) {
    if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  }
  return 0;
}

export const isVersion = (v) => SEMVER.test(v);

// A tar header's numeric field: octal digits (space or NUL padded), whole, and
// small enough to address the archive.
function octal(text, what) {
  const digits = text.trim();
  if (!/^[0-7]*$/.test(digits)) throw new Refusal(`a tar entry's ${what} field ${JSON.stringify(text)} is not octal`);
  const value = digits ? Number.parseInt(digits, 8) : 0;
  if (!Number.isSafeInteger(value)) throw new Refusal(`a tar entry's ${what} ${digits} is too large`);
  return value;
}

// Every regular file of a tar stream (ustar, with pax and GNU long-name
// entries), by name without a leading `./`.
export function untar(buffer) {
  const files = new Map();
  let longName;
  let paxName;
  for (let offset = 0; offset + 512 <= buffer.length; ) {
    const header = buffer.subarray(offset, offset + 512);
    if (header.every((b) => b === 0)) break;
    const field = (start, length) => header.subarray(start, start + length).toString('utf8').replace(/\0.*$/s, '');
    // The header's own checksum: the byte sum with the checksum field read as
    // spaces. A header failing it is not one to trust a name or size from.
    let sum = 8 * 0x20;
    for (let i = 0; i < 512; i += 1) if (i < 148 || i >= 156) sum += header[i];
    if (octal(field(148, 8), 'checksum') !== sum) throw new Refusal(`a tar header at byte ${offset} fails its checksum`);
    const size = octal(field(124, 12), 'size');
    const type = field(156, 1) || '0';
    const body = buffer.subarray(offset + 512, offset + 512 + size);
    if (body.length !== size) throw new Refusal('a tar entry runs past the end of the archive');
    const prefix = field(345, 155);
    let name = longName ?? paxName ?? (prefix ? `${prefix}/${field(0, 100)}` : field(0, 100));
    if (type === 'L') {
      longName = body.toString('utf8').replace(/\0.*$/s, '');
    } else if (type === 'x') {
      const path = body.toString('utf8').match(/\d+ path=([^\n]*)\n/);
      paxName = path ? path[1] : undefined;
    } else {
      if (type === '0' || type === '7') {
        name = name.replace(/^\.\//, '');
        if (files.has(name)) throw new Refusal(`it holds ${name} twice`);
        files.set(name, { bytes: Buffer.from(body), mode: octal(field(100, 8), 'mode') });
      }
      longName = undefined;
      paxName = undefined;
    }
    offset += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

// The manifest an `npm pack` tarball carries at package/package.json, and
// every file it holds.
export function tarballContents(tgz) {
  const files = untar(gunzipSync(tgz));
  const entry = files.get('package/package.json');
  if (!entry) throw new Refusal('it holds no package/package.json');
  return { manifest: packageManifest(entry.bytes.toString('utf8'), 'its package/package.json'), files };
}

export const tarballManifest = (tgz) => tarballContents(tgz).manifest;

// A package.json's text, held to what every reader here relies on: an object
// with a string name and version, and object-valued dependency maps.
export function packageManifest(text, origin) {
  let manifest;
  try {
    manifest = JSON.parse(text);
  } catch (error) {
    throw new Refusal(`${origin} is not JSON: ${error.message}`);
  }
  const isMap = (v) => v === undefined
    || (v !== null && typeof v === 'object' && !Array.isArray(v) && Object.values(v).every((r) => typeof r === 'string'));
  if (manifest === null || typeof manifest !== 'object' || Array.isArray(manifest)
    || typeof manifest.name !== 'string' || typeof manifest.version !== 'string'
    || !isMap(manifest.dependencies) || !isMap(manifest.optionalDependencies)) {
    throw new Refusal(`${origin} is not a package manifest (an object with a string name and version, and string dependency ranges)`);
  }
  return manifest;
}

// One argument of a command line cmd.exe parses (Windows runs a `.cmd` shim,
// npm's own or an installed package's, only through a shell): double-quoted,
// which keeps spaces, &, |, <, > and ^ literal. Inside double quotes cmd.exe
// still expands %NAME% and a `"` ends the quote, and neither has a reliable
// escape, so an argument holding either, or a line break, is refused rather
// than passed on changed.
export function cmdArg(arg) {
  if (/[%"\r\n]/.test(arg)) {
    throw new Refusal(`cannot pass ${JSON.stringify(arg)} through cmd.exe, which would expand or split it: it holds %, " or a line break`);
  }
  return `"${arg}"`;
}

// Run the npm CLI on PATH. On Windows npm is a `.cmd` shim, which Node runs
// only through a shell, so every argument (a package spec, a flag or a path)
// goes through cmdArg.
export function npm(args, options = {}) {
  const windows = process.platform === 'win32';
  const result = spawnSync(windows ? 'npm.cmd' : 'npm', windows ? args.map(cmdArg) : args, {
    encoding: 'utf8',
    shell: windows,
    maxBuffer: 64 << 20,
    ...options,
  });
  return {
    status: result.error ? null : result.status,
    stdout: result.stdout ?? '',
    stderr: result.error ? result.error.message : (result.stderr ?? ''),
  };
}

// Whether npm serves `spec` (a name, or name@version): true, false on a 404,
// and a Refusal on anything else (authentication, network, the registry
// failing), which is never read as "not published".
export function served(spec) {
  return servedVersions(spec).length > 0;
}

// The versions npm serves for `spec` (a name@version, or name@range resolved by
// npm's own semver, which never lets a prerelease satisfy a plain range): [] on
// a 404, and a Refusal on anything else or on an answer that is not versions.
export function servedVersions(spec) {
  const result = npm(['view', spec, 'version', '--json', '--prefer-online']);
  if (result.status !== 0) {
    if (/\bE404\b/.test(result.stderr)) return [];
    throw new Refusal(`cannot ask npm for ${spec}: ${npmError(result.stderr)}`);
  }
  if (result.stdout.trim() === '') return [];
  let parsed;
  try {
    parsed = JSON.parse(result.stdout);
  } catch {
    throw new Refusal(`npm answered ${spec} with something that is not JSON: ${JSON.stringify(result.stdout.slice(0, 200))}`);
  }
  const versions = Array.isArray(parsed) ? parsed : [parsed];
  if (!versions.every((v) => typeof v === 'string' && isVersion(v))) {
    throw new Refusal(`npm answered ${spec} with ${JSON.stringify(parsed).slice(0, 200)}, not versions`);
  }
  return versions;
}

// npm's own account of a failure: its first error lines (the code and the
// request), without the log-file and proxy advice it appends.
export function npmError(text) {
  const lines = text.split('\n')
    .map((l) => l.replace(/^npm (error|ERR!)\s*/, '').trim())
    .filter((l) => l && !/^[{}]$/.test(l) && !/complete log of this run|proxy|npm help config/.test(l));
  return lines.slice(0, 2).join(' | ') || 'no output';
}

export const sleep = (seconds) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, seconds * 1000);

// A whole number from the environment, at most MAX_COUNT, else `fallback`: it
// bounds a wait, so an unbounded one is refused rather than read as forever.
export const MAX_COUNT = 10000;
export function envCount(name, fallback, script) {
  const raw = process.env[name];
  if (raw === undefined || raw === '') return fallback;
  const value = /^\d{1,5}$/.test(raw) ? Number(raw) : NaN;
  if (!(value <= MAX_COUNT)) refuseUsage(script, `${name}=${JSON.stringify(raw)} is not a whole number from 0 to ${MAX_COUNT}; unset it or give one`);
  return value;
}
