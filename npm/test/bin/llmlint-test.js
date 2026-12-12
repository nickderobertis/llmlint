#!/usr/bin/env node
// `llmlint-test` from @llmlint/test: runs the host's prebuilt llmlint-test with
// the `llmlint` its @llmlint/cli dependency installed (whose own launcher wires
// oneharness) and that dependency's `oneharness` wired in (lib/launch.js,
// copied from npm/launch.js by npm/build.mjs).
'use strict';

const path = require('node:path');
const { launch } = require('../lib/launch.js');

launch({
  command: 'llmlint-test',
  package: '@llmlint/test',
  here: path.join(__dirname, '..'),
  dependencies: [
    { package: '@llmlint/cli', command: 'llmlint', env: 'LLMLINT_TEST_LLMLINT__BIN' },
    { package: 'oneharness-cli', from: '@llmlint/cli', command: 'oneharness', env: 'LLMLINT_TEST_JUDGE__ONEHARNESS_BIN' },
  ],
});
