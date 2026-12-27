#!/usr/bin/env node
// Publish one package's npm packages, as build.mjs packed them:
//
//   node npm/publish.mjs <cli|test|sdk|test-sdk|ui> --dist <dir>
//
// <dir> must hold exactly the package's four platform tarballs and its
// launcher (for an SDK and for ui, its one tarball), all at the crate's Cargo.toml version. They are published platform
// packages first, launcher last, so the launcher never names a platform package
// npm lacks; and only the versions npm lacks, so a re-run after a publish
// succeeds having published nothing. Asking npm what it serves fails the run on
// anything but a 404 (authentication, network, the registry failing), and
// before anything is published npm must accept the credential (`npm whoami`),
// so a refused token publishes nothing.
//
// @llmlint/test also waits, a bounded time, for npm to serve an @llmlint/cli
// satisfying its dependency floor, so an uninstallable @llmlint/test is never
// published. Still absent, it publishes nothing and reports that it waits on
// that dependency, and succeeds: release.yml, once it has published and
// verified @llmlint/cli, dispatches release-llmlint-test.yml's npm jobs for the
// newest llmlint-test release npm lacks (pending.mjs), which publish it then.
//
// Credentials and provenance come from npm's own configuration (the workflow's
// .npmrc token, NPM_CONFIG_PROVENANCE); the registry from npm_config_registry.
// Appends `published=true|false` to $GITHUB_OUTPUT when it is set.
// Reads LLMLINT_NPM_DEPENDENCY_ATTEMPTS (default 20) and
// LLMLINT_NPM_DEPENDENCY_DELAY (seconds, default 60) for the bounded wait.

import { appendFileSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

import {
  PACKAGES, Refusal, TARGETS, cargoVersion, dependencyFloor, envCount, exportedFiles, fail, npmError, npm, packageOf, platformName,
  refuseUsage, served, servedVersions, sleep, tarballContents,
} from './packages.mjs';

const SCRIPT = 'npm-publish';
const USAGE = 'usage: node npm/publish.mjs <cli|test|sdk|test-sdk|ui> --dist <dir>';

function output(published) {
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `published=${published}\n`);
}

// The tarballs in `dir`, in publication order, held to exactly what the
// package publishes.
function tarballs(pkg, dir, version) {
  const found = new Map();
  for (const file of readdirSync(dir).filter((f) => f.endsWith('.tgz'))) {
    const path = join(dir, file);
    let contents;
    try {
      contents = tarballContents(readFileSync(path));
    } catch (error) {
      throw new Refusal(`cannot read ${path}: ${error.message}; rebuild it with npm/build.mjs`);
    }
    const { manifest } = contents;
    if (found.has(manifest.name)) throw new Refusal(`${dir} holds ${manifest.name} twice`);
    found.set(manifest.name, { path, manifest, files: contents.files });
  }
  const platforms = pkg.library ? [] : Object.keys(TARGETS).map((target) => platformName(pkg, target));
  const expected = [...platforms, pkg.name];
  const names = [...found.keys()].sort();
  if (JSON.stringify(names) !== JSON.stringify([...expected].sort())) {
    throw new Refusal(`${dir} holds ${names.join(', ') || 'no tarball'}; expected exactly ${expected.join(', ')} (npm/build.mjs ${pkg.key})`);
  }
  for (const { path, manifest } of found.values()) {
    if (manifest.version !== version) throw new Refusal(`${path} is ${manifest.name}@${manifest.version}, but ${pkg.cargo} is at ${version}`);
  }
  if (pkg.library) {
    // It must install as build.mjs stamps it: every module a consumer imports,
    // and the command it runs at exactly this version.
    const { path, manifest, files } = found.get(pkg.name);
    const needs = JSON.stringify(manifest.optionalDependencies ?? {});
    const want = JSON.stringify(pkg.dependency ? { [pkg.dependency.npm]: version } : {});
    if (needs !== want) throw new Refusal(`${path} has optionalDependencies ${needs}; expected ${want} (npm/build.mjs ${pkg.key})`);
    const exported = exportedFiles(manifest.exports);
    const missing = exported.find((file) => !files.get(`package/${file}`)?.bytes.length);
    if (!exported.length || missing) throw new Refusal(`${path} holds no ${missing ? `package/${missing}` : 'module to import'} (npm/build.mjs ${pkg.key})`);
    return [found.get(pkg.name)];
  }
  // A platform package must install only on its own platform and hold the
  // binary where the launcher runs it, or npm would publish one that installs
  // nowhere, everywhere, or with nothing to run.
  for (const [target, { os, cpu, exe }] of Object.entries(TARGETS)) {
    const { path, manifest, files } = found.get(platformName(pkg, target));
    for (const [field, want] of [['os', os], ['cpu', cpu]]) {
      if (JSON.stringify(manifest[field]) !== JSON.stringify([want])) {
        throw new Refusal(`${path} has ${field} ${JSON.stringify(manifest[field])}; expected ${JSON.stringify([want])} (npm/build.mjs ${pkg.key})`);
      }
    }
    const binary = files.get(`package/bin/${pkg.bin}${exe}`);
    if (!binary?.bytes.length) throw new Refusal(`${path} holds no package/bin/${pkg.bin}${exe} (npm/build.mjs ${pkg.key})`);
    if (!exe && !(binary.mode & 0o111)) throw new Refusal(`${path}'s package/bin/${pkg.bin} is not executable (npm/build.mjs ${pkg.key})`);
  }
  // The launcher must install as build.mjs stamps it: its one command, its four
  // platform packages at exactly this version, and its dependency at
  // pyproject.toml's floor.
  const launcher = found.get(pkg.name);
  const want = {
    bin: { [pkg.bin]: `bin/${pkg.bin}.js` },
    optionalDependencies: Object.fromEntries(platforms.map((name) => [name, version])),
    dependencies: { [pkg.dependency.npm]: `>=${dependencyFloor(pkg)}` },
  };
  for (const [field, expectedMap] of Object.entries(want)) {
    const actual = launcher.manifest[field] ?? {};
    const sorted = (m) => JSON.stringify(Object.entries(m).sort());
    if (sorted(actual) !== sorted(expectedMap)) {
      throw new Refusal(`${launcher.path} has ${field} ${JSON.stringify(actual)}; expected ${JSON.stringify(expectedMap)} (npm/build.mjs ${pkg.key})`);
    }
  }
  for (const file of [`package/bin/${pkg.bin}.js`, 'package/lib/launch.js']) {
    if (!launcher.files.get(file)?.bytes.length) throw new Refusal(`${launcher.path} holds no ${file} (npm/build.mjs ${pkg.key})`);
  }
  return expected.map((name) => found.get(name));
}

