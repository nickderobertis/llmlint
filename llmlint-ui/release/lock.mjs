#!/usr/bin/env node
// Holds llmlint-ui/Cargo.lock to its manifests, but for llmlint's own version: that is
// the root crate's, which its release PR moves with no edit here, so no cargo command of
// this workspace can be --locked. Everything else must be as committed.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
const lock = fileURLToPath(new URL('../Cargo.lock', import.meta.url));
const but = (text) => text.replace(/(name = "llmlint"\r?\nversion = )"[^"]*"/, '$1"any"');

const before = readFileSync(lock, 'utf8');
const args = ['metadata', '--manifest-path', 'llmlint-ui/Cargo.toml', '--format-version', '1'];
const { status, stderr } = spawnSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
if (status !== 0) {
  process.stderr.write(`lock: cargo metadata failed; fix what it names, then rerun:\n${stderr}`);
  process.exit(1);
}
const after = readFileSync(lock, 'utf8');
if (before !== after) writeFileSync(lock, before);
if (but(before) !== but(after)) {
  process.stderr.write('lock: llmlint-ui/Cargo.lock is not of its manifests; run `cargo metadata --manifest-path llmlint-ui/Cargo.toml` and commit it\n');
  process.exit(1);
}
