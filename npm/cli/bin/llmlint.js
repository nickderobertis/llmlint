#!/usr/bin/env node
// `llmlint` from @llmlint/cli: runs the host's prebuilt llmlint with the
// `oneharness` its oneharness-cli dependency installed wired in (lib/launch.js,
// copied from npm/launch.js by npm/build.mjs).
'use strict';

const path = require('node:path');
const { launch } = require('../lib/launch.js');

launch({
  command: 'llmlint',
  package: '@llmlint/cli',
  here: path.join(__dirname, '..'),
  dependencies: [{ package: 'oneharness-cli', command: 'oneharness', env: 'LLMLINT_ONEHARNESS_BIN' }],
});
