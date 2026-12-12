// Which ci.yml jobs this run owes, from the Nx graph: the projects the change
// can affect (the same `nx affected --base` the gate's `just check` runs, or
// every project on a full sweep) decide each job, so a change that cannot reach
// a job's work leaves that job skipped — which GitHub reports as passing.
//
//   node .github/ci-route.mjs --tier affected --base <sha>
//   node .github/ci-route.mjs --tier all
//
// Writes key=value lines to GITHUB_OUTPUT (stdout outside Actions):
//   projects   the selected Nx projects, as a JSON array
//   gate       `just check` has a project to run
//   portable   `just check-portable` has a project to run (cross, macOS lane)
//   install    the llmlint package is affected: the end-user install jobs
//   packaging  a project with a `packaging` target is affected (release-packaging,
//              llmlint-test-packaging): the macOS lane's native packaging
//   live       the live project is affected: the macOS lane's live tier
//   deny       the `supply-chain` projects to audit, space-separated: each Cargo
//              workspace whose owner or any member project is affected
// Exit 0 decided; 1 with the cause on stderr; 2 a usage error.
import { execFileSync } from 'node:child_process';
import { appendFileSync, existsSync, readFileSync, realpathSync } from 'node:fs';
import { join, posix } from 'node:path';
import { fileURLToPath } from 'node:url';

// The targets and --exclude list of the justfile's check-portable recipe, read
// from the recipe itself so the route can never predict a different tier. Both of
// its Nx lines (sweep and affected) must name the same ones.
export function portableTier(cwd) {
  const recipe = readFileSync(join(cwd, 'justfile'), 'utf8').match(/^check-portable\b[^\n]*:\n((?:[ \t][^\n]*\n)*)/m)?.[1] ?? '';
  const tiers = [...recipe.matchAll(/scripts\/nx (?:run-many --all|affected --base="\$tier") -t ([\w -]+?) --exclude=(\S+);/g)]
    .map(([, targets, excluded]) => JSON.stringify({ targets: targets.split(' '), excluded: excluded.split(',') }));
  if (tiers.length !== 2 || tiers[0] !== tiers[1]) throw new Error('justfile check-portable: expected one `-t <targets> --exclude=<projects>` shared by its sweep and affected Nx lines');
  return JSON.parse(tiers[0]);
}

const nx = (cwd, ...args) => execFileSync('bash', ['scripts/nx', ...args], { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 64 << 20 });
const toml = (path) => JSON.parse(execFileSync('python3', ['-c', 'import sys,json,tomllib; print(json.dumps(tomllib.load(open(sys.argv[1],"rb"))))', path], { encoding: 'utf8' }));

// The Nx root of Cargo workspace member `member` of the workspace rooted at
// `workspace`. Nx roots are `/`-separated on every platform, so the join is
// posix and any `\` a manifest or caller carries is read as `/`: a native join
// gives `llmlint-test\tests\e2e` on Windows, which matches no Nx root.
export function memberRoot(workspace, member) {
  const slash = (p) => p.replaceAll('\\', '/');
  return posix.join(slash(workspace), slash(member)).replace(/\/$/, '');
}

// Each project owning a `supply-chain` target audits one Cargo workspace: the
// nearest directory at or above the project's root whose Cargo.toml declares
// `[workspace]`. Its members are that manifest's `members` plus the root package
// ("."), each mapped to the project rooted at the member (or at its `src/`, as
// the root llmlint package is), else to the project owning it as Nx does: the
// deepest project root above it, within the workspace (a helper crate inside a
// project's tree, like llmlint-test/budgets, is that project's).
function supplyChains(cwd, nodes) {
  const byRoot = new Map(Object.entries(nodes).map(([name, node]) => [node.data.root, name]));
  const chains = [];
  for (const [owner, node] of Object.entries(nodes)) {
    if (!node.data.targets?.['supply-chain']) continue;
    let dir = node.data.root;
    let manifest;
    for (;;) {
      const path = join(cwd, dir, 'Cargo.toml');
      if (existsSync(path) && toml(path).workspace) { manifest = toml(path); break; }
      if (dir === '.' || dir === '') throw new Error(`supply-chain project ${owner} sits in no Cargo workspace`);
      dir = posix.dirname(dir);
    }
    const members = [...new Set(['.', ...(manifest.workspace.members ?? [])])].map((m) => {
      const memberDir = memberRoot(dir, m);
      let project = byRoot.get(memberDir) ?? byRoot.get(posix.join(memberDir, 'src'));
      for (let up = memberDir; !project && up !== dir && up !== '.' && up !== '';) {
        up = posix.dirname(up);
        project = byRoot.get(up);
      }
      if (!project) throw new Error(`Cargo workspace member ${memberDir} (${dir}/Cargo.toml) is no Nx project`);
      return project;
    });
    chains.push({ owner, members });
  }
  return chains.sort((a, b) => a.owner.localeCompare(b.owner));
}

