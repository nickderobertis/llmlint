import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { parse } from 'yaml';
import { history, event, invoke } from './history.mjs';
import { graph, resolve, root, workflows } from '../workflow-graph.mjs';
test('real classifier accepts only same-repository semantic release changes, independent of author', () => {
  const h = history();
  try {
    writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('version = "1.0.0"','version = "1.0.1"'));
    writeFileSync(join(h.dir,'Cargo.lock'),h.lock.replace('version = "1.0.0"','version = "1.0.1"'));
    writeFileSync(join(h.dir,'CHANGELOG.md'),'Released 1.0.1\n'); h.git('add','.');h.git('commit','-m','release');
    const payload = event(); payload.pull_request.user.login = 'human';
    assert.equal(invoke(h,payload).isReleaseOnly,true);
    assert.equal(invoke(h,event(true)).macosRequired,true);
    assert.equal(invoke(h,event(false,'feature/forged-release')).macosRequired,true);
    writeFileSync(join(h.dir,'Cargo.lock'),h.lock.replace('version = "1.0.0"','version = "1.0.1"').replace('version = "2.0.0"','version = "2.0.1"'));
    h.git('add','Cargo.lock');h.git('commit','-m','same-named registry dependency');
    assert.equal(invoke(h,event()).macosRequired,true);
  } finally { h.close(); }
});
test('bot-only, source, dependency and malformed classifications require coverage', () => {
  for (const change of ['empty','source','dependency']) {
    const h = history();
    try {
      if(change==='source') writeFileSync(join(h.dir,'src.rs'),'fn main() {}');
      if(change==='dependency') writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('llmlint = "2.0.0"','llmlint = "2.0.1"'));
      if(change!=='empty') {h.git('add','.');h.git('commit','-m',change);}
      assert.equal(invoke(h,event()).macosRequired,true);
      assert.equal(invoke(h,'{broken').macosRequired,true);
      const unknown = invoke(h,{},'future_event'); assert.equal(unknown.macosRequired,true); assert.match(unknown.reason,/future_event/);
      for(const name of ['push','release','workflow_run','repository_dispatch','schedule','workflow_dispatch']) assert.equal(invoke(h,'{broken',name).macosRequired,false);
    } finally {h.close();}
  }
});

