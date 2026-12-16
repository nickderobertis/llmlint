// pool-maintenance/measure.sh the way `onebudgetspec check` runs it, over a
// one-crate scratch workspace carrying the real scripts (measure.sh, the
// declared maintain.sh and its pins.sh) and .cargo/config.toml: real cargo builds,
// real mtimes, and the pinned cargo-prune-superseded `just bootstrap` installs.
// It drives those real host tools, so it is this project's, apart from
// pool-maintenance's offline journeys. Only a pruner whose pass fails is ever
// stood in, behind the real builds. Windows is skipped: onevcs pool
// maintenance runs on Unix hosts, and the script's find/touch are Unix tools.
import { afterEach, beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const REPO = resolve(import.meta.dir, "../..");
const unix = test.skipIf(process.platform === "win32");
// Each journey compiles the scratch crate two or three times.
setDefaultTimeout(300_000);
let dir;

function write(path, text) {
  mkdirSync(join(dir, path, ".."), { recursive: true });
  writeFileSync(join(dir, path), text);
}

// The caller's environment, minus anything that would send a build elsewhere or
// override the profile .cargo/config.toml declares (CI sets CARGO_PROFILE_DEV_DEBUG).
function env(extra = {}) {
  const base = Object.fromEntries(
    Object.entries(process.env).filter(
      ([k]) => !["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "ONEBUDGETSPEC_RESULT"].includes(k) && !k.startsWith("CARGO_PROFILE_"),
    ),
  );
  return { ...base, ...extra };
}

function cargo(...args) {
  const r = spawnSync("cargo", args, { cwd: dir, encoding: "utf8", env: env() });
  if (r.status !== 0) throw new Error(`cargo ${args.join(" ")}: ${r.stderr}`);
}

function measure(extra = {}) {
  const r = spawnSync("bash", [join(dir, "pool-maintenance/measure.sh")], {
    cwd: join(dir, "pool-maintenance"),
    encoding: "utf8",
    env: env(extra),
  });
  if (r.error) throw r.error;
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

// The build entries the pruner judges in the scratch crate's debug profile.
function entries() {
  const profile = join(dir, "target/debug");
  return ["deps", ".fingerprint", "build", "incremental"]
    .filter((kind) => existsSync(join(profile, kind)))
    .flatMap((kind) => readdirSync(join(profile, kind)).map((name) => `${kind}/${name}`))
    .sort();
}

// The scratch workspace's manifest, its member demo at `version`.
function manifest(version) {
  return `[package]\nname = "demo"\nversion = "${version}"\nedition = "2021"\n\n[dependencies]\ndep = { path = "dep" }\n\n[workspace]\nexclude = ["dep"]\n`;
}

// Every file and directory under `paths` (the target dir by default), modified
// on 1 January 1999.
function backdate(...paths) {
  const r = spawnSync("bash", ["-c", 'find "$@" -exec touch -h -t 199901010000 {} +', "bash", ...(paths.length ? paths : ["target"])], {
    cwd: dir,
    encoding: "utf8",
  });
  if (r.status !== 0) throw new Error(`backdating ${paths}: ${r.stderr}`);
}

// Every file and directory under `paths` aged by `days`, each keeping its order
// against the others, as a cache restored with its builds' own mtimes is.
function age(days, ...paths) {
  const shift = days * 86_400;
  const walk = (path) => {
    const stat = lstatSync(path);
    if (stat.isSymbolicLink()) return;
    if (stat.isDirectory()) for (const name of readdirSync(path)) walk(join(path, name));
    utimesSync(path, stat.atimeMs / 1000 - shift, stat.mtimeMs / 1000 - shift);
  };
  for (const path of paths) walk(join(dir, path));
}

// A list measure.sh leaves in target/pool-maintenance-measure/.
function list(name) {
  return readFileSync(join(dir, "target/pool-maintenance-measure", name), "utf8").split("\n").filter(Boolean);
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "llmlint-pool-"));
  mkdirSync(join(dir, "pool-maintenance"));
  mkdirSync(join(dir, ".cargo"));
  for (const f of ["measure.sh", "maintain.sh", "pins.sh"]) copyFileSync(join(REPO, "pool-maintenance", f), join(dir, "pool-maintenance", f));
  copyFileSync(join(REPO, ".cargo/config.toml"), join(dir, ".cargo/config.toml"));
  // The repository's pinned toolchain, not whatever `stable` the host has: a
  // newer cargo builds each unit under one `build/<crate>/<hash>/` directory,
  // where a rebuild under a new metadata hash adds no top-level entry to judge.
  copyFileSync(join(REPO, "rust-toolchain.toml"), join(dir, "rust-toolchain.toml"));
  // demo, the workspace's one member, over `dep`: a crate outside the workspace
  // with a build script, standing in for a registry dependency, which the
  // alternative build does not rebuild and a fresh build does not rewrite.
  write("Cargo.toml", manifest("0.1.0"));
  write("src/lib.rs", "pub fn answer() -> u32 {\n    dep::base() + 41\n}\n\n#[test]\nfn unit() {\n    assert_eq!(answer(), 42);\n}\n");
  write("dep/Cargo.toml", '[package]\nname = "dep"\nversion = "0.1.0"\nedition = "2021"\n');
  write("dep/build.rs", 'fn main() {\n    println!("cargo:rerun-if-changed=build.rs");\n}\n');
  write("dep/src/lib.rs", "pub fn base() -> u32 {\n    1\n}\n");
  write("tests/it.rs", "#[test]\nfn integration() {\n    assert_eq!(demo::answer(), 42);\n}\n");
  cargo("generate-lockfile", "--offline");
});

