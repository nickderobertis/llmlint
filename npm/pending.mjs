#!/usr/bin/env node
// The recovery for an llmlint-test release whose npm publish waited on
// @llmlint/cli and ended without publishing (publish.mjs):
//
//   node npm/pending.mjs --repo <owner/name>
//
// release.yml runs this after its verify-npm job proves @llmlint/cli is on npm.
// It reads the repository's published releases (`gh release list`), takes the
// newest `llmlint-test-v<version>` by version, and when npm does not serve
// @llmlint/test at that version, dispatches release-llmlint-test.yml for its tag
// (`gh workflow run … -f tag=<tag>`), whose npm build, publish and verify jobs
// then publish it from that release's own archives. Only the newest release is
// considered: publishing an older one would move npm's `latest` back.
//
// Nothing to do (no llmlint-test release, or npm already serves the newest)
// succeeds quietly; a failure to read the releases or npm fails the step, never
// reads as "already published". `gh` authenticates from GH_TOKEN.

import { spawnSync } from 'node:child_process';

import { PACKAGES, Refusal, compareVersions, fail, isVersion, served } from './packages.mjs';

const SCRIPT = 'npm-pending';
const USAGE = 'usage: node npm/pending.mjs --repo <owner/name>';
const WORKFLOW = 'release-llmlint-test.yml';

function gh(args) {
  const result = spawnSync('gh', args, { encoding: 'utf8', maxBuffer: 64 << 20 });
  if (result.error || result.status !== 0) {
    throw new Refusal(`gh ${args.join(' ')} failed: ${(result.stderr || result.error?.message || '').trim()}`);
  }
  return result.stdout;
}

function main(argv) {
  const [flag, repo, ...extra] = argv;
  if (flag !== '--repo' || !/^[\w.-]+\/[\w.-]+$/.test(repo ?? '') || extra.length) fail(SCRIPT, USAGE);
  const pkg = PACKAGES.test;
  try {
    const listed = JSON.parse(gh(['release', 'list', '--repo', repo, '--exclude-drafts', '--limit', '1000', '--json', 'tagName']));
    const releases = listed
      .map(({ tagName }) => tagName)
      .filter((tag) => tag.startsWith(pkg.tagPrefix) && isVersion(tag.slice(pkg.tagPrefix.length)))
      .sort((a, b) => compareVersions(a.slice(pkg.tagPrefix.length), b.slice(pkg.tagPrefix.length)));
    const tag = releases[releases.length - 1];
    if (!tag) {
      process.stdout.write(`no ${pkg.tagPrefix}* release; nothing to dispatch.\n`);
      return;
    }
    const spec = `${pkg.name}@${tag.slice(pkg.tagPrefix.length)}`;
    if (served(spec)) {
      process.stdout.write(`${spec} (${tag}) is already on npm; nothing to dispatch.\n`);
      return;
    }
    gh(['workflow', 'run', WORKFLOW, '--repo', repo, '-f', `tag=${tag}`]);
    process.stdout.write(`npm lacks ${spec}: dispatched ${WORKFLOW} for ${tag}.\n`);
  } catch (error) {
    if (error instanceof Refusal) fail(SCRIPT, error.message);
    throw error;
  }
}

main(process.argv.slice(2));