test('classifier CLI refuses ambiguous arguments before any revision lookup',()=>{
  const h=history();
  try {
    for(const args of [[],['--event','a','--base','HEAD'],['--event','a','--base','HEAD','--base','HEAD'],['--event','a','--base','HEAD','--unexpected','HEAD'],['--event','a','--base','--bad','--head','HEAD']]) {
      const out=spawnSync('node',[fileURLToPath(new URL('../macos-policy.mjs',import.meta.url)),'classify',...args],{cwd:h.dir,encoding:'utf8'});assert.notEqual(out.status,0);assert.match(out.stderr,/classify|argument/);
    }
  } finally {h.close();}
});
test('malformed repository identity cannot authorize a release-only omission',()=>{
  const h=history();
  try {
    writeFileSync(join(h.dir,'CHANGELOG.md'),'Release notes');h.git('add','CHANGELOG.md');h.git('commit','-m','notes');
    for(const value of [true,1,{},'not-a-repository','']) {
      const payload=event();payload.pull_request.head.repo.full_name=value;payload.pull_request.base.repo.full_name=value;
      assert.equal(invoke(h,payload).macosRequired,true);
    }
  } finally {h.close();}
});
test('revision, version-file and TOML failures keep Mac coverage at the real CLI boundary',()=>{
  for(const failure of ['missing-base','missing-head','added-manifest','deleted-lock','malformed-toml']) {
    const h=history();
    try {
      writeFileSync(join(h.dir,'CHANGELOG.md'),'Release notes');h.git('add','CHANGELOG.md');h.git('commit','-m','notes');
      assert.equal(invoke(h,event()).isReleaseOnly,true);
      if(failure==='missing-base')h.base='unavailable-revision';
      if(failure==='added-manifest') {
        h.git('rm','Cargo.toml');h.git('commit','-m','baseline without manifest');h.base=h.git('rev-parse','HEAD');
        writeFileSync(join(h.dir,'Cargo.toml'),h.manifest);h.git('add','Cargo.toml');h.git('commit','-m','add manifest');
      }
      if(failure==='deleted-lock') {h.git('rm','Cargo.lock');h.git('commit','-m','delete lock');}
      if(failure==='malformed-toml') {writeFileSync(join(h.dir,'Cargo.toml'),'[package\ninvalid =');h.git('add','Cargo.toml');h.git('commit','-m','malformed manifest');}
      const decision=invoke(h,event(),'pull_request',failure==='missing-head'?'unavailable-revision':'HEAD');
      assert.equal(decision.macosRequired,true,failure);assert.equal(decision.isReleaseOnly,false,failure);assert.ok(decision.reason);assert.doesNotMatch(decision.reason,/\n/);
    } finally {h.close();}
  }
});
test('the automation identity is a same-repository release-plz head, never the PR author',()=>{
  const h=history();
  try {
    writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('version = "1.0.0"','version = "1.0.1"'));
    writeFileSync(join(h.dir,'Cargo.lock'),h.lock.replace('version = "1.0.0"','version = "1.0.1"'));
    writeFileSync(join(h.dir,'CHANGELOG.md'),'Released 1.0.1\n');h.git('add','.');h.git('commit','-m','release');
    for(const user of [{login:'ordinary-contributor'},undefined,null,42,{login:''}]) {
      const payload=event();
      if(user===undefined) delete payload.pull_request.user; else payload.pull_request.user=user;
      const out=invoke(h,payload);
      assert.equal(out.isReleaseOnly,true,JSON.stringify(user));
      assert.equal(out.macosRequired,false,JSON.stringify(user));
    }
    for(const edit of [p=>{p.head.repo=null;},p=>{delete p.head.repo;},p=>{delete p.head;},p=>{p.head.repo.full_name=42;},p=>{p.head.repo.full_name='other/llmlint';}]) {
      const payload=event();edit(payload.pull_request);
      const out=invoke(h,payload);
      assert.equal(out.isReleaseOnly,false,edit.toString());
      assert.equal(out.macosRequired,true,edit.toString());
    }
  } finally {h.close();}
});

// Every budgets file here and how CI keeps its figures for budget history: the
// command a job runs, the Nx target it reaches, the report that target saves
// (`--save-results`, whatever the verdict) and the job uploading it as
// `budget-check-results-<job>`. A file CI does not measure names why instead,
// as `notMeasured`. budgetWiring holds this list to the repository.
const BUDGET_RESULTS = {
  '.github/budgets.yaml': { budgets: ['llmlint-macos-jobs-per-run', 'llmlint-macos-runs-per-change'], command: 'check', target: 'ci-workflows:budgets', report: 'budget-reports/ci-workflows.json', job: 'ci.yml/gate' },
  'llmlint-test/budgets.yaml': { budgets: ['llmlint-test-check-seconds', 'llmlint-test-judge-calls-per-case'], command: 'check', target: 'llmlint-test:budgets', report: 'budget-reports/llmlint-test.json', job: 'ci.yml/gate' },
  'llmlint-ui/apps/explorer-e2e/budgets.yaml': { budgets: ['llmlint-ui-page-ready-seconds'], command: 'check', target: 'llmlint-ui-explorer-e2e:budgets', report: 'budget-reports/ui-explorer.json', job: 'ci.yml/gate' },
  'llmlint-ui/packages/ui/budgets.yaml': { budgets: ['llmlint-ui-library-gzip-kb'], command: 'check', target: 'ui:budgets', report: 'budget-reports/ui.json', job: 'ci.yml/gate' },
  'pool-maintenance/budget/budgets.yaml': { budgets: ['llmlint-pool-maintenance-seconds'], command: 'check', target: 'pool-maintenance-budget:budgets-host', report: 'budget-reports/pool-maintenance-budget.json', job: 'ci.yml/gate' },
  'tests/e2e/budgets.yaml': { budgets: ['llmlint-plugin-outage-wait-seconds'], command: 'check', target: 'llmlint-e2e:budgets', report: 'budget-reports/llmlint-e2e.json', job: 'ci.yml/gate' },
  'tests/history-scale/budgets.yaml': { budgets: ['llmlint-history-kb-per-run', 'llmlint-history-query-seconds'], command: 'check', target: 'history-scale:budgets', report: 'budget-reports/history-scale.json', job: 'ci.yml/gate' },
};
// The collect-only jobs: on pull requests, and alone on pushes to main.
const COLLECTORS = { pull_request: 'ci.yml/budget-results', push: 'budget-results.yml/budget-results' };
const COLLECTOR_PERMISSIONS = { actions: 'read', contents: 'read', 'pull-requests': 'write' };
// Directories the action never reads production budgets from.
const FIXTURE_DIRS = new Set(['fixture', 'fixtures', '__fixtures__', 'testdata', 'conformance', 'node_modules']);

