// The route decides jobs from Nx's JSON, so a malformed answer must stop it with
// the cause rather than route on a guess. Nx is a stand-in scripts/nx here,
// answering `graph` and `show projects` with the JSON each case gives it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { memberRoot, route } from '../ci-route.mjs';

const BASE = '0'.repeat(40);
const graph = (nodes) => JSON.stringify({ graph: { nodes } });
const project = (root) => ({ data: { root, targets: { test: {} } } });

function routeWith(graphJson, affectedJson, files = {}) {
  const dir = mkdtempSync(join(process.env.ONEPIPELINE_NODE_SCRATCH_DIR ?? tmpdir(), 'route-boundary-'));
  try {
    mkdirSync(join(dir, 'scripts'));
    writeFileSync(join(dir, 'graph.json'), graphJson);
    writeFileSync(join(dir, 'affected.json'), affectedJson);
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(join(dir, path, '..'), { recursive: true });
      writeFileSync(join(dir, path), text);
    }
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

// Nx roots are `/`-separated on every platform; a member path built with the
// native separator (`ws\\tests\\e2e` on Windows) matched no project there.
test('a Cargo member maps to its Nx root with / separators, whatever separators it is given', () => {
  assert.equal(memberRoot('llmlint-test', 'tests/e2e'), 'llmlint-test/tests/e2e');
  assert.equal(memberRoot('llmlint-test', 'tests\\e2e\\'), 'llmlint-test/tests/e2e');
  assert.equal(memberRoot('tests\\nested', 'crate'), 'tests/nested/crate');
  assert.equal(memberRoot('.', '.'), '.');
  assert.equal(memberRoot('.', 'tests/e2e/'), 'tests/e2e');
});

test('deny audits a nested Cargo workspace when only its member project is affected', () => {
  const nodes = {
    ws: { data: { root: 'ws', targets: { 'supply-chain': {} } } },
    'ws-e2e': project('ws/tests/e2e'),
    other: project('other'),
  };
  // The real justfile: the route reads check-portable's tier from it.
  const justfile = readFileSync(join(import.meta.dirname, '../../justfile'), 'utf8');
  const files = { justfile, 'ws/Cargo.toml': '[workspace]\nmembers = ["tests/e2e"]\n' };
  assert.equal(routeWith(graph(nodes), '["ws-e2e"]', files).deny, 'ws');
  assert.equal(routeWith(graph(nodes), '["other"]', files).deny, '');
});

test('a workspace member inside a project tree belongs to that project, and one owned by none is refused', () => {
  const nodes = {
    ws: { data: { root: 'ws', targets: { 'supply-chain': {} } } },
    other: project('other'),
  };
  const justfile = readFileSync(join(import.meta.dirname, '../../justfile'), 'utf8');
  const files = { justfile, 'ws/Cargo.toml': '[workspace]\nmembers = [".", "helper"]\n' };
  assert.equal(routeWith(graph(nodes), '["ws"]', files).deny, 'ws');
  assert.equal(routeWith(graph(nodes), '["other"]', files).deny, '');
  // The package rooted at ws/src owns ws/src alone, never its sibling helper.
  const loose = { ...nodes, ws: { data: { root: 'ws/src', targets: { 'supply-chain': {} } } } };
  const looseFiles = { justfile, 'ws/Cargo.toml': '[workspace]\nmembers = ["helper"]\n' };
  assert.throws(() => routeWith(graph(loose), '["other"]', looseFiles), /Cargo workspace member ws\/helper \(ws\/Cargo.toml\) is no Nx project/);
});
