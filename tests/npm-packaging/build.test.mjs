// npm/build.mjs, fed release archives holding distinguishable fixture binaries
// for every target, packs each package's four platform packages and its
// launcher: each platform tarball holds its target's binary byte for byte at
// the path the launcher runs, executable where the platform needs it, with
// `os`/`cpu` naming exactly that target; every version is the crate's; each
// launcher names its four platform packages at exactly that version and its
// dependency at the floor pyproject.toml gives the matching wheel.

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join } from 'node:path';
import { test } from 'node:test';
import { gunzipSync, gzipSync } from 'node:zlib';

import { dependencyFloor, releaseAssets, untar } from '../../npm/packages.mjs';
import {
  PACKAGES, REPO_ROOT, SKIP, TARGETS, build, crateVersion, node, pyprojectFloor, releaseArchives, scratch, targz, world, writeChecksum, zip,
} from './helpers.mjs';

const contents = (tgz) => untar(gunzipSync(readFileSync(tgz)));
const manifestOf = (tgz) => JSON.parse(contents(tgz).get('package/package.json').bytes.toString('utf8'));
const LAUNCH = readFileSync(new URL('../../npm/launch.js', import.meta.url));

for (const key of ['cli', 'test']) {
  const pkg = PACKAGES[key];
  test(`${pkg.name}: each target's platform package holds that target's binary, and the launcher names all four`, { skip: SKIP }, async (t) => {
    const dir = scratch(t);
    const w = world(dir, 'http://127.0.0.1:9/');
    const version = crateVersion(key);
    const binaries = Object.fromEntries(Object.keys(TARGETS).map((target) => [target, Buffer.from(`${key}:${target}:${Math.random()}\0\x7f`)]));
    const { tarballs } = await build(key, releaseArchives(join(dir, 'archives'), key, version, binaries), dir, w.env);
    assert.equal(tarballs.length, 5);

    const byName = new Map(tarballs.map((tgz) => [manifestOf(tgz).name, tgz]));
    for (const [target, { os, cpu, exe }] of Object.entries(TARGETS)) {
      const name = `${pkg.name}-${os}-${cpu}`;
      const tgz = byName.get(name);
      assert.ok(tgz, `${name} was packed`);
      const manifest = manifestOf(tgz);
      assert.equal(manifest.version, version);
      assert.deepEqual(manifest.os, [os]);
      assert.deepEqual(manifest.cpu, [cpu]);
      assert.equal(manifest.repository.url, 'git+https://github.com/nickderobertis/llmlint.git');
      // The path npm/launch.js runs: <package>/bin/<bin>[.exe].
      const binary = contents(tgz).get(`package/bin/${pkg.bin}${exe}`);
      assert.ok(binary, `${name} holds bin/${pkg.bin}${exe}`);
      assert.ok(binary.bytes.equals(binaries[target]), `${name}'s binary is ${target}'s byte for byte`);
      if (!exe) assert.equal(binary.mode & 0o111, 0o111, `${name}'s binary is executable`);
      assert.equal([...contents(tgz).keys()].filter((f) => f.startsWith('package/bin/')).length, 1);
    }

    const launcher = manifestOf(byName.get(pkg.name));
    assert.equal(launcher.version, version);
    assert.deepEqual(launcher.bin, { [pkg.bin]: `bin/${pkg.bin}.js` });
    assert.equal(launcher.repository.url, 'git+https://github.com/nickderobertis/llmlint.git');
    assert.deepEqual(launcher.optionalDependencies, Object.fromEntries(Object.values(TARGETS).map(({ os, cpu }) => [`${pkg.name}-${os}-${cpu}`, version])));
    assert.deepEqual(launcher.dependencies, { [pkg.dependency.npm]: `>=${pyprojectFloor(key)}` });
    const files = contents(byName.get(pkg.name));
    assert.ok(files.get('package/lib/launch.js').bytes.equals(LAUNCH), 'the launcher carries npm/launch.js');
    assert.ok(files.has(`package/bin/${pkg.bin}.js`));
    assert.ok(![...files.keys()].some((f) => /\/bin\/[^/]+(\.exe)?$/.test(f) && !f.endsWith('.js')), 'the launcher carries no binary');
  });
}