const repo = fileURLToPath(root);
const gitEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
function repository() {
  const files = execFileSync('git', ['ls-files', '-co', '--exclude-standard'], { cwd: repo, env: gitEnv, encoding: 'utf8' }).split('\n').filter((f) => f && existsSync(join(repo, f)));
  const read = (f) => readFileSync(join(repo, f), 'utf8');
  const budgetsFiles = Object.fromEntries(files.filter((f) => /(^|\/)budgets\.ya?ml$/.test(f) && !f.split('/').some((d) => FIXTURE_DIRS.has(d))).map((f) => [f, (parse(read(f)).budgets ?? []).map((b) => b.id)]));
  const projects = Object.fromEntries(files.filter((f) => /(^|\/)project\.json$/.test(f)).map((f) => JSON.parse(read(f))).map((p) => [p.name, p]));
  const recipes = Object.fromEntries([...read('justfile').matchAll(/^([\w-]+)[^\n:=]*:\n((?:[ \t]+[^\n]*\n)+)/gm)].map((m) => [m[1], m[2]]));
  const contexts = [...read('.github/tests/workflows.rs').match(/const PR_CONTEXTS:[\s\S]*?= &\[([\s\S]*?)\];/)[1].matchAll(/"([^"\n]+)"/g)].map((m) => m[1]);
  return { list: BUDGET_RESULTS, collectors: COLLECTORS, budgetsFiles, projects, nx: JSON.parse(read('nx.json')), recipes, workflows: workflows(), contexts };
}

const glob = (pattern, name) => new RegExp(`^${String(pattern).split('*').map((p) => p.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`).test(name);
const escapeRe = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const lines = (value) => String(value ?? '').split(/[,\n]/).map((v) => v.trim()).filter(Boolean);

