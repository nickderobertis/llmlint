import { defineConfig, devices } from "@playwright/test";

// Every journey starts a server of its own on a free port, over a machine of its own.
export default defineConfig({
  testDir: "./tests",
  forbidOnly: true,
  retries: 0,
  fullyParallel: true,
  reporter: [["line"]],
  timeout: 60_000,
  expect: { timeout: 15_000 },
  use: { trace: "retain-on-failure", locale: "en-US" },
  projects: [
    {
      name: "desktop",
      testIgnore: "phone.spec.ts",
      use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } },
    },
    { name: "phone", testMatch: "phone.spec.ts", use: { ...devices["Pixel 7"] } },
  ],
  outputDir: "test-results",
});
