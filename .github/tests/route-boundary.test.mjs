// The route decides jobs from Nx's JSON, so a malformed answer must stop it with
// the cause rather than route on a guess. Nx is a stand-in scripts/nx here,
// answering `graph` and `show projects` with the JSON each case gives it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { route } from '../ci-route.mjs';

const BASE = '0'.repeat(40);
const graph = (nodes) => JSON.stringify({ graph: { nodes } });
const project = (root) => ({ data: { root, targets: { test: {} } } });

function routeWith(graphJson, affectedJson) {
  const dir = mkdtempSync(join(process.env.ONEPIPELINE_NODE_SCRATCH_DIR ?? tmpdir(), 'route-boundary-'));
  try {
    mkdirSync(join(dir, 'scripts'));
    writeFileSync(join(dir, 'graph.json'), graphJson);
    writeFileSync(join(dir, 'affected.json'), affectedJson);
    writeFileSync(join(dir, 'scripts/nx'), '#!/usr/bin/env bash\nif [ "$1" = graph ]; then cat graph.json; else cat affected.json; fi\n', { mode: 0o755 });
    return route(dir, 'affected', BASE);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('a graph with no nodes is refused', () => {
  assert.throws(() => routeWith(JSON.stringify({ graph: {} }), '[]'), /expected a non-empty graph\.nodes object/);
});

test('a node without a root and targets is refused, naming it', () => {
  assert.throws(() => routeWith(graph({ a: { data: { root: 'a' } } }), '[]'), /project a has no root string and targets object/);
});

test('an affected answer that is not an array is refused', () => {
  assert.throws(() => routeWith(graph({ a: project('a') }), '{"a":1}'), /expected an array of project names/);
});

test('an affected project the graph does not hold is refused, naming it', () => {
  assert.throws(() => routeWith(graph({ a: project('a') }), '["a","ghost"]'), /names no project in the graph: \["ghost"\]/);
});