test('an archive that does not match its <stem>.sha256, or has none, builds nothing and names the file', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const w = world(dir, 'http://127.0.0.1:9/');
  const version = crateVersion('cli');
  const archives = releaseArchives(join(dir, 'archives'), 'cli', version, Object.fromEntries(Object.keys(TARGETS).map((x) => [x, x])));
  const stem = `llmlint-v${version}-x86_64-unknown-linux-gnu`;
  const sum = join(archives, `${stem}.sha256`);
  const good = readFileSync(sum);
  writeFileSync(sum, `${'0'.repeat(64)}  ${stem}.tar.gz\n`);
  const tampered = await node('npm/build.mjs', ['cli', '--archives', archives, '--out', join(dir, 'out')], { env: w.env });
  assert.equal(tampered.status, 1);
  assert.match(tampered.stderr, new RegExp(`${stem}\\.tar\\.gz has sha256 [0-9a-f]+, but ${stem}\\.sha256 says 0+`));

  // Only the appended spelling, which no release uploads: still no checksum.
  rmSync(sum);
  writeFileSync(join(archives, `${stem}.tar.gz.sha256`), good);
  const missing = await node('npm/build.mjs', ['cli', '--archives', archives, '--out', join(dir, 'out2')], { env: w.env });
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, new RegExp(`${stem}\\.sha256 is missing`));
  assert.deepEqual(readdirSync(join(dir, 'out2')).filter((f) => f.endsWith('.tgz')), [], 'nothing was packed');

  const absent = await node('npm/build.mjs', ['test', '--archives', archives, '--out', join(dir, 'out3')], { env: w.env });
  assert.equal(absent.status, 1);
  assert.match(absent.stderr, /llmlint-test-v[\d.]+-x86_64-unknown-linux-gnu\.tar\.gz is missing/);
});

// The checksum name has five spellings: the one npm/packages.mjs gives the npm
// tooling, the two in-repository producers' (scripts/release-packages.sh, which
// scripts/release-darwin.sh runs for llmlint's Darwin archive, and
// llmlint-test/release/package.sh for llmlint-test's), the upload action's
// (`checksum: sha256` names it `<archive input>.sha256`) and scripts/install.sh's.
// Each is read from its own file and expanded for a release tag here, so any
// one drifting from the others fails this.
const read = (rel) => readFileSync(join(REPO_ROOT, rel), 'utf8');
const TAGS = { cli: 'v9.9.9', test: 'llmlint-test-v9.9.9' };

// The one match of `pattern`'s first group in `text`, else a failure naming `origin`.
function only(text, pattern, origin) {
  const found = [...text.matchAll(new RegExp(pattern, 'gm'))].map((m) => m[1]);
  assert.equal(new Set(found).size, 1, `${origin} has exactly one ${pattern}: ${JSON.stringify(found)}`);
  return found[0];
}

// A workflow's `upload` job: each matrix target with the archive and checksum
// taiki-e/upload-rust-binary-action uploads for it.
function uploaded(workflow, tag) {
  const text = read(workflow);
  const job = text.slice(text.indexOf('\n  upload:\n')).split(/\n  [\w-]+:\n/)[1];
  assert.ok(job, `${workflow} has an upload job`);
  const action = job.slice(job.indexOf('uses: taiki-e/upload-rust-binary-action@'));
  assert.ok(action.length < job.length, `${workflow}'s upload job uses upload-rust-binary-action`);
  assert.equal(only(action, '^\\s+checksum:\\s*(\\S+)\\s*$', workflow), 'sha256', `${workflow} uploads a sha256 checksum`);
  const stem = only(action, '^\\s+archive:\\s*(\\S+)\\s*$', workflow);
  const bin = only(action, '^\\s+bin:\\s*(\\S+)\\s*$', workflow);
  const targets = [...job.matchAll(/^\s+- target: (\S+)\n\s+os: \S+\n\s+ext: (\S+)$/gm)];
  assert.equal(targets.length, 3, `${workflow}'s upload matrix lists the three non-Darwin targets with their ext`);
  return targets.map(([, target, ext]) => {
    const name = stem.replace('$bin', bin).replace('$tag', tag).replace('$target', target);
    return { target, archive: `${name}.${ext}`, checksum: `${name}.sha256` };
  });
}

