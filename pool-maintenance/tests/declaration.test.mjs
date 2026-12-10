// onevcs.toml, the pool maintenance this repository declares, run the way
// onevcs runs it: its `[pool.maintain] command` argv, unchanged, in a worktree
// holding this repository's pool-maintenance/ scripts. This is the drift gate
// between that declaration and the script it names: renaming or removing the
// script, or changing its window or target dirs, fails here. The pruner is a stand-in
// recording the argv it ran with, so the journey prunes nothing and builds
// nothing; its real behaviour is pool-maintenance-host's journey. Windows is
// skipped: onevcs pool maintenance runs on Unix hosts.
import { afterEach, beforeEach, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const REPO = resolve(import.meta.dir, "../..");
// A pin from pool-maintenance/pins.sh (`NAME="value"`).
const pin = (name) => readFileSync(join(REPO, "pool-maintenance/pins.sh"), "utf8").match(new RegExp(`^${name}="([^"]+)"`, "m"))[1];
const unix = test.skipIf(process.platform === "win32");
let dir, bin;

function declaration() {
  return Bun.TOML.parse(readFileSync(join(REPO, "onevcs.toml"), "utf8"));
}

// The declared command, run in the scratch worktree, with `pruner` as the
// stand-in cargo-prune-superseded's body.
function maintain(pruner) {
  writeFileSync(join(bin, "cargo-prune-superseded"), `#!/bin/sh\n${pruner}`);
  chmodSync(join(bin, "cargo-prune-superseded"), 0o755);
  const [cmd, ...args] = declaration().pool.maintain.command;
  const r = spawnSync(cmd, args, {
    cwd: dir,
    encoding: "utf8",
    env: { ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, CALLS: join(dir, "calls.log") },
  });
  if (r.error) throw r.error;
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "llmlint-declared-"));
  bin = join(dir, "stand-in");
  mkdirSync(bin);
  mkdirSync(join(dir, "pool-maintenance"));
  for (const f of ["maintain.sh", "pins.sh"]) copyFileSync(join(REPO, "pool-maintenance", f), join(dir, "pool-maintenance", f));
});

afterEach(() => rmSync(dir, { recursive: true, force: true }));

test("onevcs.toml declares schema 2 maintenance with a 30-minute timeout and the change-auto policy, and nothing else", () => {
  const d = declaration();
  expect(Object.keys(d).sort()).toEqual(["policy", "pool", "schema_version"]);
  expect(d.schema_version).toBe(2);
  expect(d.pool).toEqual({ maintain: { command: ["bash", "pool-maintenance/maintain.sh"], timeout: "30m" } });
  expect(d.policy).toEqual({ publication: "change-auto", approvals: "none" });
});

unix("the declared command prunes every target dir, keeping 2 days, and reports success", () => {
  const r = maintain('echo "$*" >>"$CALLS"\necho "cargo-prune-superseded: target: removed 0 superseded build(s)"\n');
  expect(r.code, r.out).toBe(0);
  expect(r.out).toContain("cargo-prune-superseded: target: removed 0 superseded build(s)");
  const targets = pin("POOL_MAINTENANCE_TARGETS");
  expect(readFileSync(join(dir, "calls.log"), "utf8")).toBe(`--keep-within 2d ${targets}\n`);
});

unix("a failed pass fails the declared command, so onevcs sees it", () => {
  const r = maintain('echo "cargo-prune-superseded: target: cannot read" >&2\nexit 3\n');
  expect(r.code, r.out).not.toBe(0);
  expect(r.out).toContain("cargo-prune-superseded: target: cannot read");
});

unix("an unreadable pins.sh fails the declared command naming the file and its recovery, and prunes nothing", () => {
  unlinkSync(join(dir, "pool-maintenance", "pins.sh"));
  const r = maintain('echo "$*" >>"$CALLS"\n');
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain("pool-maintenance: cannot read");
  expect(r.out).toContain("pins.sh, which names the target dirs to prune; restore it from git");
  expect(() => readFileSync(join(dir, "calls.log"))).toThrow();
});

unix("with no pruner on PATH the declared command fails naming the recovery, and prunes nothing", () => {
  const [cmd, ...args] = declaration().pool.maintain.command;
  const path = process.env.PATH.split(delimiter).filter((d) => !existsSync(join(d, "cargo-prune-superseded"))).join(delimiter);
  const r = spawnSync(cmd, args, { cwd: dir, encoding: "utf8", env: { ...process.env, PATH: path } });
  if (r.error) throw r.error;
  expect(r.status, `${r.stdout}${r.stderr}`).toBe(1);
  expect(r.stderr).toContain("pool-maintenance: cargo-prune-superseded not found on PATH; run just bootstrap");
});

unix("a pins.sh naming no target dir fails the declared command naming its recovery, and prunes nothing", () => {
  const pins = join(dir, "pool-maintenance", "pins.sh");
  writeFileSync(pins, readFileSync(pins, "utf8").replace(/^POOL_MAINTENANCE_TARGETS="[^"]*"/m, 'POOL_MAINTENANCE_TARGETS=""'));
  const r = maintain('echo "$*" >>"$CALLS"\n');
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain("POOL_MAINTENANCE_TARGETS names no target dir to prune; restore it from git");
  expect(() => readFileSync(join(dir, "calls.log"))).toThrow();
});
