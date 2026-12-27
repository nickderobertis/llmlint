#!/usr/bin/env node
// Keeps ui-release-inputs.sha256, by which a change to the UI alone leads to a release.
//
//   node llmlint-ui/release/inputs.mjs           write it
//   node llmlint-ui/release/inputs.mjs --check   exit 1 where it is out of date
//
// The UI's packages are released with llmlint, at its version, and release-plz releases
// llmlint only where a file its crate packages changed. Cargo packages nothing below
// another Cargo.toml, so the UI's own files can never be among those; this one digest of
// every file whose bytes reach a published UI package is. It leaves out llmlint's own version
// in the lockfile, so that the release it leads to does not make it out of date.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { withoutOwnVersion } from './own-version.mjs';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const DIGEST = 'ui-release-inputs.sha256';
const INPUTS = [
  'llmlint-ui/Cargo.toml', 'llmlint-ui/Cargo.lock', 'llmlint-ui/build.rs', 'llmlint-ui/pyproject.toml', 'llmlint-ui/README.md',
  'llmlint-ui/src', 'llmlint-ui/release/stage.mjs',
  'llmlint-ui/apps/explorer/index.html', 'llmlint-ui/apps/explorer/package.json', 'llmlint-ui/apps/explorer/vite.config.ts', 'llmlint-ui/apps/explorer/src',
  'llmlint-ui/packages/ui/package.json', 'llmlint-ui/packages/ui/README.md', 'llmlint-ui/packages/ui/tsdown.config.ts', 'llmlint-ui/packages/ui/src',
];

function files(path) {
  const at = join(ROOT, path);
  if (!existsSync(at)) throw new Error(`inputs: ${path} is missing; it is named in llmlint-ui/release/inputs.mjs`);
  if (!statSync(at).isDirectory()) return [path];
  return readdirSync(at).flatMap((name) => files(`${path}/${name}`));
}

function digest() {
  const all = createHash('sha256');
  for (const path of INPUTS.flatMap(files).sort()) {
    // As git stores it, on a checkout with another end of line too.
    const stored = readFileSync(join(ROOT, path), 'utf8').replaceAll('\r\n', '\n');
    const text = path.endsWith('/Cargo.lock') ? withoutOwnVersion(stored) : stored;
    all.update(`${path}\0${createHash('sha256').update(text).digest('hex')}\n`);
  }
  return `${all.digest('hex')}\n`;
}

const [flag, ...extra] = process.argv.slice(2);
if (extra.length || (flag !== undefined && flag !== '--check')) {
  process.stderr.write('inputs: usage: node llmlint-ui/release/inputs.mjs [--check]\n');
  process.exit(2);
}
const now = digest();
const path = join(ROOT, DIGEST);
if (!flag) writeFileSync(path, now);
else if (!existsSync(path) || readFileSync(path, 'utf8').trim() !== now.trim()) {
  process.stderr.write(`inputs: ${DIGEST} is not of the UI as it is, so this change would lead to no release; run \`node llmlint-ui/release/inputs.mjs\` and commit it\n`);
  process.exit(1);
}
