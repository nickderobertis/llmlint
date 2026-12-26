import { bigPatch, LANGUAGES_PATCH, PAYMENT_PATCH, RUN, UNLINED, violation, WORDS_PATCH } from "@llmlint/ui-fixtures";
import type { Locator } from "@playwright/test";
import { copied, expect, test } from "../support/journey.ts";

/** A line of a file's diff, by the words it holds. */
const lineOf = (file: Locator, text: string) => file.getByRole("code").filter({ hasText: text });

const colourOf = (target: Locator) => target.evaluate((element) => getComputedStyle(element).color);

/** The colour the page gives the characters `text` in `line`. */
const colourAt = (line: Locator, text: string) =>
  line.evaluate((element, wanted) => {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.textContent?.includes(wanted) && node.parentElement) return getComputedStyle(node.parentElement).color;
    }
    return `no ${wanted}`;
  }, text);

// A word of each language on a removed, an added and a context line, and what kind of word it is.
const TOKENS = [
  { file: "src/limits.ts", changed: "const", context: ["import", "import { cart }"], kind: "keyword" },
  { file: "src/limits.rs", changed: "const", context: ["use", "use crate"], kind: "keyword" },
  { file: "src/limits.py", changed: "def", context: ["from", "from cart"], kind: "keyword" },
  { file: "config/limits.yml", changed: "limit:", context: ["name:", "name:"], kind: "attr" },
  { file: "docs/limits.md", changed: "`", context: ["# Limits", "# Limits"], kind: "string" },
] as const;

for (const theme of ["light", "dark"]) {
  test(`five languages are coloured on every kind of line in ${theme}, an unknown one is plain, and no other host is asked`, async ({
    page,
    journey,
  }) => {
    const hosts = new Set<string>();
    page.on("request", (request) => hosts.add(new URL(request.url()).host));
    await journey.gallery(`view=diff&id=${RUN.languages}&theme=${theme}`);
    const palette = await page.evaluate(() => {
      const read = (name: string) => {
        const probe = document.createElement("i");
        probe.style.color = `var(--llmlint-code-${name})`;
        document.body.append(probe);
        const { color } = getComputedStyle(probe);
        probe.remove();
        return color;
      };
      return { keyword: read("keyword"), attr: read("attr"), string: read("string"), title: read("title") };
    });
    for (const { file, changed, context, kind } of TOKENS) {
      const section = page.getByRole("region", { name: file });
      await expect.poll(() => colourAt(lineOf(section, "20"), changed), file).toBe(palette[kind]);
      expect(await colourAt(lineOf(section, "50"), changed), file).toBe(palette[kind]);
      const [word, line] = context;
      expect(await colourAt(lineOf(section, line), word), file).toBe(
        file.endsWith(".md") ? palette.title : palette[kind],
      );
    }
    const unknown = page.getByRole("region", { name: "data/limits.unknownkind" });
    const plain = await colourOf(lineOf(unknown, "const kept"));
    expect(await colourAt(lineOf(unknown, "const kept"), "const")).toBe(plain);
    expect([...hosts]).toEqual([new URL(journey.server.url).host]);
  });
}

test("the text copied from a diff is the diff's own", async ({ page, journey }) => {
  await journey.gallery(`view=diff&id=${RUN.languages}`);
  const files = page.getByRole("region");
  await expect(files).toHaveCount(6);
  expect(`${await copied(page, files.first(), files.last())}\n`).toBe(LANGUAGES_PATCH);
  // With notes between its lines too.
  await journey.gallery(`view=run&id=${RUN.six}`);
  const file = page.getByRole("region", { name: "src/checkout/payment.tsx" });
  await expect(file.getByRole("note")).toHaveCount(2);
  expect(`${await copied(page, file)}\n`).toBe(PAYMENT_PATCH);
});

test("a binary, mode-only, empty or moved file is shown under its own name, quoted by git or not", async ({
  page,
  journey,
}) => {
  const diff = journey.server.history.diffs[RUN.languages];
  if (!diff) throw new Error("the workshop holds this diff");
  diff.patch = UNLINED.map(({ patch }) => patch).join("");
  await journey.gallery(`view=diff&id=${RUN.languages}`);
  await expect(page.getByRole("region")).toHaveCount(UNLINED.length);
  for (const { path, from, said } of UNLINED) {
    const file = page.getByRole("region", { name: path, exact: true });
    await expect(file.getByRole("paragraph")).toHaveText([`${from ? `${from} → ` : ""}${path} +0 −0`, said]);
  }
});

