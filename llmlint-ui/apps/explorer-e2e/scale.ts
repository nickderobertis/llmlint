// How long each page takes to be ready over months of history: writes
// telemetry/explorer-scale.json, which budgets/explorer.mjs reports. It judges no figure.
//
// Each page is opened on a server started for it, three times, and the middle time counts,
// so that one hiccup of the host is not a figure. A page is ready when what a person came
// for is drawn, both tools' parts included; one discovery plugin registered with each tool
// never answers, so a page that waited for it would never be.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { HistoryList } from "@llmlint/sdk/types";
import type { TestSuites } from "@llmlint/test-sdk";
import { type Browser, chromium } from "@playwright/test";
import { built, environment, ONEVCS, plugin, run, type Served, start } from "./support/machine.ts";

declare global {
  interface Window {
    /** The moment each part of the page was drawn, as `watch` notes it. */
    noted?: Record<string, number>;
  }
}

const TELEMETRY = fileURLToPath(new URL("telemetry/explorer-scale.json", import.meta.url));
const TIMES = 3;
/** The suite runs, the cases and the case runs of budgets.yaml's workload; its lint history is the generator's own. */
const ONE_SUITE = ["one-suite", "500", "200", "5000"];

/** What must be drawn: this many at least of what each selector finds. */
type Needs = readonly (readonly [selector: string, count: number])[];

interface Page {
  address: string;
  /** What a person types into its search, from which it is then timed. */
  search?: string;
  llmlint: Needs;
  tests: Needs;
}

/** One opening of one page. */
interface Opening {
  /** Seconds until both tools' parts were ready, and until llmlint's was. */
  ready: number;
  llmlint_ready: number;
  /** The longest answer of the server's, and the longest of llmlint-test's in it. */
  server: number;
  llmlint_test: number;
  bytes: number;
  /** From the last answer to its being ready. */
  draw: number;
  server_peak_mb: number;
}

const region = (name: string) => `section[aria-label="${name}"]`;
const rows = (count: number, label = "") =>
  [`main table${label && `[aria-label^="${label}"]`} tbody tr`, count] as const;
// The tab is there once llmlint-test was found, whatever the page.
const TAB = ['nav[aria-label="llmlint"] a', 5] as const;

// llmlint's part of a page that is all llmlint-test's: the way to every other.
const SHELL = ['nav[aria-label="llmlint"] a', 4] as const;

const RULE = encodeURIComponent("github.com/example/rules-0/rules/0.yml#rule_0");
const TESTED = encodeURIComponent("github.com/example/rules-1/rules/1.yml#rule_1");
const CASE = "case 0 of github.com/example/project-0";

function pages(failing: string, largest: string): Record<string, Page> {
  return {
    overview: {
      address: "",
      llmlint: [rows(40, "Repositories"), rows(6, "Latest runs"), [`${region("Rules that failed most")} li`, 6]],
      tests: [TAB],
    },
    rules: { address: "/rules", llmlint: [rows(50)], tests: [TAB] },
    "rule search": { address: "/rules", search: "rule_399", llmlint: [rows(1)], tests: [TAB] },
    // The rule judged in half of the runs, and one the cases expect something of.
    "one rule": { address: `/rules/${RULE}`, llmlint: [rows(50, "History")], tests: [TAB] },
    "one tested rule": {
      address: `/rules/${TESTED}`,
      llmlint: [rows(50, "History")],
      tests: [TAB, [`${region("Test cases")} article ins, ${region("Test cases")} article code`, 1]],
    },
    runs: { address: "/runs", llmlint: [rows(50)], tests: [TAB] },
    "one run": {
      address: `/runs/${failing}`,
      llmlint: [
        [`article[aria-label="Run"] ${region("Diff")} code`, 1],
        [`article[aria-label="Run"] ${region("Failures")} li`, 1],
      ],
      tests: [TAB],
    },
    "test cases": { address: "/cases", llmlint: [], tests: [TAB, rows(100)] },
    "one case": {
      address: `/cases/case/${encodeURIComponent("github.com/example/project-0")}/${encodeURIComponent(CASE)}`,
      llmlint: [SHELL],
      tests: [TAB, rows(50, "Runs of this case"), [`${region("Diff")} code`, 1]],
    },
    "suite runs": {
      address: "/cases/suites",
      llmlint: [SHELL],
      tests: [TAB, ['[aria-label="Suite runs, newest first"] li', 50], ['article[aria-label="Suite run"] tbody tr', 9]],
    },
    "one suite run": {
      address: `/cases/suites/${largest}`,
      llmlint: [SHELL],
      tests: [TAB, ['article[aria-label="Suite run"] tbody tr', 200]],
    },
    storage: {
      address: "/storage",
      llmlint: [[`${region("llmlint storage")} tbody tr`, 40]],
      tests: [TAB, [`${region("llmlint-test storage")} tbody tr`, 1]],
    },
  };
}

