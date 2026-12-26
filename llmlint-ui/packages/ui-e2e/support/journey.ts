// What the browser journeys share: a page of the packed consumer over a made-up history served
// beside it, opened at that history's time.
import {
  busyHistory,
  exampleHistory,
  type FixtureHistory,
  type FixtureServer,
  serveHistory,
  withSources,
  workshopHistory,
} from "@llmlint/ui-fixtures";
import { test as base, expect, type Locator, type Page } from "@playwright/test";
import { consumerFile } from "./consumer.ts";

export { expect };

/** Opens pages of the consumer over one history. */
export interface Journey {
  server: FixtureServer;
  /** Open one component's page, by its query. */
  gallery: (query: string) => Promise<void>;
  /** Open the explorer at an address of its own, such as `/rules`. */
  explorer: (address?: string, query?: string) => Promise<void>;
}

const HISTORIES = {
  workshop: workshopHistory,
  example: exampleHistory,
  busy: () => busyHistory(),
  sources: () => withSources(workshopHistory()),
};

/** A journey takes `history` by name, or changes the one it is given with `change.to` (an object, since
 * Playwright would call a bare function as a fixture). */
export const test = base.extend<{
  history: keyof typeof HISTORIES;
  change: { to: (history: FixtureHistory) => FixtureHistory };
  journey: Journey;
}>({
  history: ["workshop", { option: true }],
  change: [{ to: (history) => history }, { option: true }],

  journey: async ({ page, history: name, change }, use) => {
    const history = change.to(HISTORIES[name]());
    const server = await serveHistory(history, consumerFile);
    await page.clock.setFixedTime(history.now);
    await use({
      server,
      gallery: async (query) => {
        await page.goto(`${server.url}/gallery.html?${query}`);
      },
      explorer: async (address = "", query = "") => {
        await page.goto(`${server.url}/explorer.html?${query}#${address}`);
      },
    });
    await server.close();
  },
});

/** Whether the page scrolls sideways, or anything in `within` is cut off. */
export async function overflowing(page: Page, within: Locator): Promise<string[]> {
  const sideways = await page.evaluate(() => {
    const { scrollWidth, clientWidth } = document.documentElement;
    return scrollWidth > clientWidth + 1 ? [`the page is ${scrollWidth - clientWidth}px too wide`] : [];
  });
  const cut = await within.evaluate((root) => {
    const edge = root.getBoundingClientRect();
    const found: string[] = [];
    for (const element of root.querySelectorAll<HTMLElement>("*")) {
      const style = getComputedStyle(element);
      // What only a screen reader is told is drawn in one pixel on purpose.
      if (element.closest(".llmlint-visually-hidden, thead, title") || style.display === "none") continue;
      const box = element.getBoundingClientRect();
      if (box.width === 0) continue;
      const name = `${element.tagName}.${element.getAttribute("class")} ${element.textContent?.slice(0, 40)}`;
      if (box.right > edge.right + 1 || box.left < edge.left - 1) found.push(`outside: ${name}`);
      if (style.overflowX !== "visible" && element.scrollWidth > element.clientWidth + 1) found.push(`cut: ${name}`);
    }
    return found;
  });
  return [...sideways, ...cut];
}

/** What a person copies who drags from the start of `first` to the end of `last`. */
export async function copied(page: Page, first: Locator, last = first): Promise<string> {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await first.scrollIntoViewIfNeeded();
  const start = await first.boundingBox();
  if (!start) throw new Error("what to copy from is not on the page");
  await page.mouse.move(start.x + 1, start.y + 8);
  await page.mouse.down();
  await last.scrollIntoViewIfNeeded();
  const end = await last.boundingBox();
  if (!end) throw new Error("what to copy to is not on the page");
  await page.mouse.move(end.x + end.width - 3, end.y + end.height - 4, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.press("ControlOrMeta+c");
  return page.evaluate(() => navigator.clipboard.readText());
}
