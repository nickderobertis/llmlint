// PR routing, end to end: a change is committed to a scratch copy of this
// checkout, ci.yml's real policy steps (classify, tier, route) run over it, the
// workflow graph evaluates every job's `if:` with their outputs, and each job
// that runs has its commands executed — `just check`, `just check-portable`,
// `just deps-check` through the real justfile — with scripts/nx recording the Nx
// invocation, which the real Nx then expands into the task graph it would run.
// What is asserted is what runs, what is skipped, and which Nx tasks are reached.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, copyFileSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, renameSync, rmSync, symlinkSync, writeFileSync, existsSync } from 'node:fs';
import { delimiter, dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { graph, workflows, root, resolve, expression } from '../workflow-graph.mjs';
import { policyOutputs, stepOutputs } from '../workflow-outputs.mjs';

const repo = fileURLToPath(root);
const gitEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
const contexts = [...readFileSync(new URL('./workflows.rs', import.meta.url), 'utf8').match(/const PR_CONTEXTS:[\s\S]*?= &\[([\s\S]*?)\];/)[1].matchAll(/"([^"\n]+)"/g)].map((m) => m[1]);
const GATE_STEP = 'Gate (fmt + shfmt, clippy + shellcheck + boundaries, workflow lint, build, tests + Rust and shell coverage, docs)';
// The UI's two suites, which drive the built llmlint-test.
const UI_SUITES = ['llmlint-ui-api', 'llmlint-ui-explorer-e2e'];
const TEST_PROJECTS = ['llmlint-test', 'llmlint-test-e2e', 'llmlint-test-history-scale', 'llmlint-test-live', 'llmlint-test-packaging', 'llmlint-test-sdks-conformance', 'llmlint-test-sdks-packaging'];

// Jobs that run on a pull request whatever the change selects, each with why. A
// job missing here that runs when the change selects no project fails the test:
// visual-docs is the one PR job not routed by the affected graph (AGENTS.md
// records why); the rest route themselves by the diff or are the routing itself.
const UNROUTED = {
  'visual-docs.yml': 'the named exception: screencomp publishes a gallery for every PR head and cannot skip capture yet',
};
const NOT_FILE_WORK = {
  'ci.yml/policy': 'the router itself',
  'live.yml/route': 'the router itself (the same steps as ci.yml policy)',
  'win-color.yml/route': 'the router itself (the same steps as ci.yml policy)',
  'ci.yml/cross-macos': 'a carrier: reads the routed Mac lane result on an ubuntu runner',
  'ci.yml/install-macos': 'a carrier: reads the routed Mac lane result on an ubuntu runner',
  'ci.yml/pr-title': 'judges the PR title, not files',
  'ci.yml/llmlint': 'judges only the changed files (`--diff`), so it routes itself by the diff',
  'ci.yml/budget-results': 'collects what gate uploaded, running no budget command (policy.test.mjs holds it)',
  'notignored.yml/suppressions': 'comments the suppressions the diff adds, so it routes itself by the diff',
};

// One file of the checkout into the scratch copy: a symlink stays a symlink
// where the platform can create one, else its target's content is copied, as
// Git for Windows checks one out without symlink support. A file listed by
// `ls-files -c` but deleted from the worktree is skipped, as tar would refuse it.
function copyEntry(from, to) {
  let stat;
  try { stat = lstatSync(from); } catch (e) { if (e.code === 'ENOENT') return; throw e; }
  mkdirSync(dirname(to), { recursive: true });
  if (stat.isSymbolicLink()) {
    try { return symlinkSync(readlinkSync(from), to); } catch (e) { if (e.code !== 'EPERM') throw e; }
  }
  copyFileSync(from, to);
}

// `bin` ahead of the caller's PATH, under whatever case the platform keys it by
// (`Path` on Windows, where a second `PATH` key would leave which one wins to
// chance), joined with the platform's delimiter: Git Bash converts a Windows
// `;` list on start, and a `:` join of a `C:\...` entry would break it.
function withPath(env, bin) {
  const key = Object.keys(env).find((k) => k.toUpperCase() === 'PATH') ?? 'PATH';
  const rest = Object.fromEntries(Object.entries(env).filter(([k]) => k.toUpperCase() !== 'PATH'));
  return { ...rest, [key]: `${bin}${delimiter}${env[key] ?? ''}` };
}

let dir;
const git = (...args) => execFileSync('git', args, { cwd: dir, env: gitEnv, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
let baseSha;
const docs = workflows();

before(() => {
  dir = mkdtempSync(join(process.env.ONEPIPELINE_NODE_SCRATCH_DIR ?? tmpdir(), 'routing-'));
  // This checkout's tracked and unignored files: the graph under test is the one
  // being edited, committed or not.
  // Copied with Node's fs calls, which take native paths on every platform (Git
  // Bash's tar cannot open a `C:\...` destination on Windows).
  const files = execFileSync('git', ['ls-files', '-co', '--exclude-standard', '-z'], { cwd: repo, env: gitEnv, encoding: 'utf8' }).split('\0').filter(Boolean);
  for (const file of files) copyEntry(join(repo, file), join(dir, file));
  // A junction on Windows (no privilege needed); the type is ignored elsewhere.
  symlinkSync(join(repo, 'node_modules'), join(dir, 'node_modules'), 'junction');
  // The recording scripts/nx is part of the base commit, so it is no change of
  // its own: with NX_LOG set it records its arguments, else it is the real one.
  renameSync(join(dir, 'scripts/nx'), join(dir, 'scripts/nx.real'));
  writeFileSync(join(dir, 'scripts/nx'), '#!/usr/bin/env bash\nset -euo pipefail\nif [ -n "${NX_LOG:-}" ]; then printf \'%s\\n\' "$(jq -cn \'$ARGS.positional\' --args -- "$@")" >>"$NX_LOG"; exit 0; fi\nexec bash "$(dirname "$0")/nx.real" "$@"\n', { mode: 0o755 });
  git('init', '-q', '-b', 'main'); git('config', 'user.email', 'routing@example.com'); git('config', 'user.name', 'Routing');
  git('add', '-A'); git('commit', '-qm', 'base');
  baseSha = git('rev-parse', 'HEAD');
  git('update-ref', 'refs/remotes/origin/main', baseSha);
});
after(() => rmSync(dir, { recursive: true, force: true }));

function change(name, edit) {
  git('checkout', '-q', '-B', name, baseSha);
  edit();
  git('add', '-A'); git('commit', '-qm', name);
  return git('diff', '--name-only', baseSha, 'HEAD').split(/\r?\n/).filter(Boolean);
}
const append = (path, text) => appendFileSync(join(dir, path), text);

const prEvent = (branch) => ({ action: 'synchronize', pull_request: { title: 'feat: change', head: { ref: branch, sha: git('rev-parse', 'HEAD'), repo: { full_name: 'nickderobertis/llmlint' } }, base: { ref: 'main', sha: baseSha, repo: { full_name: 'nickderobertis/llmlint' } } } });

// Run steps of a job as Actions would: env resolved against the step outputs so
// far, the run block under bash with GITHUB_OUTPUT.
function runPolicy(scenario) {
  const job = docs['ci.yml'].jobs.policy;
  const eventPath = join(dir, '..', `${scenario.id}-event.json`);
  writeFileSync(eventPath, JSON.stringify(scenario.event));
  const steps = {};
  for (const id of ['tier', 'route']) {
    const step = job.steps.find((s) => s.id === id);
    const ctx = { github: { event_name: scenario.eventName, event: scenario.event }, steps };
    const env = Object.fromEntries(Object.entries(step.env ?? {}).map(([k, v]) => [k, String(resolve(v, ctx))]));
    steps[id] = { outputs: stepOutputs(step, { ...env, GITHUB_EVENT_NAME: scenario.eventName, GITHUB_EVENT_PATH: eventPath }, dir) };
  }
  rmSync(eventPath);
  return Object.fromEntries(Object.entries(steps).map(([id, s]) => [id, s.outputs]));
}

// Execute one job step's run block with the recording Nx; return the Nx tasks each
// recorded invocation reaches (the real Nx's task graph for exactly those arguments).
function nxTasks(row, stepName, extraEnv = {}) {
  const index = row.steps.findIndex((s) => s.name === stepName);
  assert.ok(index >= 0, `${row.job} has a step ${stepName}`);
  const step = row.steps[index];
  // The job's earlier output-producing steps (its own tier choice) run first.
  const ctx = { ...row.context, steps: {} };
  const eventPath = join(dir, '..', `event-${process.pid}.json`);
  writeFileSync(eventPath, JSON.stringify(row.context.github.event));
  for (const earlier of row.steps.slice(0, index).filter((s) => s.id && s.run)) {
    const env = Object.fromEntries(Object.entries(earlier.env ?? {}).map(([k, v]) => [k, String(resolve(v, ctx))]));
    ctx.steps[earlier.id] = { outputs: stepOutputs(earlier, { ...env, GITHUB_EVENT_NAME: row.context.github.event_name, GITHUB_EVENT_PATH: eventPath }, dir) };
  }
  rmSync(eventPath);
  if (ctx.steps.tier) assert.equal(ctx.steps.tier.outputs.head, '', 'no release-PR checkout in these scenarios');
  const env = Object.fromEntries(Object.entries(step.env ?? {}).map(([k, v]) => [k, String(resolve(v, ctx))]));
  const log = join(dir, '..', `nx-${process.pid}.log`);
  rmSync(log, { force: true });
  const { bin, ...rest } = extraEnv;
  const runEnv = { ...gitEnv, ...env, ...rest, NX_LOG: log };
  const run = spawnSync('bash', ['-euo', 'pipefail', '-c', step.run], { cwd: dir, encoding: 'utf8', env: bin ? withPath(runEnv, bin) : runEnv });
  assert.equal(run.status, 0, `${row.job} / ${stepName}: ${run.stderr}`);
  const calls = readFileSync(log, 'utf8').trim().split(/\r?\n/).map((l) => JSON.parse(l));
  rmSync(log);
  const tasks = new Set();
  for (const args of calls) {
    const out = execFileSync('bash', ['scripts/nx.real', ...args, '--graph=stdout'], { cwd: dir, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'pipe'] });
    for (const id of Object.keys(JSON.parse(out).tasks.tasks)) tasks.add(id);
  }
  return { calls, tasks: [...tasks].sort() };
}

const stepRuns = (row, name) => {
  const step = row.steps.find((s) => s.name === name || s.uses?.startsWith(name));
  assert.ok(step, `${row.job} has ${name}`);
  return !step.if || !!expression(step.if, row.context);
};

function carrierPasses(row) {
  const step = row.steps.find((s) => s.run);
  const needs = Object.fromEntries(Object.entries(row.context.needs).map(([k, v]) => [k, { result: v.result, outputs: v.outputs }]));
  const run = spawnSync('bash', ['-euo', 'pipefail', '-c', step.run], { cwd: repo, encoding: 'utf8', env: { ...process.env, NEEDS_JSON: JSON.stringify(needs) } });
  assert.equal(run.status, 0, `${row.name}: ${run.stderr}`);
  return run.stdout;
}

function scenarioFor(name, paths, eventName = 'pull_request') {
  const event = eventName === 'pull_request' ? prEvent(`feature/${name}`) : { inputs: { macos_diagnostic: false } };
  const scenario = { id: name, eventName, event, paths, base: baseSha, head: 'HEAD', cwd: dir };
  scenario.policyOutputs = policyOutputs(docs['ci.yml'], scenario, dir);
  scenario.routeSteps = runPolicy(scenario);
  const rows = graph(scenario, docs);
  const job = (id, workflow = 'ci.yml') => rows.find((r) => r.workflow === workflow && r.job === id);
  return { scenario, rows, job, ran: (id) => job(id).result === 'success' };
}

function assertReportsEveryContext({ rows, scenario }) {
  for (const ctx of contexts) assert.equal(rows.filter((r) => r.name === ctx).length, 1, `${scenario.id}: ${ctx} reported once`);
  for (const ctx of ['cross (macos-latest)', 'install (macos-latest)']) carrierPasses(rows.find((r) => r.name === ctx));
}

const neverLive = (tasks) => assert.ok(!tasks.includes('llmlint-test-live:live') && !tasks.some((t) => t.endsWith(':live')), `a paid live target is reached: ${tasks}`);

test('an llmlint-test-only change runs its suites and the UI\'s over it, its cross builds, its packaging journey and its audit, and nothing of llmlint', () => {
  const paths = change('only-llmlint-test', () => append('llmlint-test/src/lib.rs', '\n// routing probe\n'));
  const s = scenarioFor('only-llmlint-test', paths);
  assertReportsEveryContext(s);
  assert.deepEqual(JSON.parse(s.scenario.routeSteps.route.projects), [...TEST_PROJECTS, ...UI_SUITES].sort());
  assert.equal(s.scenario.routeSteps.tier.tier, 'affected', 'no full-gate-tier work');

  const gate = nxTasks(s.job('gate'), GATE_STEP);
  assert.ok(gate.calls.every((c) => c[0] === 'affected'), JSON.stringify(gate.calls));
  for (const t of ['llmlint-test:test', 'llmlint-test-e2e:test', 'llmlint-test-live:test', 'llmlint-test:budgets', 'llmlint-test-e2e:coverage', 'llmlint-test-sdks-conformance:test', 'llmlint-test-sdks-packaging:test']) assert.ok(gate.tasks.includes(t), `gate runs ${t}: ${gate.tasks}`);
  // The suites drive the built llmlint, mock harness, SDKs (llmlint's Rust driver among
  // them), server and page; nothing else of llmlint runs.
  const foreign = gate.tasks.filter((t) => ![...TEST_PROJECTS, ...UI_SUITES].includes(t.split(':')[0]));
  for (const t of ['llmlint-mock-oneharness:build', 'llmlint-test-sdk-python:build', 'llmlint-test-sdk-typescript:build', 'llmlint:build', 'llmlint-ui:build', 'sdks-conformance:build']) assert.ok(foreign.includes(t), `gate runs ${t}: ${foreign}`);
  assert.deepEqual(foreign.filter((t) => !/:(build|typecheck)$/.test(t)), []);
  neverLive(gate.tasks);

  for (const [id, step] of [['cross-windows', 'Portable gate (format, clippy + boundaries, tests uninstrumented)'], ['macos', 'Portable gate (format, clippy + boundaries, tests uninstrumented)']]) {
    assert.ok(s.ran(id), `${id} runs`);
    const portable = nxTasks(s.job(id), step);
    assert.ok(portable.tasks.includes('llmlint-test:test') && portable.tasks.includes('llmlint-test-e2e:test'), `${id}: ${portable.tasks}`);
    assert.ok(portable.tasks.every((t) => [...TEST_PROJECTS, 'llmlint-ui-api'].includes(t.split(':')[0]) || t.endsWith(':build')), `${id}: no llmlint cross work: ${portable.tasks}`);
    neverLive(portable.tasks);
  }
  // The Mac lane runs the portable gate and llmlint-test's packaging journey,
  // never llmlint's: no llmlint packaging, install or live proof.
  const mac = s.job('macos');
  assert.ok(stepRuns(mac, 'Native release packaging (Darwin)'), 'macos runs the packaging step');
  const packaging = nxTasks(mac, 'Native release packaging (Darwin)');
  assert.ok(packaging.calls.every((c) => c[0] === 'affected'), JSON.stringify(packaging.calls));
  assert.deepEqual(packaging.tasks, ['llmlint-test-packaging:packaging']);
  for (const name of ['Install (recommended end-user method)', 'Live e2e against the real claude-code harness']) assert.equal(stepRuns(mac, name), false, `macos skips ${name}`);
  for (const id of ['install-ubuntu', 'install-windows']) assert.equal(s.job(id).result, 'skipped', `${id} skipped`);

  assert.ok(s.ran('deny'));
  const deny = nxTasks(s.job('deny'), 'Supply chain of the routed Cargo workspaces', { bin: stubDenyTools() });
  // llmlint-ui's too, a member of whose workspace drives llmlint-test; never llmlint's own.
  assert.deepEqual(deny.tasks, ['llmlint-test:supply-chain', 'llmlint-ui:supply-chain'], 'deny audits those two lockfiles');

  // The judged job reviews only the changed files.
  assert.ok(s.ran('llmlint'));
  const judged = s.job('llmlint').steps.find((st) => st.name === 'Lint changed files').run;
  const recipe = execFileSync('bash', ['-c', `just --dry-run ${judged.replace(/^just /, '')} 2>&1`], { cwd: dir, encoding: 'utf8' });
  assert.match(recipe, /llmlint --diff --diff-base "origin\/main"/);
});

// deps-check refuses to run without the two tools on PATH; the recording Nx never
// reaches them, so stand-ins that only satisfy `command -v` suffice.
function stubDenyTools() {
  const bin = join(dir, '..', 'deny-bin');
  if (!existsSync(bin)) {
    mkdirSync(bin, { recursive: true });
    for (const tool of ['cargo-deny', 'cargo-machete']) writeFileSync(join(bin, tool), '#!/bin/sh\nexit 97\n', { mode: 0o755 });
  }
  return bin;
}

test('every workflow router runs the same tier and route steps as ci.yml policy', () => {
  const steps = (job) => job.steps.filter((s) => ['tier', 'route'].includes(s.id)).map(({ id, env, run }) => ({ id, env, run }));
  const policy = steps(docs['ci.yml'].jobs.policy);
  assert.equal(policy.length, 2);
  for (const file of ['live.yml', 'win-color.yml']) assert.deepEqual(steps(docs[file].jobs.route), policy, `${file} routes as ci.yml does`);
});

test('a docs-only change runs no llmlint-test job and no project work, and every required check still reports', () => {
  const paths = change('docs-only', () => append('docs/design/interactive-progress.md', '\nRouting probe.\n'));
  const s = scenarioFor('docs-only', paths);
  assertReportsEveryContext(s);
  assert.deepEqual(JSON.parse(s.scenario.routeSteps.route.projects), []);
  for (const id of ['gate', 'macos', 'cross-windows', 'install-ubuntu', 'install-windows', 'deny']) assert.equal(s.job(id).result, 'skipped', `${id} skipped`);
  // What still runs is exactly the named exception and the jobs that are not file work.
  const running = s.rows.filter((r) => r.result === 'success');
  for (const row of running) {
    const key = `${row.workflow}/${row.job}`;
    assert.ok(UNROUTED[row.workflow] || NOT_FILE_WORK[key], `${key} runs on a change that selects no project: route it, or name it as an exception`);
  }
  assert.ok(running.some((r) => r.workflow === 'visual-docs.yml'), 'visual-docs runs on every PR, the named exception');
  assert.deepEqual(Object.keys(UNROUTED), ['visual-docs.yml'], 'visual-docs is the one unrouted exception');
});

// The reverse of the llmlint-test-only isolation above: a change to llmlint's
// own sources selects neither llmlint-test nor llmlint-test-live, and no
// llmlint-test-only job. Two selections are deliberate exceptions:
// - llmlint-test-e2e runs, because its journeys drive the workspace-built
//   llmlint and read its report's `warnings` array, the contract between the two
//   programs; without the edge an llmlint change could break it unseen.
// - deny audits llmlint-test's Cargo workspace, because llmlint-test-e2e is a
//   member of it, and a nested workspace is audited when any member is affected
//   (route-boundary.test.mjs).
test('a src change still runs llmlint cross and install, and the llmlint-test-e2e suite in the gate', () => {
  const paths = change('src', () => append('src/main.rs', '\n// routing probe\n'));
  const s = scenarioFor('src', paths);
  assertReportsEveryContext(s);
  const gate = nxTasks(s.job('gate'), GATE_STEP);
  for (const t of ['llmlint:test', 'llmlint-e2e:test', 'llmlint-test-e2e:test']) assert.ok(gate.tasks.includes(t), `gate runs ${t}`);
  assert.ok(!gate.tasks.includes('llmlint-test:test'), 'the llmlint-test package itself is not re-tested');
  neverLive(gate.tasks);
  for (const id of ['cross-windows', 'macos', 'install-ubuntu', 'install-windows']) assert.ok(s.ran(id), `${id} runs`);
  const cross = nxTasks(s.job('cross-windows'), 'Portable gate (format, clippy + boundaries, tests uninstrumented)');
  assert.ok(cross.tasks.includes('llmlint:test'), 'llmlint cross runs');
  for (const name of ['Install (recommended end-user method)', 'Native release packaging (Darwin)', 'Live e2e against the real claude-code harness']) assert.ok(stepRuns(s.job('macos'), name), `macos runs ${name}`);
  // llmlint's packaging journeys, not llmlint-test's: its llmlint wheel only
  // stands in for the released llmlint-cli.
  assert.deepEqual(nxTasks(s.job('macos'), 'Native release packaging (Darwin)').tasks, ['release-packaging:packaging']);
  assert.equal(s.job('install-ubuntu').steps.find((st) => st.name === 'Install (recommended end-user method)').run, 'cargo install --path . --locked');
});

test('a justfile change reaches none of llmlint, llmlint-e2e and the llmlint-test projects', () => {
  const paths = change('justfile', () => append('justfile', '\n# routing probe\n'));
  const s = scenarioFor('justfile', paths);
  assertReportsEveryContext(s);
  const gate = nxTasks(s.job('gate'), GATE_STEP);
  for (const p of ['llmlint', 'llmlint-e2e', ...TEST_PROJECTS]) assert.ok(!gate.tasks.some((t) => t.startsWith(`${p}:`) && !t.endsWith(':build')), `the justfile reaches ${p}: ${gate.tasks}`);
  for (const id of ['install-ubuntu', 'install-windows']) assert.equal(s.job(id).result, 'skipped');
});

test('the full sweep routes every job and never reaches a paid live target', () => {
  change('sweep', () => append('docs/design/interactive-progress.md', '\nSweep probe.\n'));
  const s = scenarioFor('sweep', [], 'workflow_dispatch');
  assert.equal(s.scenario.routeSteps.tier.tier, 'all');
  for (const id of ['gate', 'cross-windows', 'install-ubuntu', 'install-windows', 'deny']) assert.ok(s.ran(id), `${id} runs on the sweep`);
  const gate = nxTasks(s.job('gate'), GATE_STEP);
  assert.ok(gate.calls.every((c) => c[0] === 'run-many' && c.includes('--all')));
  assert.ok(gate.tasks.includes('llmlint-test-live:test'), 'the live project runs its offline test');
  neverLive(gate.tasks);
  const portable = nxTasks(s.job('cross-windows'), 'Portable gate (format, clippy + boundaries, tests uninstrumented)');
  neverLive(portable.tasks);
  const deny = nxTasks(s.job('deny'), 'Supply chain of the routed Cargo workspaces', { bin: stubDenyTools() });
  assert.deepEqual(deny.tasks, ['llmlint-test:supply-chain', 'llmlint-ui:supply-chain', 'workspace:supply-chain']);
  // No workflow step anywhere names the paid llmlint-test target.
  for (const [file, doc] of Object.entries(docs)) for (const [id, job] of Object.entries(doc.jobs)) for (const step of job.steps ?? []) assert.doesNotMatch(String(step.run ?? ''), /llmlint-test-live|-t live\b/, `${file}/${id}`);
});

// The routed paid and Windows-console jobs run when their project is selected,
// not only skip when it is not (the docs-only journey proves the skip).
test('a change that selects live runs the authorized live jobs on both runners', () => {
  const paths = change('live', () => append('tests/live/live-lib.sh', '\n# routing probe\n'));
  const s = scenarioFor('live', paths);
  assert.ok(JSON.parse(s.scenario.routeSteps.route.projects).includes('live'), s.scenario.routeSteps.route.projects);
  for (const name of ['live (ubuntu-latest)', 'live (windows-latest)']) {
    const row = s.rows.find((r) => r.workflow === 'live.yml' && r.name === name);
    assert.ok(row, `live.yml reports ${name}`);
    assert.equal(row.result, 'success', `${name} runs`);
    assert.ok(stepRuns(row, 'Live e2e against the real claude-code harness'), `${name} runs the live journey`);
  }
});

test('a change that selects win-color runs its Windows console job', () => {
  const paths = change('win-color', () => append('tests/win-color/win-console-color.ps1', '\n# routing probe\n'));
  const s = scenarioFor('win-color', paths);
  assert.ok(JSON.parse(s.scenario.routeSteps.route.projects).includes('win-color'), s.scenario.routeSteps.route.projects);
  const row = s.job('win-color', 'win-color.yml');
  assert.equal(row.result, 'success', 'win-color runs');
  assert.ok(stepRuns(row, 'Render-on-a-real-Windows-console check'), 'win-color runs its check');
});
