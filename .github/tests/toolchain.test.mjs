// A job that reaches Nx can start several cargo processes at once (run-many over
// projects, a target's parallel dependsOn builds). On a bare runner each of them
// makes rustup auto-install the toolchain rust-toolchain.toml pins, and the
// concurrent installs collide. So every such job installs that toolchain in a
// step of its own before the first step that reaches Nx.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { root, workflows } from '../workflow-graph.mjs';

// The justfile's recipes, each with its body, to follow `just <recipe>` to Nx.
const recipes = new Map();
{
  let current;
  for (const line of readFileSync(new URL('justfile', root), 'utf8').split('\n')) {
    const head = line.match(/^@?([A-Za-z0-9_-]+)\b[^:]*:(?!=)/);
    if (head) recipes.set((current = head[1]), []);
    else if (current && /^\s/.test(line)) recipes.get(current).push(line);
    else if (line.trim() && !line.startsWith('#')) current = undefined;
  }
}
const reachesNx = (text, seen = new Set()) =>
  /scripts\/nx\b/.test(text) ||
  [...text.matchAll(/\bjust\s+([A-Za-z0-9_-]+)/g)].some(([, name]) => {
    if (seen.has(name) || !recipes.has(name)) return false;
    seen.add(name);
    return reachesNx(recipes.get(name).join('\n'), seen);
  });
const installsPinned = (step) =>
  /^actions-rust-lang\/setup-rust-toolchain@/.test(step.uses ?? '') || /^\s*rustup toolchain install\s*$/m.test(step.run ?? '');

test('the justfile parse follows the recipes CI runs to Nx', () => {
  for (const name of ['check', 'check-portable', 'deps-check', 'test-release-targets', 'win-color', 'live-claude', 'bench']) assert.ok(reachesNx(`just ${name}`), `just ${name} reaches Nx`);
  for (const name of ['setup-llmlint', 'lint-llm-diff']) assert.ok(!reachesNx(`just ${name}`), `just ${name} does not reach Nx`);
});

test('every job that reaches Nx installs the pinned toolchain before it', () => {
  const reaching = [];
  const unsafe = [];
  for (const [file, doc] of Object.entries(workflows())) {
    for (const [id, job] of Object.entries(doc.jobs ?? {})) {
      const steps = job.steps ?? [];
      const first = steps.findIndex((s) => reachesNx(s.run ?? ''));
      if (first < 0) continue;
      reaching.push(`${file}/${id}`);
      const install = steps.findIndex(installsPinned);
      if (install < 0 || install > first) unsafe.push(`${file}/${id}`);
    }
  }
  assert.deepEqual(unsafe, [], 'these jobs reach Nx before installing the rust-toolchain.toml toolchain: add a `rustup toolchain install` step ahead of them');
  // The deny job audits both Cargo workspaces at once: the collision first seen.
  assert.ok(reaching.includes('ci.yml/deny'), 'ci.yml/deny is held to the order');
});

// Every job that builds llmlint compiles with the channel rust-toolchain.toml
// pins: it names no channel of its own (rustup reads the file in the checkout),
// and where a container image has to name one, that is the file's. The jobs below
// stand in for an end user's own machine, which builds with whatever stable
// rustup gives it, so they keep stock stable.
const USER_MACHINE_JOBS = new Map([
  ['ci.yml/macos', 'its install steps stand in for a user installing on a Mac'],
  ['ci.yml/install-ubuntu', 'stands in for a user installing on Linux'],
  ['ci.yml/install-windows', 'stands in for a user installing on Windows'],
  ['release.yml/verify-crate', 'installs the published crate as a user would'],
  ['release.yml/verify-ui-crate', 'installs the published llmlint-ui crate as a user would'],
  ['release-llmlint-test.yml/verify-crate', 'installs the published llmlint-test crate as a user would'],
]);
const pinnedChannel = () => {
  const toml = readFileSync(new URL('rust-toolchain.toml', root), 'utf8');
  const channel = toml.match(/^channel\s*=\s*"([^"]+)"\s*$/m)?.[1];
  assert.ok(channel, 'rust-toolchain.toml pins a channel');
  return channel;
};
// The channels a job names itself, each as `what: channel`.
const namedChannels = (job) => {
  const named = [];
  const scripts = [];
  for (const step of job.steps ?? []) {
    const uses = step.uses ?? '';
    const dtolnay = uses.match(/^dtolnay\/rust-toolchain@(.+)$/);
    if (dtolnay) named.push(`${uses}: ${step.with?.toolchain ?? dtolnay[1]}`);
    if (/^actions-rust-lang\/setup-rust-toolchain@/.test(uses) && step.with?.toolchain) named.push(`${uses} toolchain: ${step.with.toolchain}`);
    if (step.env?.RUSTUP_TOOLCHAIN) named.push(`step env RUSTUP_TOOLCHAIN: ${step.env.RUSTUP_TOOLCHAIN}`);
    scripts.push(step.run ?? '');
  }
  if (job.env?.RUSTUP_TOOLCHAIN) named.push(`job env RUSTUP_TOOLCHAIN: ${job.env.RUSTUP_TOOLCHAIN}`);
  for (const value of Object.values(job.with ?? {})) if (typeof value === 'string') scripts.push(value);
  for (const script of scripts) {
    for (const [, channel] of script.matchAll(/\brustup\s+(?:toolchain\s+install|install|default|override\s+set)\s+([^\s-][^\s]*)/g)) named.push(`rustup: ${channel}`);
    for (const [, channel] of script.matchAll(/\bcargo\s+\+(\S+)/g)) named.push(`cargo +: ${channel}`);
    for (const [, value] of script.matchAll(/\bRUSTUP_TOOLCHAIN=([^\n]+)/g)) {
      if (!/rust-toolchain\.toml/.test(value)) named.push(`RUSTUP_TOOLCHAIN=${value}`);
    }
  }
  return named;
};
const rustImage = (job) => {
  const image = job.container?.image ?? job.container ?? job.with?.container;
  return typeof image === 'string' ? image.match(/^rust:([^-]+)(?:-|$)/)?.[1] : undefined;
};

test('every job that builds llmlint takes its Rust channel from rust-toolchain.toml', () => {
  const channel = pinnedChannel();
  const drift = [];
  const imaged = [];
  const userMachine = [];
  for (const [file, doc] of Object.entries(workflows())) {
    for (const [id, job] of Object.entries(doc.jobs ?? {})) {
      const key = `${file}/${id}`;
      const named = namedChannels(job);
      if (USER_MACHINE_JOBS.has(key)) {
        userMachine.push(key);
        const offStock = named.filter((n) => !/: stable$/.test(n));
        if (offStock.length) drift.push(`${key} (a user's machine) names ${offStock.join(', ')} rather than stock stable`);
        continue;
      }
      if (named.length) drift.push(`${key} names its own channel: ${named.join(', ')}`);
      const image = rustImage(job);
      if (image !== undefined) {
        imaged.push(key);
        if (image !== channel) drift.push(`${key} builds in rust:${image}, not rust-toolchain.toml's ${channel}`);
      }
    }
  }
  assert.deepEqual(drift, [], 'install the toolchain with `rustup toolchain install` (or setup-rust-toolchain with no toolchain input), and name a container image or RUSTUP_TOOLCHAIN from rust-toolchain.toml');
  assert.deepEqual(userMachine.sort(), [...USER_MACHINE_JOBS.keys()].sort(), 'every user-machine exception names a job that exists');
  assert.ok(imaged.includes('visual-docs.yml/visual-docs'), 'the visual-docs capture image is held to the pin');
});
