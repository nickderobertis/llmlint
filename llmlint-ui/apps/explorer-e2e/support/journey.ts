import { test as base, expect, type Page } from "@playwright/test";
import { Machine, type Served, type Serving } from "./machine.ts";

export { expect };

/** A page of the served explorer, over a machine of the journey's own. */
export interface Journey {
  machine: Machine;
  /** Serve the machine as `serving` says, and open the page at `address`. */
  open: (address?: string, serving?: Serving) => Promise<Served>;
  /** Go to another address of the page. */
  goto: (address: string) => Promise<void>;
}

export const test = base.extend<{ journey: Journey }>({
  journey: async ({ page }, use) => {
    const machine = await Machine.recorded();
    let served: Served | undefined;
    const goto = async (address: string) => {
      if (!served) throw new Error("nothing is served yet");
      await page.goto(`${served.url}/#${address}`);
    };
    await use({
      machine,
      goto,
      open: async (address = "", serving = {}) => {
        served = await machine.serve(serving);
        await goto(address);
        return served;
      },
    });
    await page.close();
    await machine.stop();
  },
});

export const RULE = "github.com/acme/shared-rules/rules/shared.yml#errors_say";
export const rulePage = (rule = RULE) => `/rules/${encodeURIComponent(rule)}`;
export const casePage = (name: string) => `/cases/case/${encodeURIComponent("github.com/acme/shop")}/${name}`;

export const tabs = (page: Page) => page.getByRole("navigation", { name: "llmlint" }).getByRole("link");
export const heading = (page: Page) => page.getByRole("heading", { level: 1 });
/** The rows of a table, or of all, without their headings. */
export const rowsOf = (page: Page, name?: string | RegExp) =>
  page
    .getByRole("table", name === undefined ? {} : { name })
    .getByRole("row")
    .filter({ has: page.getByRole("cell") });

/** Every request to the API, by its route. */
export function requests(page: Page): string[] {
  const asked: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname.startsWith("/api")) asked.push(pathname.slice("/api".length));
  });
  return asked;
}
