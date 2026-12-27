// What the packaging journeys of both tools' SDKs share: the package a release would
// publish, installed into an environment with nothing else in it, beside the built
// command it runs in the form that command's own package installs it.

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';

import { startRegistry } from './registry.mjs';
import {
  PACKAGES, REPO_ROOT, binariesWith, build, crateVersion, node, oneharnessCli, pyprojectFloor, releaseArchives, run, scratch, world,
} from './helpers.mjs';

export async function succeeds(program, args, options) {
  const ran = await run(program, args, options);
  assert.equal(ran.status, 0, `${program} ${args.join(' ')}: ${ran.stdout}${ran.stderr}`);
  return ran.stdout;
}

// The packages of `name` and what they need, from where this repository's own
// install of them put each.
function installedTree(name, from) {
  const manifest = createRequire(from).resolve(`${name}/package.json`);
  const { version, dependencies = {} } = JSON.parse(readFileSync(manifest, 'utf8'));
  return [{ name, version, dir: dirname(manifest) }, ...Object.keys(dependencies).flatMap((each) => installedTree(each, manifest))];
}

// Install the packed SDK `key` into an empty npm project, from a registry serving it,
// what it needs and the `commands` (package key to built binary) it runs. Gives the
// project, its environment, whose PATH holds Node and npm alone, the packages installed
// and those of them that are the SDK's own ordinary dependencies.
export async function npmInstalled(t, key, commands) {
  const dir = scratch(t);
  const registry = await startRegistry();
  t.after(() => registry.close());
  const { env } = world(dir, registry);
  registry.add(await oneharnessCli(dir, pyprojectFloor('cli'), env));
  for (const [command, binary] of Object.entries(commands)) {
    const archives = releaseArchives(join(dir, `archives-${command}`), command, crateVersion(command), binariesWith(readFileSync(binary), command));
    for (const tarball of (await build(command, archives, dir, env)).tarballs) registry.add(readFileSync(tarball));
  }
  const { name, template } = PACKAGES[key];
  const built = await node('npm/build.mjs', [key, '--out', join(dir, 'sdk')], { env });
  assert.equal(built.status, 0, built.stderr);
  registry.add(readFileSync(built.stdout.trim()));
  const manifest = join(REPO_ROOT, template, 'package.json');
  const needs = Object.keys(JSON.parse(readFileSync(manifest, 'utf8')).dependencies).flatMap((each) => installedTree(each, manifest));
  for (const { dir: from } of needs) {
    const [{ filename }] = JSON.parse(await succeeds('npm', ['pack', from, '--ignore-scripts', '--pack-destination', dir, '--json'], { env }));
    registry.add(readFileSync(join(dir, filename)));
  }

  const project = join(dir, 'project');
  mkdirSync(project);
  writeFileSync(join(project, 'package.json'), '{ "name": "consumer", "private": true }\n');
  await succeeds('npm', ['install', `${name}@${crateVersion(key)}`], { env, cwd: project });
  const lock = JSON.parse(readFileSync(join(project, 'package-lock.json'), 'utf8'));
  const brought = Object.entries(lock.packages)
    .filter(([path, { optional, os }]) => path && !(optional && os))
    .map(([path]) => path.replace(/^.*node_modules\//, ''));
  return { project, env, brought: brought.sort(), needs: needs.map((each) => each.name) };
}

// Check `source`, component code importing the types of the SDK installed in `project`,
// and give what a browser would load of it.
export async function browserPage({ project, env }, source) {
  writeFileSync(join(project, 'page.ts'), source);
  const compiled = ['--noEmit', '--strict', '--module', 'preserve', '--moduleResolution', 'bundler', '--target', 'es2022', '--lib', 'es2022,dom', 'page.ts'];
  await succeeds(process.execPath, [join(REPO_ROOT, 'node_modules/typescript/bin/tsc'), ...compiled], { env, cwd: project });
  const { PATH } = process.env;
  await succeeds('bun', ['build', 'page.ts', '--target', 'browser', '--outfile', 'page.js'], { env: { ...env, PATH }, cwd: project });
  return readFileSync(join(project, 'page.js'), 'utf8');
}

// A command's wheel as maturin lays out a binary's: the command among its scripts.
const COMMAND_WHEEL = `
import sys, zipfile
out, name, version, command, binary, *needs = sys.argv[1:]
stem = f"{name.replace('-', '_')}-{version}"
with zipfile.ZipFile(f"{out}/{stem}-py3-none-any.whl", "w") as wheel:
    script = zipfile.ZipInfo(f"{stem}.data/scripts/{command}")
    script.external_attr = 0o100755 << 16
    wheel.writestr(script, open(binary, "rb").read())
    needed = "".join(f"Requires-Dist: {need}\\n" for need in needs)
    wheel.writestr(f"{stem}.dist-info/METADATA", f"Metadata-Version: 2.1\\nName: {name}\\nVersion: {version}\\n{needed}")
    wheel.writestr(f"{stem}.dist-info/WHEEL", "Wheel-Version: 1.0\\nGenerator: test\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n")
    wheel.writestr(f"{stem}.dist-info/RECORD", "")
`;

// Install the built `wheel` of the workspace's `name` into an empty environment, with the
// `commands` it brings ({ name, version, command, binary, needs }). Gives the environment's
// Python, which `asks` runs with nothing on PATH, and the distributions installed.
export async function wheelInstalled(t, name, wheel, commands) {
  const dir = scratch(t);
  const env = { ...process.env, UV_PROJECT_ENVIRONMENT: join(dir, 'venv'), VIRTUAL_ENV: join(dir, 'venv') };
  const uv = (...args) => succeeds('bun', [join(REPO_ROOT, 'tools/python/uv.mjs'), 'uv', ...args], { env, cwd: REPO_ROOT });
  // What it needs of others, at the locked versions `just bootstrap` fetched.
  await uv('sync', '--quiet', '--offline', '--frozen', '--no-dev', '--no-install-workspace', '--package', name);
  const python = join(dir, 'venv/bin/python');
  for (const { name: distribution, version, command, binary, needs = [] } of commands) {
    await succeeds(python, ['-c', COMMAND_WHEEL, dir, distribution, version, command, binary, ...needs], { env });
  }
  await uv('pip', 'install', '--quiet', '--offline', '--no-index', '--find-links', dir, wheel);
  const listed = JSON.parse(await uv('pip', 'list', '--format', 'json')).map((each) => each.name);
  const asks = (...args) => succeeds(python, args, { env: { HOME: dir, PATH: '/nonexistent' }, cwd: dir });
  return { asks, listed: listed.sort() };
}
