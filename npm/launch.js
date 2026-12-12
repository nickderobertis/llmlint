// The launcher both npm packages run: `llmlint` from @llmlint/cli and
// `llmlint-test` from @llmlint/test. npm/build.mjs copies this file into each
// launcher package as lib/launch.js; the package's bin script calls `launch`
// with what differs between the two.
//
// A launcher carries no binary. Its platform packages (optionalDependencies,
// one per release target, each with `os`/`cpu` set) carry it, and npm installs
// only the one for the host; this resolves that package and runs its binary
// with the caller's arguments, standard streams and exit status.
//
// Before it does, it wires the commands of the launcher's own dependencies
// (`oneharness` for @llmlint/cli; `llmlint` and `oneharness` for
// @llmlint/test) for the binary. npm links a dependency's commands only into a
// `node_modules/.bin`, which the binaries' lookups (an override variable, then
// PATH, then beside their own executable) never search, and on Windows their
// PATH lookups take only `.exe`, never npm's `.cmd` shims. So each command is
// found by Node resolution from here, its directory is put first on the
// child's PATH, and its absolute path (the `.cmd` shim on Windows) is passed
// through the binary's override variable, unless the caller set that variable,
// which is then left exactly as set.

'use strict';

const { spawnSync } = require('node:child_process');
const { existsSync } = require('node:fs');
const path = require('node:path');

// process.platform-process.arch -> the platform package's suffix. The four
// release targets npm/packages.mjs maps to the same pairs.
const PLATFORMS = ['linux-x64', 'linux-arm64', 'darwin-arm64', 'win32-x64'];

const ROUTES =
  "Install it another way: 'pip install llmlint-cli' (or 'pip install llmlint-test-cli'), " +
  "'cargo install llmlint --locked' (or 'cargo install llmlint-test --locked'), or " +
  "scripts/install.sh from https://github.com/nickderobertis/llmlint#install";

function fail(command, message) {
  process.stderr.write(`${command}: ${message}\n`);
  process.exit(1);
}

// The directory of an installed package, by Node resolution from `from`, or
// null when it is not installed there.
function packageDir(name, from) {
  try {
    return path.dirname(require.resolve(`${name}/package.json`, { paths: [from] }));
  } catch {
    return null;
  }
}

// The `node_modules` a package directory sits in: its parent, or for a scoped
// package its scope's parent.
function nodeModulesOf(dir) {
  const parent = path.dirname(dir);
  return path.basename(parent).startsWith('@') ? path.dirname(parent) : parent;
}

// The command npm linked for `command` of the package installed at `dir`:
// `<node_modules>/.bin/<command>` (`<command>.cmd` on Windows), or null.
function linkedCommand(dir, command) {
  const file = path.join(nodeModulesOf(dir), '.bin', process.platform === 'win32' ? `${command}.cmd` : command);
  return existsSync(file) ? file : null;
}

// Resolve each wired dependency, in order: `{ package, command, env, from }`,
// where `from` names an earlier entry's package to resolve from (a dependency
// of a dependency), else this launcher's own directory.
function wire(dependencies, here) {
  const dirs = new Map();
  const found = [];
  for (const dependency of dependencies) {
    const base = dependency.from ? dirs.get(dependency.from) : here;
    const dir = base && packageDir(dependency.package, base);
    if (!dir) continue;
    dirs.set(dependency.package, dir);
    const file = linkedCommand(dir, dependency.command);
    if (file) found.push({ env: dependency.env, file });
  }
  return found;
}

// The child's environment: each wired command's directory first on PATH (under
// whatever casing the environment already spells it), and each override
// variable the caller left unset pointing at its command.
function childEnv(found) {
  const env = { ...process.env };
  const key = Object.keys(env).find((k) => k.toUpperCase() === 'PATH') ?? 'PATH';
  const dirs = [...new Set(found.map((f) => path.dirname(f.file)))];
  env[key] = [...dirs, ...(env[key] ? [env[key]] : [])].join(path.delimiter);
  for (const { env: name, file } of found) {
    if (name && env[name] === undefined) env[name] = file;
  }
  return env;
}

function binaryPath(spec) {
  const key = `${process.platform}-${process.arch}`;
  if (!PLATFORMS.includes(key)) {
    fail(spec.command, `no prebuilt ${spec.command} for ${key}; npm packages exist for ${PLATFORMS.join(', ')}. ${ROUTES}`);
  }
  const name = `${spec.package}-${key}`;
  const dir = packageDir(name, spec.here);
  if (!dir) {
    fail(
      spec.command,
      `the platform package ${name} is not installed. npm skips it when optional dependencies are ` +
        `omitted (--omit=optional, --no-optional) or the install was made on another platform; ` +
        `reinstall ${spec.package} with optional dependencies. ${ROUTES}`,
    );
  }
  return path.join(dir, 'bin', process.platform === 'win32' ? `${spec.command}.exe` : spec.command);
}

// Run the platform binary for `spec`:
//   command       the command name (`llmlint`), and the binary's file name
//   package       the launcher's package (`@llmlint/cli`)
//   here          the launcher's own directory, resolution starts there
//   dependencies  the commands to wire, as `wire` takes them
function launch(spec) {
  const binary = binaryPath(spec);
  const env = childEnv(wire(spec.dependencies, spec.here));
  const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit', env });
  if (result.error) fail(spec.command, `could not run ${binary}: ${result.error.message}`);
  // A signal the binary died of is re-raised, so the caller sees the real cause.
  if (result.signal) process.kill(process.pid, result.signal);
  process.exit(result.status === null ? 1 : result.status);
}

module.exports = { launch, PLATFORMS };