test('the checksum name the npm tooling reads is the one every release producer writes and the installer reads', (t) => {
  const sums = scratch(t);
  const expected = (key, target) => {
    const assets = releaseAssets(PACKAGES[key], '9.9.9', target);
    // The journeys' fixtures spell it on their own, and must agree too.
    return { ...assets, fixture: basename(writeChecksum(sums, assets.archive, Buffer.alloc(0))) };
  };
  const producers = { cli: [], test: [] };
  producers.cli.push(...uploaded('.github/workflows/release.yml', TAGS.cli));
  producers.test.push(...uploaded('.github/workflows/release-llmlint-test.yml', TAGS.test));

  // llmlint's Darwin archive: release-darwin.sh hands its one target to
  // release-packages.sh, which writes the archive and the checksum.
  const darwin = 'aarch64-apple-darwin';
  assert.match(read('scripts/release-darwin.sh'), new RegExp(`scripts/release-packages\\.sh "\\$out" ${darwin}\\b`));
  const packages = read('scripts/release-packages.sh');
  const shell = (template) => template.replaceAll('$GITHUB_REF_NAME', TAGS.cli).replaceAll('$target', darwin);
  producers.cli.push({
    target: darwin,
    archive: shell(only(packages, '^\\s*archive="\\$out/([^"]+)"', 'release-packages.sh')),
    checksum: shell(only(packages, '>"([^"]+\\.sha256)"', 'release-packages.sh')),
  });

  // llmlint-test's Darwin archive: package.sh's f-strings over its stem.
  const script = read('llmlint-test/release/package.sh');
  const stemOf = only(script, "^\\s*stem = f'([^']+)'", 'package.sh');
  const stem = stemOf.replace('{tag}', TAGS.test).replace('{target}', darwin);
  const py = (template) => template.replace('{stem}', stem);
  producers.test.push({
    target: darwin,
    archive: py(only(script, "^\\s*archive = out / f'([^']+)'", 'package.sh')),
    checksum: py(only(script, "\\(out / f'(\\{stem\\}[^']*\\.sha256)'\\)", 'package.sh')),
  });

  // scripts/install.sh: each package's asset prefix, then the one checksum
  // and archive template every package and target shares.
  const install = read('scripts/install.sh');
  const sumTemplate = only(install, '^\\s*sumfile="([^"]+)"', 'install.sh');
  const archiveTemplate = only(install, '^\\s*archive="([^"]+)"', 'install.sh');
  const prefixOf = (bin) => {
    const arm = install.slice(install.indexOf(`\n    ${bin})\n`));
    return only(arm.slice(0, arm.indexOf(';;')), '^\\s*ASSET_PREFIX="([^"]*)"', `install.sh's ${bin} arm`);
  };

  for (const key of ['cli', 'test']) {
    const pkg = PACKAGES[key];
    assert.deepEqual(producers[key].map((p) => p.target).sort(), Object.keys(TARGETS).sort(), `${pkg.name}'s producers cover every target`);
    for (const producer of producers[key]) {
      const want = expected(key, producer.target);
      assert.equal(want.checksum, producer.checksum, `${pkg.name} ${producer.target}: the npm tooling's checksum name is the producer's`);
      assert.equal(want.archive, producer.archive, `${pkg.name} ${producer.target}: the npm tooling's archive name is the producer's`);
      assert.equal(want.fixture, producer.checksum, `${pkg.name} ${producer.target}: the journeys' fixtures name the checksum as the producer does`);
      const ext = TARGETS[producer.target].exe ? 'zip' : 'tar.gz';
      const installer = (template) => template
        .replace('${ASSET_PREFIX}', prefixOf(pkg.bin)).replace('${version}', TAGS[key]).replace('${TARGET}', producer.target).replace('${EXT}', ext);
      assert.equal(installer(sumTemplate), producer.checksum, `${pkg.name} ${producer.target}: install.sh reads the producer's checksum`);
      assert.equal(installer(archiveTemplate), producer.archive, `${pkg.name} ${producer.target}: install.sh reads the producer's archive`);
    }
  }
});

