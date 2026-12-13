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
// considered: publishing an older one would move npm's `latest` back. A release
// older than the package's firstNpmRelease is never dispatched: the dispatched
// jobs check out its tag, whose npm build cannot read its release's checksums.
//
// Nothing to do (no llmlint-test release, or npm already serves the newest)
// succeeds quietly; a failure to read the releases or npm fails the step, never
// reads as "already published". `gh` authenticates from GH_TOKEN.

import { spawnSync } from 'node:child_process';

import { PACKAGES, Refusal, compareReleases, fail, refuseUsage, releaseCore, served } from './packages.mjs';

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
  if (flag !== '--repo' || !/^[\w.-]+\/[\w.-]+$/.test(repo ?? '') || extra.length) refuseUsage(SCRIPT, USAGE);
  const pkg = PACKAGES.test;
  try {
    const raw = gh(['release', 'list', '--repo', repo, '--exclude-drafts', '--limit', '1000', '--json', 'tagName']);
    let listed;
    try {
      listed = JSON.parse(raw);
    } catch {
      throw new Refusal(`gh release list answered something that is not JSON: ${JSON.stringify(raw.slice(0, 200))}`);
    }
    if (!Array.isArray(listed) || !listed.every((r) => r && typeof r === 'object' && typeof r.tagName === 'string')) {
      throw new Refusal(`gh release list answered ${JSON.stringify(listed).slice(0, 200)}, not a list of releases with tag names`);
    }
    // Only the tags release-llmlint-test.yml's dispatch accepts: the prefix and
    // a plain X.Y.Z release version (no prerelease, no build metadata).
    const version = (tag) => tag.slice(pkg.tagPrefix.length);
    const releases = listed
      .map(({ tagName }) => tagName)
      .filter((tag) => tag.startsWith(pkg.tagPrefix) && releaseCore(version(tag)))
      .sort((a, b) => compareReleases(version(a), version(b)));
    const tag = releases[releases.length - 1];
    if (!tag) {
      process.stdout.write(`no ${pkg.tagPrefix}* release; nothing to dispatch.\n`);
      return;
    }
    if (compareReleases(version(tag), pkg.firstNpmRelease) < 0) {
      process.stdout.write(`${tag} predates npm publishing (its tag's npm build cannot read its release's checksums; the first is ${pkg.tagPrefix}${pkg.firstNpmRelease}); nothing to dispatch.\n`);
      return;
    }
    const spec = `${pkg.name}@${version(tag)}`;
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
