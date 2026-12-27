#!/usr/bin/env node
// Lay the llmlint-ui crate out as it is released, at llmlint's version:
//
//   node llmlint-ui/release/stage.mjs crate --out DIR   for `cargo publish`
//   node llmlint-ui/release/stage.mjs wheel --out DIR   for `maturin build`
//
// Both hold the sources, the built page, and a manifest with the root Cargo.toml's
// version on the package. The crate needs llmlint from crates.io at that version, so it is
// published once that is there; the wheel is built from this checkout's llmlint, beside
// llmlint's own. A page that was not built is refused: nothing is released without one.
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';

import { REPO_ROOT, Refusal, cargoVersion, fail, refuseUsage } from '../../npm/packages.mjs';

const SCRIPT = 'ui-stage';
const USAGE = 'usage: node llmlint-ui/release/stage.mjs <crate|wheel> --out <dir>';

/** `text` with the one place `from` matches replaced. */
function replaced(text, from, to) {
  if (text.match(new RegExp(from.source, `${from.flags}g`))?.length !== 1) {
    throw new Refusal(`llmlint-ui/Cargo.toml does not hold ${from} once; bring llmlint-ui/release/stage.mjs along with it`);
  }
  return text.replace(from, to);
}

function manifest(kind, version, out) {
  let text = readFileSync(join(REPO_ROOT, 'llmlint-ui/Cargo.toml'), 'utf8').replaceAll('\r\n', '\n');
  text = replaced(text, /^version = "0\.0\.0"$/m, `version = "${version}"`);
  text = replaced(text, /^publish = false\n/m, '');
  text = replaced(text, /^members = .*$/m, 'members = ["."]');
  // From the folder it is laid out in, since a container may mount the checkout elsewhere;
  // and between the two as they really are, since cargo resolves a link (a Mac's temporary
  // folder is behind one) before it counts the steps up.
  const checkout = relative(realpathSync(out), realpathSync(REPO_ROOT)).split(sep).join('/');
  const path = kind === 'wheel' ? `, path = ${JSON.stringify(checkout)}` : '';
  return replaced(text, /^llmlint = \{ version = "[^"]*", path = "\.\." \}$/m, `llmlint = { version = "${version}"${path} }`);
}

function stage(kind, out) {
  const from = join(REPO_ROOT, 'llmlint-ui');
  if (!existsSync(join(from, 'page/dist/index.html'))) {
    throw new Refusal('the page is not built; run `bash scripts/nx run ui-explorer:build`, then rerun');
  }
  mkdirSync(out, { recursive: true });
  if (readdirSync(out).length) throw new Refusal(`${out} is not empty; stage into a new directory`);
  const version = cargoVersion({ cargo: 'Cargo.toml' });
  for (const name of ['src', 'page/dist', 'build.rs', 'README.md', 'pyproject.toml', 'Cargo.lock']) {
    cpSync(join(from, name), join(out, name), { recursive: true });
  }
  cpSync(join(REPO_ROOT, 'LICENSE'), join(out, 'LICENSE'));
  writeFileSync(join(out, 'Cargo.toml'), manifest(kind, version, out));
  process.stdout.write(`llmlint-ui ${version} (${kind}) in ${out}\n`);
}

const [kind, flag, out, ...extra] = process.argv.slice(2);
if (!['crate', 'wheel'].includes(kind) || flag !== '--out' || !out || extra.length) refuseUsage(SCRIPT, USAGE);
try {
  stage(kind, resolve(out));
} catch (error) {
  if (error instanceof Refusal) fail(SCRIPT, error.message);
  throw error;
}