// Nx's answers, held to the shape the route reads before any job is decided
// from them: a graph whose every node has a root and a targets map, and an
// affected list naming only projects in that graph.
const isObject = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);
function graphNodes(text) {
  const nodes = JSON.parse(text)?.graph?.nodes;
  if (!isObject(nodes) || Object.keys(nodes).length === 0) throw new Error('nx graph --file=stdout: expected a non-empty graph.nodes object');
  for (const [name, node] of Object.entries(nodes)) {
    if (typeof node?.data?.root !== 'string' || !isObject(node.data.targets)) throw new Error(`nx graph --file=stdout: project ${name} has no root string and targets object`);
  }
  return nodes;
}
function affectedProjects(text, nodes) {
  const selected = JSON.parse(text);
  if (!Array.isArray(selected)) throw new Error('nx show projects --affected --json: expected an array of project names');
  const unknown = selected.filter((p) => typeof p !== 'string' || !Object.hasOwn(nodes, p));
  if (unknown.length) throw new Error(`nx show projects --affected --json: names no project in the graph: ${JSON.stringify(unknown)}`);
  return selected;
}

export function route(cwd, tier, base) {
  const nodes = graphNodes(nx(cwd, 'graph', '--file=stdout'));
  const selected = tier === 'all'
    ? Object.keys(nodes)
    : affectedProjects(nx(cwd, 'show', 'projects', '--affected', `--base=${base}`, '--json'), nodes);
  const has = (name) => selected.includes(name);
  const { targets: portableTargets, excluded: portableExcluded } = portableTier(cwd);
  const portable = selected.some((p) => !portableExcluded.includes(p) && portableTargets.some((t) => nodes[p].data.targets[t]));
  const deny = supplyChains(cwd, nodes).filter((c) => has(c.owner) || c.members.some(has)).map((c) => c.owner);
  return {
    projects: JSON.stringify([...selected].sort()),
    gate: String(selected.length > 0),
    portable: String(portable),
    install: String(has('llmlint')),
    packaging: String(selected.some((p) => nodes[p].data.targets.packaging)),
    live: String(has('live')),
    deny: deny.join(' '),
  };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const usage = (why) => { console.error(`ci-route: ${why}\n  usage: ci-route.mjs --tier affected --base <sha> | --tier all`); process.exit(2); };
  const args = process.argv.slice(2);
  let tier; let base;
  if (args.length === 2 && args[0] === '--tier' && args[1] === 'all') tier = 'all';
  else if (args.length === 4 && args[0] === '--tier' && args[1] === 'affected' && args[2] === '--base') {
    tier = 'affected'; base = args[3];
    if (!/^[0-9a-f]{40}$/.test(base)) usage(`--base '${base}' is not a full commit sha`);
  } else usage(`unexpected arguments: ${args.join(' ')}`);
  let outputs;
  try {
    outputs = route(fileURLToPath(new URL('../', import.meta.url)), tier, base);
  } catch (error) {
    console.error(`::error::ci-route: ${String(error.stderr || error.message).trim()}\n  next: fix the Nx graph or the Cargo workspace above, then re-run CI`);
    process.exit(1);
  }
  const lines = Object.entries(outputs).map(([k, v]) => `${k}=${v}\n`).join('');
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, lines); else process.stdout.write(lines);
  console.error(`ci-route: ${tier}${base ? ` from ${base}` : ''} selects ${outputs.projects}`);
}
