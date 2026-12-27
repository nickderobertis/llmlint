// What the affected tier selects for a changed file, over this checkout's real
// Nx graph (scripts/nx show projects --affected --files). Each list is exact, so
// an edit to a project definition or nx.json that widens or narrows a selection
// fails here until the change is deliberate and the list moves with it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { root } from '../workflow-graph.mjs';

const repo = fileURLToPath(root);
const nx = (...args) => execFileSync('bash', ['scripts/nx', ...args], { cwd: repo, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'pipe'] });
const selects = (file) => JSON.parse(nx('show', 'projects', '--affected', `--files=${file}`, '--json')).sort();
// Its own, and the UI's two suites, which drive the built llmlint-test.
const UI_SUITES = ['llmlint-ui-api', 'llmlint-ui-explorer-e2e'];
const TEST_PROJECTS = ['llmlint-test', 'llmlint-test-e2e', 'llmlint-test-history-scale', 'llmlint-test-live', 'llmlint-test-packaging', 'llmlint-test-sdks-conformance', 'llmlint-test-sdks-packaging', ...UI_SUITES];

test('a change only under llmlint-test/ selects exactly its own projects and the suites that drive it', () => {
  for (const file of ['llmlint-test/src/lib.rs', 'llmlint-test/src/main.rs']) {
    assert.deepEqual(selects(file), TEST_PROJECTS, file);
  }
});

// llmlint-test's release PR changes the first three of these files. They select its own
// projects and the release proofs that read its release configuration (with
// shell-coverage, which merges their shell records, and the npm-packaging projects, whose tooling
// stamps the npm packages' version and floor from the manifests, and its own wheel SDK,
// which is stamped the same way), never
// llmlint, its suites or its native packaging: the release PR of one package
// does not re-test the other.
const RELEASE_READERS = {
  'llmlint-test/Cargo.toml': ['ci-workflows', 'llmlint-test-sdk-python', 'npm-packaging', 'npm-packaging-e2e', 'release-plz', 'release-targets', 'shell-coverage'],
  'llmlint-test/Cargo.lock': ['release-plz'],
  'llmlint-test/CHANGELOG.md': ['ci-workflows', 'release-plz', 'shell-coverage'],
  'llmlint-test/release-plz.toml': ['ci-workflows', 'release-plz', 'release-targets', 'shell-coverage'],
  'llmlint-test/pyproject.toml': ['npm-packaging', 'npm-packaging-e2e', 'release-targets', 'shell-coverage'],
};
test("llmlint-test's release files select its projects and the release proofs that read them, nothing of llmlint", () => {
  for (const [file, readers] of Object.entries(RELEASE_READERS)) {
    const selected = selects(file);
    assert.deepEqual(selected, [...TEST_PROJECTS, ...readers].sort(), file);
    for (const p of ['llmlint', 'llmlint-e2e', 'release-packaging', 'coverage']) assert.ok(!selected.includes(p), `${file} selects ${p}`);
  }
});

test('a src change selects llmlint and its dependents, the llmlint-test e2e suite among them, but not llmlint-test', () => {
  assert.deepEqual(selects('src/main.rs'), [
    'bench', 'coverage', 'fingerprint-version', 'history-scale', 'live', 'llmlint', 'llmlint-e2e', 'llmlint-e2e-released', 'llmlint-mock-oneharness',
    'llmlint-test-e2e', 'llmlint-test-history-scale', 'llmlint-test-sdks-conformance', 'llmlint-test-sdks-packaging', 'llmlint-ui', 'llmlint-ui-api', 'llmlint-ui-explorer-e2e', 'llmlint-ui-packaging', 'oneharness-report', 'real-oneharness', 'release-packaging', 'release-targets', 'repo-tooling', 'screenshots', 'sdks-conformance', 'sdks-packaging', 'shell-coverage', 'win-color',
  ]);
});

// The real release-plz journeys sit behind their own inputs: the release
// configuration, manifests, changelogs and the pin they run. Source, script
// and other workflow edits never run them, nor does the installer, whose
// journeys are ci-workflows': the shell coverage gate never reaches them.
test('the real release-plz journeys run only for the release files they read', () => {
  for (const file of ['release-plz.toml', 'llmlint-test/release-plz.toml', 'Cargo.lock', 'CHANGELOG.md',
    '.github/workflows/release-plz.yml', 'tests/release-plz/release_plz.rs']) {
    assert.ok(selects(file).includes('release-plz'), `${file} selects release-plz`);
  }
  for (const file of ['src/main.rs', 'llmlint-test/src/lib.rs', 'scripts/install.sh', 'scripts/setup-lib.sh',
    '.github/workflows/ci.yml', '.github/workflows/release.yml', '.github/scripts/ci-gate.sh', '.github/tests/release.rs', 'justfile',
    '.github/scripts/install-release-plz.sh', 'tools/shell/shell.sh', 'tools/coverage/shcov.sh']) {
    assert.ok(!selects(file).includes('release-plz'), `${file} selects release-plz`);
  }
});

