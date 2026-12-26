import { afterEach, beforeEach, setSystemTime } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import { NOW } from "@llmlint/ui-fixtures";

declare global {
  /** React reads this to know `act()` is in use, so it warns about updates outside one. */
  var IS_REACT_ACT_ENVIRONMENT: boolean | undefined;
}

// The document's own fetch would hold every request to a page's origin.
const { AbortController, AbortSignal, fetch, Response } = globalThis;
GlobalRegistrator.register({ url: "http://page.invalid/" });
Object.assign(globalThis, { AbortController, AbortSignal, fetch, Response, IS_REACT_ACT_ENVIRONMENT: true });

// Every test runs at the time the made-up histories were left.
beforeEach(() => {
  setSystemTime(new Date(NOW));
});

// Registered before any test file loads, so it runs after the tests of every file.
afterEach(async () => {
  const { cleanup } = await import("./render.tsx");
  await cleanup();
});