test('an archive holding its binary twice under one name builds nothing', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const w = world(dir, 'http://127.0.0.1:9/');
  const version = crateVersion('cli');
  for (const [target, pack, message] of [
    ['x86_64-unknown-linux-gnu', targz, /x86_64-unknown-linux-gnu\.tar\.gz: it holds llmlint twice/],
    ['x86_64-pc-windows-msvc', zip, /x86_64-pc-windows-msvc\.zip: it holds llmlint\.exe twice/],
  ]) {
    const archives = releaseArchives(join(dir, target), 'cli', version, Object.fromEntries(Object.keys(TARGETS).map((x) => [x, x])));
    const exe = TARGETS[target].exe;
    const name = `llmlint-v${version}-${target}.${exe ? 'zip' : 'tar.gz'}`;
    const bytes = pack([{ name: `llmlint${exe}`, bytes: Buffer.from('one') }, { name: `llmlint${exe}`, bytes: Buffer.from('two') }]);
    writeFileSync(join(archives, name), bytes);
    writeChecksum(archives, name, bytes);
    const result = await node('npm/build.mjs', ['cli', '--archives', archives, '--out', join(dir, `out-${target}`)], { env: w.env });
    assert.equal(result.status, 1, target);
    assert.match(result.stderr, message, target);
  }
});

// Real release tars name a file past ustar's 100 bytes through a GNU long-name
// or a pax path header; the binary under such a path is still the one packed.
test('a release archive naming its binary by a GNU long name or a pax path packs that binary, and one failing its header checksum packs nothing', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const w = world(dir, 'http://127.0.0.1:9/');
  const version = crateVersion('cli');
  const target = 'x86_64-unknown-linux-gnu';
  const name = `llmlint-v${version}-${target}.tar.gz`;
  // The first 100 bytes are all directory: the ustar name field alone holds no `llmlint`.
  const path = `${'nested-directory/'.repeat(8)}llmlint`;
  const archiveOf = (variant, bytes) => {
    const archives = releaseArchives(join(dir, variant), 'cli', version, Object.fromEntries(Object.keys(TARGETS).map((x) => [x, x])));
    writeFileSync(join(archives, name), bytes);
    writeChecksum(archives, name, bytes);
    return archives;
  };
  for (const long of ['gnu', 'pax']) {
    const binary = Buffer.from(`${long} binary ${Math.random()}`);
    const archives = archiveOf(long, targz([{ name: 'README.md', bytes: Buffer.from('# readme\n') }, { name: path, bytes: binary, mode: 0o755, long }]));
    const { tarballs } = await build('cli', archives, join(dir, `built-${long}`), w.env);
    const tgz = tarballs.find((f) => manifestOf(f).name === '@llmlint/cli-linux-x64');
    assert.ok(contents(tgz).get('package/bin/llmlint').bytes.equals(binary), long);
  }

  const tar = gunzipSync(targz([{ name: 'llmlint', bytes: Buffer.from('binary'), mode: 0o755 }]));
  tar[0] = 'L'.charCodeAt(0);
  const result = await node('npm/build.mjs', ['cli', '--archives', archiveOf('checksum', gzipSync(tar)), '--out', join(dir, 'out-checksum')], { env: w.env });
  assert.equal(result.status, 1);
  assert.match(result.stderr, new RegExp(`cannot read .*${name}: a tar header at byte 0 fails its checksum`));
});