// The npm journeys (tests/npm-packaging) drive the npm tooling, launchers and
// package templates, and build real binaries only in their own e2e target: a
// source edit to either crate never selects them, and an edit to what they
// drive always does.
test('npm packaging runs for its tooling, launcher and templates, never for crate source', () => {
  for (const file of ['src/main.rs', 'src/domain/mod.rs', 'llmlint-test/src/lib.rs', 'llmlint-test/src/main.rs']) {
    assert.ok(!selects(file).includes('npm-packaging'), `${file} selects npm-packaging`);
  }
  for (const file of ['npm/build.mjs', 'npm/publish.mjs', 'npm/verify.mjs', 'npm/pending.mjs', 'npm/packages.mjs', 'npm/launch.js',
    'npm/cli/package.json', 'npm/test/package.json', 'npm/cli/bin/llmlint.js', 'npm/test/bin/llmlint-test.js',
    'tests/npm-packaging/registry.mjs']) {
    assert.ok(selects(file).includes('npm-packaging'), `${file} selects npm-packaging`);
  }
  // The real-binary journey is its own project, so the offline test never
  // depends on it, and it too runs for the tooling and never for crate source.
  for (const file of ['src/main.rs', 'src/domain/mod.rs', 'llmlint-test/src/lib.rs', 'llmlint-test/src/main.rs']) {
    assert.ok(!selects(file).includes('npm-packaging-e2e'), `${file} selects npm-packaging-e2e`);
  }
  for (const file of ['npm/build.mjs', 'npm/launch.js', 'tests/npm-packaging/registry.mjs', 'tests/npm-packaging-e2e/real.test.mjs', 'llmlint-test/oneharness-version']) {
    assert.ok(selects(file).includes('npm-packaging-e2e'), `${file} selects npm-packaging-e2e`);
  }
  assert.ok(!selects('tests/npm-packaging-e2e/real.test.mjs').includes('npm-packaging'), 'the real-binary journey selects the offline npm-packaging');
  const test = JSON.parse(nx('show', 'project', 'npm-packaging', '--json')).targets.test;
  assert.ok(test && !(test.dependsOn ?? []).length, 'npm-packaging:test stands alone, depending on no target');
  assert.ok(JSON.parse(nx('show', 'project', 'npm-packaging-e2e', '--json')).targets.test, 'npm-packaging-e2e declares test');
  for (const p of ['llmlint', 'llmlint-test', 'llmlint-e2e']) assert.ok(!selects('npm/build.mjs').includes(p), `npm/build.mjs selects ${p}`);
});

// An SDK is held to the built llmlint, packed, and declared, and never reaches the
// crate, its suites or llmlint-test's; llmlint's reaches the one suite that joins the
// two tools. The parts both tools' SDKs share reach the other's package too.
test('an SDK change selects the SDK, the suites that ask and pack it, and nothing of the crate', () => {
  assert.deepEqual(selects('sdks/python/llmlint_sdk/client.py'), ['llmlint-test-sdks-conformance', 'release-targets', 'sdk-python', 'sdks-conformance', 'sdks-packaging', 'shell-coverage']);
  assert.deepEqual(selects('sdks/typescript/src/client.ts'), ['llmlint-test-sdks-conformance', 'llmlint-ui-explorer-e2e', 'release-targets', 'sdk-typescript', 'sdks-conformance', 'sdks-packaging', 'shell-coverage', 'ui', 'ui-e2e', 'ui-explorer', 'ui-fixtures']);
  assert.deepEqual(selects('tests/sdks/cases.ts'), ['sdks-conformance']);
  const own=['llmlint-test-sdks-conformance', 'llmlint-test-sdks-packaging'];
  assert.deepEqual(selects('llmlint-test/sdks/python/llmlint_test_sdk/client.py'), ['llmlint-test-sdk-python', ...own]);
  assert.deepEqual(selects('llmlint-test/sdks/typescript/src/client.ts'), ['llmlint-test-sdk-typescript', ...own, 'llmlint-ui-explorer-e2e', 'ui', 'ui-e2e', 'ui-explorer', 'ui-fixtures']);
  assert.deepEqual(selects('llmlint-test/tests/sdks/cases.ts'), ['llmlint-test-sdks-conformance']);
  for (const file of ['sdks/python/llmlint_sdk/client.py', 'sdks/typescript/src/client.ts', 'tools/python/sdk_tools/program.py', 'tools/typescript/src/program.ts', 'uv.lock']) {
    for (const p of ['llmlint', 'llmlint-e2e', 'llmlint-test', 'coverage']) assert.ok(!selects(file).includes(p), `${file} selects ${p}`);
  }
});

