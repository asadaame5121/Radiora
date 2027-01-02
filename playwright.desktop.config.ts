import { defineConfig } from "@playwright/test";

/** End-to-end tests of the built v3 app. Build it first: `mise run test:desktop` does both. */
export default defineConfig({
	testDir: "tests/desktop",
	outputDir: "test-results/desktop",
	fullyParallel: false,
	workers: 1,
	retries: 0,
	forbidOnly: Boolean(process.env.CI),
	timeout: 120_000,
	globalTimeout: process.env.CI ? 10 * 60_000 : undefined,
	expect: { timeout: 15_000 },
	reporter: process.env.CI ? [["line"], ["github"]] : "list",
});
