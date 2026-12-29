/**
 * Builds what the desktop end-to-end tests (`tests/desktop`) run: the v3 page, the desktop app with
 * that page embedded, and the writer of the synthetic workspace. Run with node. It uses its own
 * Cargo target directory, so the development build keeps its own configuration.
 */
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { build } from "vite";
import { V3_PAGE_CONFIG } from "./v3_page_config.ts";

const ROOT = resolve(import.meta.dirname, "..");
const TARGET_DIR = "target/e2e";

if (process.platform !== "win32") {
	throw new Error("The desktop end-to-end tests drive WebView2 and run on Windows only.");
}

await build({
	root: ROOT,
	build: {
		outDir: "dist-v3",
		emptyOutDir: true,
		rollupOptions: { input: resolve(ROOT, "v3.html") },
	},
});
// Cargo does not see changes of the embedded page, so always rebuild the crate that embeds it.
cargo("clean", "-p", "radiora-desktop");
// `custom-protocol` makes Tauri serve the embedded page instead of the Vite dev server.
cargo("build", "-p", "radiora-desktop", "--locked", "--features", "tauri/custom-protocol");
cargo(
	"build",
	"-p",
	"radiora-infra",
	"--locked",
	"--features",
	"test-support",
	"--example",
	"write_fixture",
);

function cargo(command: string, ...args: string[]): void {
	const config = { ...V3_PAGE_CONFIG, build: { frontendDist: "../../dist-v3" } };
	const { status, error } = spawnSync("cargo", [command, "--target-dir", TARGET_DIR, ...args], {
		cwd: ROOT,
		env: { ...process.env, TAURI_CONFIG: JSON.stringify(config) },
		stdio: "inherit",
	});
	if (status !== 0) throw new Error(`cargo ${command} failed (exit ${status}).`, { cause: error });
}