// The UI is on the far side of both tools: what a component, the page or the server
// changes compiles and runs nothing of theirs.
test('a change to the UI selects its own projects and the release proofs, and nothing of either tool', () => {
  const own = (file) => selects(file).filter((p) => !['release-targets', 'npm-packaging', 'shell-coverage'].includes(p));
  assert.deepEqual(own('llmlint-ui/packages/ui/src/runs/run-list.tsx'), ['llmlint-ui', 'llmlint-ui-api', 'llmlint-ui-explorer-e2e', 'llmlint-ui-packaging', 'ui', 'ui-e2e', 'ui-explorer']);
  assert.deepEqual(own('llmlint-ui/apps/explorer/src/main.tsx'), ['llmlint-ui', 'llmlint-ui-api', 'llmlint-ui-explorer-e2e', 'llmlint-ui-packaging', 'ui-explorer']);
  assert.deepEqual(own('llmlint-ui/src/api.rs'), ['llmlint-ui', 'llmlint-ui-api', 'llmlint-ui-explorer-e2e', 'llmlint-ui-packaging']);
  assert.deepEqual(own('llmlint-ui/apps/explorer-e2e/tests/storage.spec.ts'), ['llmlint-ui-explorer-e2e']);
});

test('a docs change selects nothing, so neither llmlint-test project', () => {
  assert.deepEqual(selects('docs/design/interactive-progress.md'), []);
});

test('a root file nothing reads selects nothing', () => {
  assert.deepEqual(selects('unread-root-file.txt'), []);
});

// Resolve a target's inputs to the literal workspace paths they name.
function literalInputs(project, inputs, named) {
  const out = [];
  for (const input of inputs ?? ['default']) {
    if (typeof input !== 'string' || input.startsWith('^') || input.startsWith('!')) continue;
    if (input.startsWith('{')) { out.push(input); continue; }
    const definition = project.namedInputs?.[input] ?? named[input];
    assert.ok(definition, `${project.name}: unknown named input ${input}`);
    out.push(...literalInputs(project, definition, named));
  }
  return out;
}

test('a justfile change selects exactly the projects that read it, each declaring it as an input', () => {
  const selected = selects('justfile');
  assert.deepEqual(selected, [
    'ci-workflows', 'github-workflows', 'llmlint-e2e-released', 'llmlint-ui-api', 'llmlint-ui-explorer-e2e', 'oneharness-report', 'real-oneharness', 'repo-tooling', 'screenshots', 'shell-coverage', 'shell-tools',
  ]);
  for (const p of ['llmlint', 'llmlint-e2e', ...TEST_PROJECTS.filter((own) => !UI_SUITES.includes(own))]) assert.ok(!selected.includes(p), `the justfile selects ${p}`);
  const named = JSON.parse(readFileSync(new URL('nx.json', root), 'utf8')).namedInputs;
  const nodes = JSON.parse(nx('graph', '--file=stdout')).graph.nodes;
  const declares = (name) => {
    const project = { name, namedInputs: JSON.parse(readFileSync(new URL(`${nodes[name].data.root}/project.json`, root), 'utf8')).namedInputs };
    return Object.values(nodes[name].data.targets).some((target) => literalInputs(project, target.inputs, named).includes('{workspaceRoot}/justfile'));
  };
  // A reader declares the justfile; the only other way in is a target whose
  // dependsOn runs a reader's target (shell-coverage merges the records of the
  // readers' re-run tests). Selection through a bare project edge is not reading.
  const runsAReader = (name) => Object.values(nodes[name].data.targets).some((target) => (target.dependsOn ?? []).some((dep) => typeof dep === 'object' && (dep.projects ?? []).some((p) => p.startsWith('tag:') ? selected.some((s) => s !== name && declares(s) && nodes[s].data.tags?.includes(p.slice(4))) : declares(p))));
  for (const name of selected) assert.ok(declares(name) || runsAReader(name), `${name} is selected by the justfile but neither declares it nor runs a target that does`);
});