// The release job's Windows zip is deflated; a stored one must pack the same.
test('a Windows release zip of deflated or stored entries packs its binary byte for byte, and a deflated entry that disagrees with its directory packs nothing', { skip: SKIP }, async (t) => {
  const dir = scratch(t);
  const w = world(dir, 'http://127.0.0.1:9/');
  const version = crateVersion('cli');
  const target = 'x86_64-pc-windows-msvc';
  const name = `llmlint-v${version}-${target}.zip`;
  const archiveOf = (variant, bytes) => {
    const archives = releaseArchives(join(dir, variant), 'cli', version, Object.fromEntries(Object.keys(TARGETS).map((x) => [x, x])));
    writeFileSync(join(archives, name), bytes);
    writeChecksum(archives, name, bytes);
    return archives;
  };
  // Long and repetitive, so deflate genuinely compresses it.
  const binary = Buffer.concat([Buffer.from('MZ'), Buffer.alloc(4096, 0x90), Buffer.from(`windows ${Math.random()}\0\xff`)]);
  const files = [{ name: 'README.md', bytes: Buffer.from('# readme\n') }, { name: 'llmlint.exe', bytes: binary }];
  for (const deflate of [true, false]) {
    const bytes = zip(files, { deflate });
    if (deflate) assert.ok(bytes.length < binary.length, 'the deflated archive is compressed');
    const { tarballs } = await build('cli', archiveOf(`zip-${deflate}`, bytes), join(dir, `built-${deflate}`), w.env);
    const tgz = tarballs.find((f) => manifestOf(f).name === '@llmlint/cli-win32-x64');
    assert.ok(contents(tgz).get('package/bin/llmlint.exe').bytes.equals(binary), `deflate: ${deflate}`);
  }

  const damaged = zip([{ name: 'llmlint.exe', bytes: binary }], { deflate: true });
  // The central directory's uncompressed size, one byte short of what inflates.
  const central = damaged.indexOf(Buffer.from([0x50, 0x4b, 0x01, 0x02]));
  damaged.writeUInt32LE(binary.length - 1, central + 24);
  const result = await node('npm/build.mjs', ['cli', '--archives', archiveOf('short', damaged), '--out', join(dir, 'out-short')], { env: w.env });
  assert.equal(result.status, 1);
  assert.match(result.stderr, new RegExp(`cannot read .*${name}: its entry llmlint\\.exe holds ${binary.length} bytes, but its directory says ${binary.length - 1}`));
});

test('a dependency floor npm would read differently from pip is refused', (t) => {
  const root = scratch(t);
  const pkg = PACKAGES.cli;
  const floorOf = (spec) => {
    mkdirSync(join(root, pkg.pyproject, '..'), { recursive: true });
    writeFileSync(join(root, pkg.pyproject), `[project]\ndependencies = ["${pkg.dependency.wheel}${spec}"]\n`);
    return () => dependencyFloor(pkg, root);
  };
  assert.equal(floorOf('>=1.20.3')(), '1.20.3');
  for (const spec of ['>=01.2.3', '>=1.02.3', '>=1.2', '>=1.2.3rc1', '~=1.2.3', '>=1.2.3,<2']) {
    assert.throws(floorOf(spec), /not one >=X\.Y\.Z floor/, spec);
  }
});

// The launcher's supported platforms and the targets build.mjs packs are one
// set: a target added to one without the other would ship a platform package
// no launcher runs, or a launcher naming a package nobody publishes.
test('the launcher supports exactly the platforms build.mjs packs, and each template names one package per target', () => {
  const { PLATFORMS } = createRequire(import.meta.url)('../../npm/launch.js');
  const packed = Object.values(TARGETS).map(({ os, cpu }) => `${os}-${cpu}`);
  assert.deepEqual([...PLATFORMS].sort(), [...packed].sort());
  for (const pkg of Object.values(PACKAGES).filter(({ library }) => !library)) {
    const template = JSON.parse(readFileSync(new URL(`../../${pkg.template}/package.json`, import.meta.url), 'utf8'));
    assert.deepEqual(Object.keys(template.optionalDependencies).sort(), packed.map((p) => `${pkg.name}-${p}`).sort(), pkg.name);
  }
});
