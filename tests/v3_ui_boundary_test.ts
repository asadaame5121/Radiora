import { assert, assertEquals } from "jsr:@std/assert@1";

/** Guards the v3 frontend boundary: one IPC adapter, and no storage or v2 backend imports. */
const SRC = new URL("../src/", import.meta.url);
const ADAPTER = "v3/tauri_saved_workspace_adapter.ts";
const SPECIFIER = /(?:from\s+|import\s*\(?\s*)["']([^"']+)["']/g;

async function sources(dir: string): Promise<string[]> {
	const found: string[] = [];
	for await (const entry of Deno.readDir(new URL(dir, SRC))) {
		if (entry.isDirectory) found.push(...(await sources(`${dir}${entry.name}/`)));
		else if (/\.(ts|svelte)$/.test(entry.name)) found.push(dir + entry.name);
	}
	return found;
}

async function imports(path: string): Promise<string[]> {
	const text = await Deno.readTextFile(new URL(path, SRC));
	return [...text.matchAll(SPECIFIER)].map((match) => match[1]);
}

Deno.test("only the v3 adapter imports @tauri-apps", async () => {
	const importers: string[] = [];
	for (const path of await sources("")) {
		if ((await imports(path)).some((name) => name.startsWith("@tauri-apps/"))) importers.push(path);
	}
	assertEquals(importers, [ADAPTER]);
});

Deno.test("v3 modules import only v3, shared UI parts and approved packages", async () => {
	const allowed = [/^\.\//, /^\.\.\/(ui|shared)\//, /^svelte(\/|$)/, /^valibot$/];
	const paths = await sources("v3/");
	assert(paths.length > 0);
	for (const path of paths) {
		const refused = (await imports(path)).filter(
			(name) => !allowed.some((rule) => rule.test(name)) && !name.startsWith("@tauri-apps/"),
		);
		assertEquals(refused, [], path);
	}
});
