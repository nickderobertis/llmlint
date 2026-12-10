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
