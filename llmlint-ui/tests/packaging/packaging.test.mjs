// llmlint-ui's packages as a person gets them: the wheel in an environment with nothing
// else in it, the crate as cargo packs it with all it depends on, that crate mounted in a
// server which links an onevcs of its own, and @llmlint/ui in a project with React alone.
//
// It reads two registries, as those installs do: PyPI, for maturin and the onevcs the
// wheel brings, and crates.io, for what the lockfiles name.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../../..', import.meta.url));
const VERSION = readFileSync(join(ROOT, 'Cargo.toml'), 'utf8').match(/^version = "(.+)"$/m)[1];
const inherited = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(LLMLINT|ONEHARNESS|GIT|XDG|NODE_TEST)_/.test(name)));
// Beside the browser suite's programs, whose dependencies are then compiled once.
const TARGET = join(ROOT, 'target/history-scale');
const CARGO = { ...inherited, CARGO_TARGET_DIR: TARGET, CARGO_PROFILE_RELEASE_LTO: 'off', CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16' };

function run(program, args, { cwd = ROOT, env = inherited } = {}) {
  return new Promise((done, failed) => {
    execFile(program, args, { cwd, env, encoding: 'utf8', maxBuffer: 1 << 28 }, (error, stdout, stderr) => (error
      ? failed(new Error(`${program} ${args.join(' ')} in ${cwd}: ${error.message}\n${stdout}${stderr}`))
      : done(stdout)));
  });
}

function scratch(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'llmlint-ui-packaging-')));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

const uv = (...args) => run('bun', ['tools/python/uv.mjs', 'uv', ...args], { env: CARGO });

// The first line `child` prints, or its errors.
function firstLine(child) {
  let errors = '';
  child.stderr.on('data', (text) => { errors += text; });
  return new Promise((done, failed) => {
    createInterface({ input: child.stdout }).once('line', done);
    child.once('exit', () => failed(new Error(`it ended: ${errors}`)));
  });
}

test('the wheel, installed alone, serves the page and the API with links, and nothing of llmlint-test', async (t) => {
  const dir = scratch(t);
  // As release.yml's Mac job builds it, with the maturin pyproject.toml asks for.
  const tools = join(dir, 'tools');
  await uv('venv', '--quiet', tools);
  const [, backend] = readFileSync(join(ROOT, 'llmlint-ui/pyproject.toml'), 'utf8').match(/^requires = \["(maturin[^"]*)"\]$/m);
  await uv('pip', 'install', '--quiet', '--python', join(tools, 'bin/python'), backend);
  // Its temporary folder is reached as a Mac's is, through a link to a deeper one.
  mkdirSync(join(dir, 'private/var/folders'), { recursive: true });
  symlinkSync(join(dir, 'private/var/folders'), join(dir, 'var'), 'dir');
  const env = { ...CARGO, PATH: `${join(tools, 'bin')}:${CARGO.PATH}`, TMPDIR: join(dir, 'var') };
  await run('bash', ['llmlint-ui/release/wheel.sh', join(dir, 'dist')], { env });
  const [wheel, ...others] = readdirSync(join(dir, 'dist')).filter((name) => name.endsWith('.whl'));
  assert.deepEqual([wheel.split('-').slice(0, 2), others], [['llmlint_ui_cli', VERSION], []]);

  const venv = join(dir, 'venv');
  await uv('venv', '--quiet', venv);
  const python = ['--python', join(venv, 'bin/python')];
  await uv('pip', 'install', '--quiet', ...python, join(dir, 'dist', wheel));
  const installed = JSON.parse(await uv('pip', 'list', '--quiet', ...python, '--format', 'json'));
  // onevcs for the links, and no llmlint-test, nor llmlint's own command.
  assert.deepEqual(installed.map(({ name }) => name).sort(), ['llmlint-ui-cli', 'onevcs-cli']);
  assert.equal(installed.find(({ name }) => name === 'llmlint-ui-cli').version, VERSION);

  // Nothing of the venv is on PATH: the onevcs beside the program is the one it finds.
  const home = join(dir, 'home');
  mkdirSync(home);
  const alone = { HOME: home, PATH: '/usr/bin:/bin', TMPDIR: dir };
  const program = join(venv, 'bin/llmlint-ui');
  const said = await run('bash', ['.github/scripts/smoke-ui.sh', VERSION, program], { env: alone });
  assert.match(said, /links ready/);
  const server = spawn(program, ['serve', '--bind', '127.0.0.1:0'], { cwd: home, env: alone, stdio: ['ignore', 'pipe', 'pipe'] });
  t.after(() => server.kill());
  const [url] = (await firstLine(server)).match(/http:\/\/[^/]+/);
  const tests = await (await fetch(`${url}/api/tests`)).json();
  assert.deepEqual(tests, { state: 'absent', version: null, needs: null });
  assert.equal((await fetch(`${url}/api/tests/suites`)).status, 404);
});

test('what makes links is brought at the version llmlint needs', () => {
  const needed = readFileSync(join(ROOT, 'src/history/mod.rs'), 'utf8').match(/MIN_ONEVCS: &str = "(.+)"/)[1];
  const project = readFileSync(join(ROOT, 'llmlint-ui/pyproject.toml'), 'utf8');
  assert.match(project, new RegExp(`^dependencies = \\["onevcs-cli>=${needed.replaceAll('.', '\\.')}"\\]$`, 'm'));
});