test("a grammar that does not load leaves its file plain, readable and copied as it is", async ({ page, journey }) => {
  journey.server.withheld = /\/assets\/rust-[^/]*\.js$/;
  await journey.gallery(`view=diff&id=${RUN.languages}`);
  const python = page.getByRole("region", { name: "src/limits.py" });
  const plain = await colourOf(python);
  await expect.poll(() => colourAt(lineOf(python, "20"), "def")).not.toBe(plain);
  const rust = page.getByRole("region", { name: "src/limits.rs" });
  expect(await colourAt(lineOf(rust, "50"), "const")).toBe(plain);
  expect(LANGUAGES_PATCH).toContain(await copied(page, rust));
});

test("only the words that differ are marked, by more than colour, and told to a screen reader", async ({
  page,
  journey,
}) => {
  await journey.gallery(`view=run&id=${RUN.words}`);
  const file = page.getByRole("region", { name: "src/words.ts" });
  await expect(file).toBeVisible();
  const marked = async (line: string, role: "insertion" | "deletion") =>
    lineOf(file, line).getByRole(role).allTextContents();
  expect(await marked("const total", "deletion")).toEqual(["total"]);
  expect(await marked("const amount", "insertion")).toEqual(["amount"]);
  expect(await marked("The cart is full", "deletion")).toEqual(["is", "full"]);
  expect(await marked("The cart holds", "insertion")).toEqual(["holds", "fifty lines"]);
  for (const line of ["for (const line", "render(count)", "await store.save", "new Saved"]) {
    await expect(lineOf(file, line).getByRole("insertion").or(lineOf(file, line).getByRole("deletion"))).toHaveCount(0);
  }
  await expect(file.getByRole("insertion").first()).toHaveCSS("text-decoration-line", "underline");
  await expect(file.getByText("Line 2, removed. Removed words: total.")).toBeAttached();
  await expect(file.getByText("Line 21, added. Added words: holds, fifty lines.")).toBeAttached();
  // The violation's own line holds changed words and language colours too, and its outline shows over both.
  const line = lineOf(file, "The cart holds").locator("..");
  // The outline is a drawn mark with no role; what it says to a screen reader is the note asserted below.
  const outline = line.locator('[data-tone="fail"]');
  await expect(outline).toBeVisible();
  await expect(outline).toHaveCSS("border-left-style", "solid");
  await expect(file.getByRole("note")).toContainText("Say how many more fit.");
  expect(WORDS_PATCH).toContain('+fail("The cart holds fifty lines.");');
});

test("a violation deep in a large file is drawn and reached at once", async ({ page, journey }) => {
  const { runs, diffs } = journey.server.history;
  const run = runs.find((each) => each.id === RUN.six);
  const diff = diffs[RUN.big];
  if (!run?.diff || !diff?.diff) throw new Error("the workshop holds these runs");
  run.diff = diff.diff;
  diffs[run.id] = { ...diff, run: run.id };
  for (const outcome of run.outcomes) {
    if (outcome.outcome === "fail") outcome.violations = [violation("src/generated.ts", 40_000, "Far down.")];
  }
  await journey.explorer(`/runs/${run.id}`);
  await page.getByRole("link", { name: "src/generated.ts:40000" }).first().click();
  await expect(page.locator(":focus")).toContainText("entry39999");
  await expect(page.locator(":focus")).toBeInViewport();
  await expect(page.getByRole("note").filter({ hasText: "Far down." }).first()).toBeInViewport();
});

test("a 4 MB diff and a line of 100,000 characters are readable at once, and say what is plain", async ({
  page,
  journey,
}) => {
  expect(bigPatch().length).toBeGreaterThan(4_000_000);
  await journey.gallery(`view=diff&id=${RUN.big}`);
  const long = page.getByRole("region", { name: "src/table.ts" });
  await expect(long).toContainText("A line too long to colour is plain.");
  expect(await lineOf(long, "const table").textContent()).toContain("0123456789".repeat(10_000));
  const generated = page.getByRole("region", { name: "src/generated.ts" });
  await expect(generated).toContainText("This file is too large to colour, so it is plain.");
  await expect(lineOf(generated, "entry0 =")).toBeVisible();
  // The page still answers a person: a small file is coloured and the far end can be reached and read.
  const small = page.getByRole("region", { name: "src/small.ts" });
  const plain = await colourOf(small);
  await expect.poll(() => colourAt(lineOf(small, "const first"), "const")).not.toBe(plain);
  // The page grows as what is near is laid out, so its end may take more than one press.
  await expect(async () => {
    await page.keyboard.press("End");
    await expect(generated.getByText('"generated entry 61999"')).toBeInViewport({ timeout: 1_000 });
  }).toPass();
});
