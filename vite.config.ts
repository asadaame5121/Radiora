import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { desktopHmrProxyPlugin } from "./scripts/desktop_hmr_proxy_plugin.ts";
import { mockUiPlugin } from "./scripts/mock_ui_plugin.ts";

export default defineConfig(({ mode }) => ({
	plugins: [desktopHmrProxyPlugin(), mode === "mock" ? mockUiPlugin() : null, svelte()].filter(
		(plugin) => plugin !== null,
	),
	resolve: mode === "test" ? { conditions: ["browser"] } : undefined,
	// Generated output and spikes hold tens of thousands of files; watching them blocked the first
	// page for minutes on Windows.
	server: {
		watch: {
			ignored: ["target", "spikes", "reports", "coverage", "dist*", ".agents", ".opencode"].map(
				(directory) => `${import.meta.dirname.replaceAll("\\", "/")}/${directory}/**`,
			),
		},
	},
	build: { target: "es2022" },
}));
