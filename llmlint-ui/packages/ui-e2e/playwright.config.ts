import { defineConfig, devices } from "@playwright/test";

// Every journey serves the packed consumer itself (support/journey.ts) on a port the system
// chooses, so two checkouts on one host never answer each other's browser.
export default defineConfig({
  testDir: "./tests",
  globalSetup: "./support/global-setup.ts",
  forbidOnly: true,
  retries: 0,
  fullyParallel: true,
  reporter: [["line"]],
  timeout: 60_000,
  use: { trace: "retain-on-failure", timezoneId: "UTC", locale: "en-US" },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } }],
  outputDir: "test-results",
});
