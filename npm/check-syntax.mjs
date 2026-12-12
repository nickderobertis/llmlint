#!/usr/bin/env node
// The syntax check the npm-tooling and npm-packaging `lint` targets run:
//
//   node npm/check-syntax.mjs <dir>...
//
// Runs `node --check` on every .js and .mjs file directly inside each
// directory. A Node script rather than a shell loop because Nx runs a target's
// command under cmd.exe on Windows, which the portable lane lints on too. A
// directory holding no such file fails, so a mistyped one never passes empty.

import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';

const dirs = process.argv.slice(2);
if (dirs.length === 0) {
  console.error('usage: node npm/check-syntax.mjs <dir>...');
  process.exit(2);
}

let failed = false;
for (const dir of dirs) {
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && /\.m?js$/.test(entry.name))
    .map((entry) => join(dir, entry.name))
    .sort();
  if (files.length === 0) {
    console.error(`check-syntax: ${dir} holds no .js or .mjs file`);
    failed = true;
  }
  for (const file of files) {
    const result = spawnSync(process.execPath, ['--check', file], { encoding: 'utf8' });
    if (result.status !== 0) {
      process.stderr.write(result.stderr || `check-syntax: ${file}: ${result.error?.message ?? 'node --check failed'}\n`);
      failed = true;
    }
  }
}
process.exit(failed ? 1 : 0);