/** Runs in the page: notes the moment each part is drawn, looking once for every frame. */
function watch([parts, searched]: [Record<string, Needs>, string | null]) {
  const noted: Record<string, number> = {};
  window.noted = noted;
  let from = 0;
  const drawn = (needs: Needs) =>
    needs.every(([selector, count]) => document.querySelectorAll(selector).length >= count) &&
    ![...document.querySelectorAll('main [role="status"]')].some((one) => one.textContent?.includes("Reading"));
  const look = () => {
    if (typeof searched === "string") {
      const field = document.querySelector<HTMLInputElement>('main input[type="search"]');
      if (from === 0 && field?.value === searched) from = performance.now();
      const all = [...document.querySelectorAll("main table tbody tr")];
      if (from === 0 || !all.every((row) => row.textContent?.includes(searched))) return requestAnimationFrame(look);
    }
    for (const [part, needs] of Object.entries(parts)) {
      if (!(part in noted) && drawn(needs)) noted[part] = performance.now() - from;
    }
    if (Object.keys(noted).length < Object.keys(parts).length) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}

/** Runs in the page: what its requests took. */
function requested() {
  const all = performance.getEntriesByType("resource") as PerformanceResourceTiming[];
  const [page] = performance.getEntriesByType("navigation") as PerformanceNavigationTiming[];
  // A question withdrawn for a newer one has no status, and nothing was answered to it.
  const answers = all.filter((one) => one.responseStatus > 0 && new URL(one.name).pathname.startsWith("/api/"));
  const timings = answers.map((one) => {
    const [timing] = one.serverTiming.filter(({ name }) => name === "llmlint" || name === "llmlint-test");
    if (!timing) throw new Error(`${one.name} says no Server-Timing of llmlint or llmlint-test`);
    return timing;
  });
  const longest = (some: PerformanceServerTiming[]) => Math.max(0, ...some.map(({ duration }) => duration));
  return {
    server: longest(timings),
    llmlint_test: longest(timings.filter(({ name }) => name === "llmlint-test")),
    bytes: all.reduce((sum, one) => sum + one.transferSize, page?.transferSize ?? 0),
    last: Math.max(...all.map((one) => one.responseEnd)),
  };
}

/** The most memory a process ever held. */
const peakMb = (pid: number) =>
  Number(/^VmHWM:\s+(\d+) kB/m.exec(readFileSync(`/proc/${pid}/status`, "utf8"))?.[1]) / 1000;

async function openOnce(browser: Browser, served: Served, { address, search, llmlint, tests }: Page): Promise<Opening> {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const watched: Parameters<typeof watch>[0] = [{ llmlint, tests }, search ?? null];
  await page.addInitScript(watch, watched);
  await page.goto(`${served.url}/#${address}`);
  if (search !== undefined) await page.getByRole("searchbox").fill(search);
  await page.waitForFunction(() => Object.keys(window.noted ?? {}).length === 2, null, {
    timeout: 20_000,
  });
  const noted = await page.evaluate(() => window.noted ?? {});
  const { last, ...took } = await page.evaluate(requested);
  await page.close();
  const ready = Math.max(noted.llmlint ?? Number.NaN, noted.tests ?? Number.NaN);
  return {
    ready: ready / 1000,
    llmlint_ready: (noted.llmlint ?? Number.NaN) / 1000,
    server: took.server / 1000,
    llmlint_test: took.llmlint_test / 1000,
    bytes: took.bytes,
    // A search is timed from its typing, and its answers from the page's opening.
    draw: search === undefined ? Math.max(0, ready - last) / 1000 : 0,
    server_peak_mb: peakMb(served.pid),
  };
}

const folder = mkdtempSync(join(tmpdir(), "llmlint-ui-scale-"));
const [history, suites, home] = [join(folder, "history"), join(folder, "suites"), join(folder, "home")];
mkdirSync(home);
const browser = await chromium.launch();
try {
  const env = environment(home);
  const generator = built("llmlint-history-scale");
  await Promise.all([
    run(generator, ["generate", history], env),
    run(built("llmlint-test-history-scale"), ["generate", suites, built("llmlint"), generator, ...ONE_SUITE], env),
  ]);
  const hanging = [plugin("llmlint", "--as", "hang"), plugin("llmlint-test", "--as", "hang")];
  const settings = [
    `history.dir=${suites}`,
    `llmlint.bin=${built("llmlint")}`,
    `history.discovery=${JSON.stringify([hanging[1]])}`,
  ];
  // Asked once first, as any machine with a history has been: the index of a history made
  // in one go is written by its first question.
  const over = ["--dir", history, "--no-discovery", "--format", "json"];
  const set = settings.slice(0, 2).flatMap((one) => ["--set", one]);
  const [runs, ran] = await Promise.all([
    run(built("llmlint"), ["history", "runs", "--sort", "failed", "--limit", "1", ...over], env),
    run(built("llmlint-test"), ["history", "suites", "--limit", "1000", "--format", "json", ...set], env),
  ]);
  const failing = (JSON.parse(runs) as HistoryList).rows[0]?.id ?? "";
  const { rows: listed } = JSON.parse(ran) as TestSuites;
  const largest = listed.toSorted((a, b) => b.case_count - a.case_count)[0]?.id ?? "";

  const args = ["--dir", history, "--discovery", JSON.stringify(hanging[0]), "--onevcs", ONEVCS];
  args.push("--llmlint-test", built("llmlint-test"), ...settings.flatMap((one) => ["--llmlint-test-set", one]));
  const figures: Record<string, Opening> = {};
  for (const [name, page] of Object.entries(pages(failing, largest))) {
    const openings: Opening[] = [];
    for (let time = 0; time < TIMES; time += 1) {
      const served = await start(args, { ...env, PATH: process.env.PATH }, home);
      try {
        openings.push(await openOnce(browser, served, page));
      } catch (error) {
        throw new Error(`${name} was never ready: ${error}`);
      } finally {
        await served.stop();
      }
    }
    const middle = openings.toSorted((a, b) => a.ready - b.ready)[Math.floor(TIMES / 2)];
    if (middle) figures[name] = middle;
  }
  const listedPages: unknown = JSON.parse(readFileSync(new URL("budgets/pages.json", import.meta.url), "utf8"));
  if (JSON.stringify(Object.keys(figures)) !== JSON.stringify(listedPages)) {
    throw new Error("scale.ts and budgets/pages.json name different pages; bring them together, then rerun");
  }
  const slowest = Math.max(...Object.values(figures).map(({ ready }) => ready));
  mkdirSync(fileURLToPath(new URL("telemetry", import.meta.url)), { recursive: true });
  writeFileSync(TELEMETRY, `${JSON.stringify({ schema_version: 1, slowest, pages: figures }, null, 2)}\n`);
} finally {
  await browser.close();
  rmSync(folder, { recursive: true, force: true });
}