// @llmlint/test's floor on @llmlint/cli, as its launcher declares it.
function dependencyReady(launcher, { attempts, delay }) {
  const dependency = PACKAGES.cli.name;
  const range = launcher.manifest.dependencies?.[dependency] ?? '';
  const floor = range.match(/^>=(\d+\.\d+\.\d+)$/)?.[1];
  if (!floor) throw new Refusal(`${launcher.path} gives ${dependency} ${JSON.stringify(range)}, not a >=X.Y.Z floor`);
  for (let attempt = 1; ; attempt += 1) {
    // npm resolves the range itself, so "satisfies" is npm's semver: no
    // prerelease satisfies a plain floor.
    const satisfying = servedVersions(`${dependency}@>=${floor}`);
    if (satisfying.length) {
      process.stdout.write(`${dependency} ${satisfying[satisfying.length - 1]} satisfies >=${floor}.\n`);
      return { ready: true, floor };
    }
    if (attempt >= attempts) return { ready: false, floor };
    process.stdout.write(`attempt ${attempt}/${attempts}: npm serves no ${dependency} >=${floor} yet; waiting ${delay}s...\n`);
    sleep(delay);
  }
}

function main(argv) {
  const [key, flag, dist, ...extra] = argv;
  if (!key || flag !== '--dist' || !dist || extra.length) refuseUsage(SCRIPT, USAGE);
  const pkg = packageOf(SCRIPT, key);
  const wait = {
    attempts: envCount('LLMLINT_NPM_DEPENDENCY_ATTEMPTS', 20, SCRIPT),
    delay: envCount('LLMLINT_NPM_DEPENDENCY_DELAY', 60, SCRIPT),
  };
  try {
    const version = cargoVersion(pkg);
    const ordered = tarballs(pkg, resolve(dist), version);
    const launcher = ordered[ordered.length - 1];
    if (pkg.key === 'test') {
      const { ready, floor } = dependencyReady(launcher, wait);
      if (!ready) {
        const message = `${pkg.name}@${version} waits on its dependency ${PACKAGES.cli.name} >=${floor}, ` +
          'which npm does not serve yet: published nothing. release.yml dispatches this ' +
          `workflow's npm jobs for it once it has published and verified ${PACKAGES.cli.name}.`;
        process.stdout.write(`::notice title=npm publish waits on ${PACKAGES.cli.name}::${message}\n`);
        output(false);
        return;
      }
    }
    const pending = ordered.filter(({ manifest }) => !served(`${manifest.name}@${manifest.version}`));
    for (const { manifest } of ordered) {
      if (!pending.some((p) => p.manifest.name === manifest.name)) {
        process.stdout.write(`${manifest.name}@${manifest.version} is already on npm; skipped.\n`);
      }
    }
    if (pending.length) {
      const whoami = npm(['whoami']);
      if (whoami.status !== 0) {
        throw new Refusal(`npm refused the publishing credential (npm whoami: ${npmError(whoami.stderr)}); ` +
          'published nothing: set a valid NPM_TOKEN secret, then re-run the release');
      }
    }
    for (const { path, manifest } of pending) {
      const spec = `${manifest.name}@${manifest.version}`;
      const result = npm(['publish', path, '--access', 'public']);
      if (result.status !== 0) {
        throw new Refusal(`npm could not publish ${spec}: ${npmError(result.stderr)}; fix that, then re-run the release (what npm already serves is skipped)`);
      }
      process.stdout.write(`published ${spec}\n`);
    }
    output(true);
  } catch (error) {
    if (error instanceof Refusal) fail(SCRIPT, error.message);
    throw error;
  }
}

main(process.argv.slice(2));