afterEach(() => rmSync(dir, { recursive: true, force: true }));

unix("a backlog is cleared untimed, then the timed pass removes only the alternative build and keeps the ordinary one", () => {
  // A backlog: an older configuration's builds, past the window. Nothing has
  // superseded them yet: the ordinary build measure.sh makes does that.
  cargo("test", "--no-run", "--locked", "--config", 'profile.dev.package."demo".opt-level = 1');
  backdate();
  // demo's builds under that configuration; dep's are the ordinary build's too.
  const backlog = entries().filter((e) => /\/(lib)?(demo|it)-/.test(e));
  expect(backlog.length).toBeGreaterThan(0);

  const result = join(dir, "result.json");
  writeFileSync(result, "");
  const r = measure({ ONEBUDGETSPEC_RESULT: result });
  expect(r.code, r.out).toBe(0);
  // The per-target line the declared pass prints, for both passes.
  expect(r.out.match(/cargo-prune-superseded: target: removed \d+ superseded build\(s\)/g)?.length, r.out).toBe(2);

  const report = JSON.parse(readFileSync(result, "utf8"));
  expect(typeof report.value).toBe("number");
  expect(report.value).toBeGreaterThanOrEqual(0);
  // The figure is the timed pass's own report; the backlog pass is evidence only.
  expect(report.detail).toMatch(/^entries walked: \d+; profile directories: 1; builds removed: [1-9]\d*; bytes freed: \d+;/);
  expect(report.detail).toMatch(/; untimed backlog pass \(evidence, not the figure\): [\d.e-]+ s, builds removed: [1-9]\d*;/);
  expect(report.detail).toMatch(/; entries removed: [1-9]\d*, all of the alternative build's [1-9]\d*; ordinary entries retained: all [1-9]\d*$/);

  // The backlog and the alternative build are gone; the timed pass removed only
  // the alternative build's entries.
  const lists = join(dir, "target/pool-maintenance-measure");
  const removed = readFileSync(join(lists, "removed.txt"), "utf8").split("\n").filter(Boolean);
  const alternative = readFileSync(join(lists, "alternative.txt"), "utf8").split("\n").filter(Boolean);
  expect(removed.length).toBeGreaterThan(0);
  expect(removed.filter((e) => !alternative.includes(e))).toEqual([]);
  const left = entries();
  expect(left.filter((e) => backlog.includes(e))).toEqual([]);
  expect(left.filter((e) => alternative.includes(`target/debug/${e}`))).toEqual([]);
  // The ordinary build is whole: building it again compiles nothing.
  const again = spawnSync("cargo", ["test", "--no-run", "--locked"], { cwd: dir, encoding: "utf8", env: env() });
  expect(again.status, again.stderr).toBe(0);
  expect(again.stderr).not.toContain("Compiling");
});

unix("a build cache older than the window, then a version change, is measured and keeps every build still in use", () => {
  // A cache as CI restores it: every build, and the source a fresh build does
  // not rebuild (dep, as a registry crate), past the 2-day window. The fresh
  // build rewrites none of dep's library, build script or script output, three
  // builds of one unit to the pruner, which keeps only the newest of those.
  cargo("test", "--no-run", "--locked");
  age(3, "target", "dep");
  const cached = entries().filter((e) => /\/(lib)?dep-/.test(e));
  expect(cached.length).toBeGreaterThan(3);
  // The release's version change: demo builds under new hashes.
  write("Cargo.toml", manifest("0.1.1"));
  cargo("update", "--offline", "-p", "demo");

  const result = join(dir, "result.json");
  writeFileSync(result, "");
  const r = measure({ ONEBUDGETSPEC_RESULT: result });
  expect(r.code, r.out).toBe(0);
  const report = JSON.parse(readFileSync(result, "utf8"));
  expect(report.detail).toMatch(/; untimed backlog pass \(evidence, not the figure\): [\d.e-]+ s, builds removed: [1-9]\d*;/);
  expect(report.detail).toMatch(/; entries removed: [1-9]\d*, all of the alternative build's [1-9]\d*; ordinary entries retained: all [1-9]\d*$/);
  // The timed pass removed only the alternative build, and none of dep's
  // builds: the alternative build never built dep, and nothing superseded it.
  const alternative = list("alternative.txt");
  expect(list("removed.txt").filter((e) => !alternative.includes(e))).toEqual([]);
  expect(alternative.filter((e) => /\/(lib)?dep-/.test(e))).toEqual([]);
  expect(entries().filter((e) => /\/(lib)?dep-/.test(e))).toEqual(list("after-backlog.txt").filter((e) => /\/(lib)?dep-/.test(e)).map((e) => e.replace(/^target\/debug\//, "")));
  const again = spawnSync("cargo", ["test", "--no-run", "--locked"], { cwd: dir, encoding: "utf8", env: env() });
  expect(again.status, again.stderr).toBe(0);
  expect(again.stderr).not.toContain("Compiling");
});

unix("a caller's cargo profile environment, as CI's Rust setup sets it, does not change the measured builds", () => {
  // CARGO_PROFILE_DEV_DEBUG=0 would override .cargo/config.toml's `debug = 1`,
  // making the ordinary build the alternative one, so it would supersede nothing.
  const result = join(dir, "result.json");
  writeFileSync(result, "");
  const r = measure({ ONEBUDGETSPEC_RESULT: result, CARGO_PROFILE_DEV_DEBUG: "0", CARGO_INCREMENTAL: "0" });
  expect(r.code, r.out).toBe(0);
  const report = JSON.parse(readFileSync(result, "utf8"));
  expect(report.detail).toMatch(/; entries removed: [1-9]\d*, all of the alternative build's [1-9]\d*; ordinary entries retained: all [1-9]\d*$/);
});

// A stand-in `name` running `body`, ahead of the real tools on PATH; returns
// that PATH.
function standIn(name, body) {
  const bin = join(dir, "stand-in");
  mkdirSync(bin, { recursive: true });
  const script = join(bin, name);
  writeFileSync(script, `#!/bin/sh\n${body}`);
  chmodSync(script, 0o755);
  return `${bin}${delimiter}${process.env.PATH}`;
}

// A stand-in pruner at pins.sh's pin whose passes run `body`, ahead of the
// real one on PATH; returns that PATH.
function standInPruner(body) {
  const want = readFileSync(join(REPO, "pool-maintenance/pins.sh"), "utf8").match(/^PRUNE_SUPERSEDED_VERSION="([^"]+)"/m)[1];
  return standIn("cargo-prune-superseded", `if [ "$1" = --version ]; then echo 'cargo-prune-superseded ${want}'; exit 0; fi\n${body}`);
}

unix("a scratch directory it cannot reset fails before anything builds, naming the fix", () => {
  const work = join(dir, "target/pool-maintenance-measure");
  mkdirSync(join(work, "old"), { recursive: true });
  chmodSync(work, 0o555);
  try {
    const r = measure({ ONEBUDGETSPEC_RESULT: join(dir, "result.json") });
    expect(r.code, r.out).toBe(1);
    expect(r.out).toContain(`cannot reset the scratch directory target/pool-maintenance-measure; check its permissions`);
    expect(existsSync(join(dir, "target/debug"))).toBe(false);
  } finally {
    chmodSync(work, 0o755);
  }
});

unix("a failed backlog pass fails the measurement, naming the fix", () => {
  const PATH = standInPruner('echo "cargo-prune-superseded: target: cannot read" >&2\nexit 1\n');
  const r = measure({ ONEBUDGETSPEC_RESULT: join(dir, "result.json"), PATH });
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain("cargo-prune-superseded: target: cannot read");
  expect(r.out).toContain("the untimed backlog pass (pool-maintenance/maintain.sh) failed (above); fix what the pruner names, then re-run just budgets-host.");
});

unix("a failed timed pass fails the measurement, naming the fix", () => {
  // The first (backlog) pass reports as the real pruner does; the second fails.
  const PATH = standInPruner(
    [
      'if [ "$ONEBUDGETSPEC_RESULT" != "$TIMED" ]; then',
      '  echo \'{"value":0.1,"detail":"entries walked: 1; profile directories: 1; builds removed: 0; bytes freed: 0"}\' >"$ONEBUDGETSPEC_RESULT"',
      "  exit 0",
      "fi",
      'echo "cargo-prune-superseded: target: cannot remove" >&2',
      "exit 1",
      "",
    ].join("\n"),
  );
  const result = join(dir, "result.json");
  const r = measure({ ONEBUDGETSPEC_RESULT: result, TIMED: result, PATH });
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain("cargo-prune-superseded: target: cannot remove");
  expect(r.out).toContain("the timed pass (pool-maintenance/maintain.sh) failed (above); fix what the pruner names, then re-run just budgets-host.");
});

// The real pruner's path, which a stand-in runs for the backlog pass.
function realPruner() {
  const r = spawnSync("bash", ["-c", "command -v cargo-prune-superseded"], { encoding: "utf8" });
  if (r.status !== 0) throw new Error("cargo-prune-superseded not found on PATH; run just bootstrap");
  return r.stdout.trim();
}

// measure.sh with a pruner whose backlog pass is the real one and whose timed
// pass runs `timed`, over the real builds, with `extra` in its environment.
function measureWithTimedPass(timed, extra = {}) {
  const PATH = standInPruner(`if [ "$ONEBUDGETSPEC_RESULT" != "$TIMED" ]; then exec '${realPruner()}' "$@"; fi\n${timed}\n`);
  const result = join(dir, "result.json");
  writeFileSync(result, "");
  return measure({ ...extra, ONEBUDGETSPEC_RESULT: result, TIMED: result, PATH });
}

unix("a timed pass that removes nothing fails the measurement", () => {
  const r = measureWithTimedPass(
    `echo '{"value":0.1,"detail":"entries walked: 1; profile directories: 1; builds removed: 0; bytes freed: 0"}' >"$ONEBUDGETSPEC_RESULT"`,
  );
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain("the timed pass removed no build, so it measured no superseded build; see target/pool-maintenance-measure/alternative.txt.");
});

unix("a timed pass that removes a build still the newest of its unit fails the measurement", () => {
  // Split debuginfo without incremental compilation (CI sets CARGO_INCREMENTAL=0)
  // leaves each build's codegen-unit files beside it: Linux's split debuginfo,
  // deps/it-<hash>.it.<cgu hash>-cgu.0.rcgu.dwo, and macOS's object files, the
  // same name ending .rcgu.o; a dash after the build's hash that must not end
  // its unit name.
  writeFileSync(join(dir, ".cargo/config.toml"), `${readFileSync(join(dir, ".cargo/config.toml"), "utf8")}split-debuginfo = "unpacked"\n`);
  // The real pass, then the ordinary build of demo's integration test too: the
  // build that superseded the alternative one.
  const r = measureWithTimedPass(`'${realPruner()}' "$@" || exit\nrm -rf target/debug/deps/it-*`, { CARGO_INCREMENTAL: "0" });
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain(
    "the timed pass removed entries still the newest of their unit, the ordinary builds that superseded the alternative build's: target/pool-maintenance-measure/newest-lost.txt.",
  );
  expect(list("newest-lost.txt").length).toBeGreaterThan(0);
  expect(list("newest-lost.txt").every((e) => e.startsWith("target/debug/deps/it-"))).toBe(true);
  const cgu = process.platform === "darwin" ? "o" : "dwo";
  expect(list("newest-lost.txt").some((e) => new RegExp(`^target/debug/deps/it-[0-9a-f]+\\.it\\.[0-9a-f]+-cgu\\.0\\.rcgu\\.${cgu}$`).test(e))).toBe(true);
  expect(list("unsuperseded-lost.txt")).toEqual([]);
});

unix("a timed pass that removes a build nothing superseded fails the measurement", () => {
  // The real pass, then dep's build, which the alternative build never built.
  const r = measureWithTimedPass(`'${realPruner()}' "$@" || exit\nrm -rf target/debug/.fingerprint/dep-*`);
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain(
    "the timed pass removed entries nothing superseded, of units the alternative build never built: target/pool-maintenance-measure/unsuperseded-lost.txt.",
  );
  expect(list("unsuperseded-lost.txt").length).toBeGreaterThan(0);
  expect(list("unsuperseded-lost.txt").every((e) => e.startsWith("target/debug/.fingerprint/dep-"))).toBe(true);
  expect(list("newest-lost.txt")).toEqual([]);
});

unix("a timed pass that reports removals but removes no entry fails the measurement", () => {
  const r = measureWithTimedPass(
    `echo '{"value":0.1,"detail":"entries walked: 1; profile directories: 1; builds removed: 3; bytes freed: 0"}' >"$ONEBUDGETSPEC_RESULT"`,
  );
  expect(r.code, r.out).toBe(1);
  expect(r.out).toContain(
    "the timed pass reported 3 build(s) removed but no entry is gone, so it measured no superseded build; see target/pool-maintenance-measure/alternative.txt.",
  );
});

// The steps between the passes, each failing on a stand-in for the one tool it
// alone runs, over the real builds and the real pruner.
for (const [step, tool, message] of [
  ["reading the clock for the refresh", "date", "date cannot give the current time; check the host's clock and date(1)."],
  [
    "refreshing the entries",
    "touch",
    "cannot refresh the build entries (listed in target/pool-maintenance-measure/after-backlog.txt); check their permissions, then re-run just budgets-host.",
  ],
  [
    "sorting the removed entries by unit",
    "paste",
    "cannot split the entries of target/pool-maintenance-measure/removed-not-alternative.txt by the units of target/pool-maintenance-measure/alternative.txt",
  ],
]) {
  unix(`a failure ${step} fails the measurement, naming the fix`, () => {
    const result = join(dir, "result.json");
    writeFileSync(result, "");
    const r = measure({ ONEBUDGETSPEC_RESULT: result, PATH: standIn(tool, `echo "${tool}: refused" >&2\nexit 1\n`) });
    expect(r.code, r.out).toBe(1);
    expect(r.out).toContain(`${tool}: refused`);
    expect(r.out).toContain(`measure: ${message}`);
  });
}