// The crate as cargo packs it, unpacked, with this checkout's llmlint standing in for the
// release it names, which comes out just before it.
async function packed(dir) {
  const stage = join(dir, 'stage');
  await run('node', ['llmlint-ui/release/stage.mjs', 'crate', '--out', stage]);
  const env = { ...CARGO, CARGO_TARGET_DIR: join(dir, 'target') };
  const patch = ['--config', `patch.crates-io.llmlint.path=${JSON.stringify(ROOT)}`];
  await run('cargo', ['package', '--no-verify', '--allow-dirty', '--exclude-lockfile', ...patch], { cwd: stage, env });
  const crate = `llmlint-ui-${VERSION}`;
  await run('tar', ['-xzf', join(dir, 'target/package', `${crate}.crate`), '-C', dir]);
  return join(dir, crate);
}

test('the packed crate depends on no onevcs, libgit2 or llmlint-test, and mounts beside an older one', async (t) => {
  const dir = scratch(t);
  const crate = await packed(dir);
  for (const file of ['page/dist/index.html', 'README.md', 'LICENSE', 'build.rs', 'src/lib.rs']) assert.ok(existsSync(join(crate, file)), file);
  const manifest = readFileSync(join(crate, 'Cargo.toml'), 'utf8');
  assert.match(manifest, new RegExp(`\\[dependencies.llmlint\\]\nversion = "${VERSION.replaceAll('.', '\\.')}"\n(\n|\\[)`));

  // Every platform's, build and optional ones included.
  const patch = ['--config', `patch.crates-io.llmlint.path=${JSON.stringify(ROOT)}`];
  copyFileSync(join(ROOT, 'llmlint-ui/Cargo.lock'), join(crate, 'Cargo.lock'));
  const tree = JSON.parse(await run('cargo', ['metadata', '--format-version', '1', '--all-features', ...patch], { cwd: crate }));
  const names = new Set(tree.packages.map(({ name }) => name));
  assert.ok(names.has('llmlint') && names.has('oneharness-core') && names.size > 100, `${names.size} packages`);
  const refused = [...names].filter((name) => /^(onevcs.*|libgit2-sys|git2|llmlint-test.*)$/.test(name));
  assert.deepEqual(refused, []);

  const host = join(dir, 'host');
  cpSync(join(ROOT, 'llmlint-ui/tests/packaging/host'), host, { recursive: true });
  // Its lockfile names every release but the two under test, which these name.
  const both = [...patch, '--config', `patch.crates-io.llmlint-ui.path=${JSON.stringify(crate)}`];
  await run('cargo', ['build', '--quiet', ...both], { cwd: host, env: { ...inherited, CARGO_TARGET_DIR: join(ROOT, 'target/llmlint-ui-host') } });
  if (process.env.LLMLINT_UPDATE_HOST_LOCK) copyFileSync(join(host, 'Cargo.lock'), join(ROOT, 'llmlint-ui/tests/packaging/host/Cargo.lock'));
  const linked = JSON.parse(await run('cargo', ['metadata', '--format-version', '1', ...both], { cwd: host }));
  const version = (name) => linked.packages.filter((one) => one.name === name).map((one) => one.version);
  assert.equal(version('minijinja').length, 1);
  const newest = readFileSync(join(ROOT, 'llmlint-test/Cargo.lock'), 'utf8').match(/name = "libgit2-sys"\nversion = "(.+)"/)[1];
  assert.equal(version('libgit2-sys').length, 1);
  assert.notEqual(version('libgit2-sys')[0], newest, 'it is an older one than the newest onevcs brings');

  const server = spawn(join(ROOT, 'target/llmlint-ui-host/debug/llmlint-ui-host'), [join(dir, 'history')], { cwd: ROOT, env: { ...inherited, HOME: dir }, stdio: ['ignore', 'pipe', 'pipe'] });
  t.after(() => server.kill());
  const [address, read, slug, word] = (await firstLine(server)).split(' ');
  assert.deepEqual([read, slug, word], ['true', 'srv-acme-shop', 'True'], 'its own onevcs, oneharness and minijinja work beside it');
  const runs = await (await fetch(`http://${address}/quality/llmlint/runs`)).json();
  assert.equal(runs.total, 0);
});

test('the packed @llmlint/ui draws in a project with React alone', async (t) => {
  const dir = scratch(t);
  const tarball = (await run('node', ['npm/build.mjs', 'ui', '--out', join(dir, 'packed')])).trim();
  const library = join(dir, 'project/node_modules/@llmlint/ui');
  mkdirSync(library, { recursive: true });
  await run('tar', ['-xzf', tarball, '-C', library, '--strip-components', '1']);
  const manifest = JSON.parse(readFileSync(join(library, 'package.json'), 'utf8'));
  assert.equal(manifest.version, VERSION);
  assert.equal(manifest.private, undefined);
  // It brings no package of either tool.
  const needed = Object.keys({ ...manifest.dependencies, ...manifest.optionalDependencies, ...manifest.peerDependencies });
  assert.deepEqual(needed.filter((name) => name.startsWith('@llmlint/')), []);
  const from = createRequire(join(ROOT, 'llmlint-ui/packages/ui/package.json'));
  const link = (name) => {
    const at = from.resolve.paths(name).map((path) => join(path, name)).find((path) => existsSync(path));
    const to = join(dir, 'project/node_modules', name);
    mkdirSync(dirname(to), { recursive: true });
    symlinkSync(realpathSync(at), to, 'dir');
  };
  for (const name of [...Object.keys(manifest.dependencies), 'react', 'react-dom']) link(name);
  writeFileSync(join(dir, 'project/package.json'), '{ "private": true, "type": "module" }\n');
  copyFileSync(join(ROOT, 'npm/draw-ui.mjs'), join(dir, 'project/draw-ui.mjs'));
  assert.match(await run('node', ['draw-ui.mjs'], { cwd: join(dir, 'project') }), /drew what a run came to/);
});