function budgetWiring(m) {
  const problems = [];
  for (const file of Object.keys(m.budgetsFiles)) if (!m.list[file]) problems.push(`budgets file ${file} is not in the list`);
  const uploads = new Set();
  for (const [file, entry] of Object.entries(m.list)) {
    const ids = m.budgetsFiles[file];
    if (!ids) { problems.push(`listed ${file} is no budgets file here`); continue; }
    for (const id of ids) if (!entry.budgets.includes(id)) problems.push(`budget ${id} of ${file} is not in the list`);
    for (const id of entry.budgets) if (!ids.includes(id)) problems.push(`listed budget ${id} is not in ${file}`);
    if ('notMeasured' in entry) { if (!String(entry.notMeasured).trim()) problems.push(`${file} gives no reason CI does not measure it`); continue; }
    const [project, name] = entry.target.split(':');
    const target = m.projects[project]?.targets?.[name];
    if (!target) { problems.push(`${entry.target} does not exist`); continue; }
    const commands = [target.options?.command, ...(target.options?.commands ?? [])].filter(Boolean).map((c) => (typeof c === 'string' ? c : c.command));
    const checks = commands.filter((c) => c.includes(`onebudgetspec check ${file}`));
    if (!checks.length) problems.push(`${entry.target} does not check ${file}`);
    else if (!checks.every((c) => new RegExp(`--save-results ${escapeRe(entry.report)}(\\s|$)`).test(c))) problems.push(`${entry.target} does not save its report to ${entry.report}`);
    const defaults = m.nx.targetDefaults?.[name] ?? {};
    if ((target.cache ?? defaults.cache) !== false && !(target.outputs ?? defaults.outputs ?? []).includes(`{workspaceRoot}/${entry.report}`)) problems.push(`${entry.target} is cached but its outputs do not name ${entry.report}`);
    const tiers = [...(m.recipes[entry.command] ?? '').matchAll(/ -t ([^;\n\\]*)/g)].map((t) => t[1].trim().split(/\s+/));
    if (!tiers.length || !tiers.every((t) => t.includes(name))) problems.push(`just ${entry.command} does not run ${name} at every tier`);
    const [workflow, id] = entry.job.split('/');
    const steps = m.workflows[workflow]?.jobs?.[id]?.steps ?? [];
    const measures = steps.findIndex((s) => new RegExp(`\\bjust ${escapeRe(entry.command)}(\\s|$)`, 'm').test(s.run ?? ''));
    if (measures < 0) { problems.push(`${entry.job} does not run just ${entry.command}`); continue; }
    const artifact = `budget-check-results-${id}`;
    const upload = steps.findIndex((s, i) => i > measures && /^actions\/upload-artifact@/.test(s.uses ?? '') && s.with?.name === artifact && lines(s.with?.path).some((p) => entry.report === p || entry.report.startsWith(p.replace(/\/?$/, '/'))));
    if (upload < 0) problems.push(`${entry.job} does not upload ${entry.report} as ${artifact} after it measures`);
    else if (String(steps[upload].if ?? '').trim() !== 'always()') problems.push(`${entry.job} skips uploading ${artifact} after a failure`);
    uploads.add(entry.job);
  }
  for (const [eventName, key] of Object.entries(m.collectors)) {
    const [workflow, id] = key.split('/');
    const doc = m.workflows[workflow];
    const job = doc?.jobs?.[id];
    if (!job) { problems.push(`collector ${key} is missing`); continue; }
    const steps = job.steps ?? [];
    if (steps.some((s) => s.run)) problems.push(`${key} runs a command`);
    const actions = steps.filter((s) => /^nickderobertis\/onebudgetspec-github-action@/.test(s.uses ?? ''));
    const inputs = actions[0]?.with ?? {};
    if (actions.length !== 1 || String(inputs['collect-only']) !== 'true') problems.push(`${key} is not collect-only`);
    for (const job of uploads) { const artifact = `budget-check-results-${job.split('/')[1]}`; if (!glob(inputs['saved-results-artifacts'], artifact)) problems.push(`${key} does not read ${artifact}`); }
    if (JSON.stringify(lines(inputs['budget-files']).sort()) !== JSON.stringify(Object.keys(m.list).sort())) problems.push(`${key} budget-files are not the listed budgets files`);
    const granted = Object.fromEntries(Object.entries(job.permissions ?? {}).sort(([a], [b]) => a.localeCompare(b)));
    if (JSON.stringify(granted) !== JSON.stringify(COLLECTOR_PERMISSIONS)) problems.push(`${key} holds permissions ${JSON.stringify(job.permissions)}`);
    if (m.contexts.includes(job.name ?? id)) problems.push(`${key} is a required check`);
    for (const [file, other] of Object.entries(m.workflows)) for (const [otherId, j] of Object.entries(other.jobs ?? {})) if (file === workflow && [j.needs ?? []].flat().includes(id)) problems.push(`${file}/${otherId} waits for ${key}`);
    const needs = [job.needs ?? []].flat();
    // Two events of this collector's kind: each must get its own group, at the
    // workflow for a push, and at the job always, so neither cancels the other.
    const twin = (n) => ({ github: { event_name: eventName, sha: `sha${n}`, ref: eventName === 'pull_request' ? `refs/pull/${n}/merge` : 'refs/heads/main', event: eventName === 'pull_request' ? { pull_request: { number: n } } : {} } });
    const group = (c, n) => { try { return resolve(c.group, twin(n)); } catch { return null; } };
    const groups = [['job', job.concurrency], ...(eventName === 'push' ? [['workflow', doc.concurrency]] : [])];
    for (const [level, c] of groups) {
      if (!c?.group || c['cancel-in-progress'] !== false || !group(c, 1) || group(c, 1) === group(c, 2)) problems.push(`${key} lets one ${eventName} cancel or replace another's run at the ${level}`);
    }
    // What GitHub runs, evaluated over the workflows: after every upload job,
    // however it ended, on pull requests; with nothing to wait for on a push.
    const scenario = (conclusion) => ({ id: eventName, eventName, event: eventName === 'pull_request' ? { action: 'synchronize', pull_request: { number: 1 } } : {}, paths: ['src/main.rs'], policyOutputs: { macosRequired: 'false', reason: 'budget wiring' }, conclusions: { [workflow]: Object.fromEntries([...uploads].map((u) => [u.split('/')[1], conclusion])) } });
    if (eventName === 'push' && needs.length) problems.push(`${key} waits for ${needs} on a push`);
    for (const u of uploads) if (eventName === 'pull_request' && (!u.startsWith(`${workflow}/`) || !needs.includes(u.split('/')[1]))) problems.push(`${key} does not run after ${u}`);
    for (const conclusion of eventName === 'push' ? ['success'] : ['success', 'failure', 'cancelled', 'skipped']) {
      const row = graph(scenario(conclusion), m.workflows).find((r) => r.workflow === workflow && r.job === id);
      if (row?.result !== 'success') problems.push(`${key} does not run on a ${eventName} whose upload job ended ${conclusion}`);
    }
  }
  return problems;
}

