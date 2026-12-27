// Draws a component of the @llmlint/ui installed in this file's project, and loads every
// entry point that needs React alone: npm/verify.mjs copies this into the project it
// installs the published package into, and tests/npm-packaging into one with the package it
// packed. Exits non-zero where the package cannot be used.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

import { OutcomeBar } from '@llmlint/ui/runs';

for (const entry of ['data', 'rules', 'runs', 'history', 'tests', 'explorer']) await import(`@llmlint/ui/${entry}`);
createRequire(import.meta.url).resolve('@llmlint/ui/styles.css');
const counts = { pass: 3, fail: 1, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };
assert.match(renderToStaticMarkup(createElement(OutcomeBar, { counts })), /Failed/);
console.log('@llmlint/ui drew what a run came to');