test('every budget CI measures saves its report, and budget-results collects them all', () => {
  assert.deepEqual(budgetWiring(repository()), []);
});

test('the wiring check refuses each way the list and CI can drift apart', () => {
  const real = repository();
  const job = (m, key) => { const [w, id] = key.split('/'); return m.workflows[w].jobs[id]; };
  const gateSteps = (m) => m.workflows['ci.yml'].jobs.gate.steps;
  const uploadStep = (m) => gateSteps(m).find((s) => s.with?.name === 'budget-check-results-gate');
  const planted = {
    'an unlisted budgets file': [(m) => { m.budgetsFiles['src/budgets.yaml'] = ['new']; }, /budgets file src\/budgets.yaml is not in the list/],
    'an unlisted budget': [(m) => { m.budgetsFiles['llmlint-test/budgets.yaml'].push('llmlint-test-new'); }, /budget llmlint-test-new of llmlint-test\/budgets.yaml is not in the list/],
    'a listed budgets file that is gone': [(m) => { delete m.budgetsFiles['.github/budgets.yaml']; }, /listed .github\/budgets.yaml is no budgets file/],
    'an unmeasured file with no reason': [(m) => { m.list['llmlint-test/budgets.yaml'] = { budgets: ['llmlint-test-check-seconds'], notMeasured: ' ' }; }, /gives no reason/],
    'a command that no longer saves its report': [(m) => { const o = m.projects['ci-workflows'].targets.budgets.options; o.command = o.command.replace(/ --save-results \S+/, ''); }, /ci-workflows:budgets does not save its report/],
    'a host command that no longer saves its report': [(m) => { const o = m.projects['pool-maintenance-budget'].targets['budgets-host'].options; o.command = o.command.replace(/ --save-results \S+/, ''); }, /pool-maintenance-budget:budgets-host does not save its report/],
    'a cached target whose outputs omit its report': [(m) => { delete m.projects['llmlint-test'].targets.budgets.outputs; }, /llmlint-test:budgets is cached but its outputs do not name/],
    'a target newly cached without outputs': [(m) => { m.projects['pool-maintenance-budget'].targets['budgets-host'].cache = true; }, /budgets-host is cached but its outputs do not name/],
    'a command no longer running the target': [(m) => { m.recipes.check = m.recipes.check.replaceAll(' budgets-host', ''); }, /just check does not run budgets-host/],
    'a missing upload': [(m) => { m.workflows['ci.yml'].jobs.gate.steps = gateSteps(m).filter((s) => s !== uploadStep(m)); }, /ci.yml\/gate does not upload budget-reports\/ci-workflows.json/],
    'an upload of another path': [(m) => { uploadStep(m).with.path = 'target/'; }, /does not upload budget-reports\/llmlint-test.json/],
    'an upload skipped after a failure': [(m) => { delete uploadStep(m).if; }, /skips uploading budget-check-results-gate after a failure/],
    'an upload only on success': [(m) => { uploadStep(m).if = 'success()'; }, /skips uploading/],
    'a collector waiting on nothing': [(m) => { delete job(m, COLLECTORS.pull_request).needs; }, /ci.yml\/budget-results does not run after ci.yml\/gate/],
    'a collector skipped after a failed gate': [(m) => { job(m, COLLECTORS.pull_request).if = "github.event_name == 'pull_request'"; }, /does not run on a pull_request whose upload job ended failure/],
    'a collector off pull requests': [(m) => { job(m, COLLECTORS.pull_request).if = "always() && github.event_name == 'push'"; }, /does not run on a pull_request whose upload job ended success/],
    'no push collector': [(m) => { m.workflows['budget-results.yml'].on = { workflow_dispatch: null }; }, /budget-results.yml\/budget-results does not run on a push/],
    'a push collector waiting on a job': [(m) => { const w = m.workflows['budget-results.yml']; w.jobs.prior = { 'runs-on': 'ubuntu-latest', steps: [] }; w.jobs['budget-results'].needs = 'prior'; }, /waits for prior on a push/],
    'a collector running a budget command': [(m) => { job(m, COLLECTORS.push).steps.push({ run: 'onebudgetspec check .github/budgets.yaml' }); }, /budget-results.yml\/budget-results runs a command/],
    'a collector that measures': [(m) => { job(m, COLLECTORS.pull_request).steps.at(-1).with['collect-only'] = false; }, /ci.yml\/budget-results is not collect-only/],
    'a collector missing an upload': [(m) => { job(m, COLLECTORS.push).steps.at(-1).with['saved-results-artifacts'] = 'budget-check-results-test'; }, /does not read budget-check-results-gate/],
    'a collector missing a budgets file': [(m) => { job(m, COLLECTORS.pull_request).steps.at(-1).with['budget-files'] = '.github/budgets.yaml'; }, /budget-files are not the listed budgets files/],
    'a collector with a wider grant': [(m) => { job(m, COLLECTORS.pull_request).permissions.contents = 'write'; }, /ci.yml\/budget-results holds permissions/],
    'a collector with an extra grant': [(m) => { job(m, COLLECTORS.push).permissions.checks = 'write'; }, /budget-results.yml\/budget-results holds permissions/],
    'one group for every push at the workflow': [(m) => { m.workflows['budget-results.yml'].concurrency.group = 'budget-results'; }, /one push cancel or replace another's run at the workflow/],
    'one group for every push at the job': [(m) => { job(m, COLLECTORS.push).concurrency.group = 'budget-results-${{ github.ref }}'; }, /one push cancel or replace another's run at the job/],
    'a later push cancelling the run': [(m) => { m.workflows['budget-results.yml'].concurrency['cancel-in-progress'] = true; }, /at the workflow/],
    'one pull request cancelling another': [(m) => { job(m, COLLECTORS.pull_request).concurrency.group = 'budget-results'; }, /one pull_request cancel or replace another's run at the job/],
    'a required collector': [(m) => { m.contexts.push('budget-results'); }, /ci.yml\/budget-results is a required check/],
    'a required job waiting on the collector': [(m) => { m.workflows['ci.yml'].jobs['pr-title'].needs = 'budget-results'; }, /ci.yml\/pr-title waits for ci.yml\/budget-results/],
  };
  for (const [name, [plant, expected]] of Object.entries(planted)) {
    const m = structuredClone(real);
    plant(m);
    const problems = budgetWiring(m);
    assert.ok(problems.some((p) => expected.test(p)), `${name}: ${JSON.stringify(problems)}`);
  }
});
