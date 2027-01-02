import { randomUUID } from "node:crypto";
import { expect, type Page } from "@playwright/test";
import * as v from "valibot";
import { SavedWorkspaceSchema } from "../../src/v3/saved_workspace_dto.ts";
import { test } from "./desktop_app.ts";
import {
	append,
	blockIdOf,
	CHILD,
	editorOf,
	expectStatus,
	outline,
	TOPIC,
} from "./outline_page.ts";

declare global {
	interface Window {
		/** Present in every Tauri page; `@tauri-apps/api` calls the same function. */
		__TAURI_INTERNALS__: { invoke(command: string, args: object): Promise<unknown> };
	}
}

/** Calls a command of the app directly, as another editing place of the same workspace would. */
function invoke(page: Page, command: string, request: object): Promise<unknown> {
	return page.evaluate(([name, args]) => window.__TAURI_INTERNALS__.invoke(name, args), [
		command,
		{ request },
	] as const);
}

async function savedBlock(page: Page, blockId: string) {
	const { topics } = v.parse(SavedWorkspaceSchema, await invoke(page, "read_saved_workspace", {}));
	const block = topics.flatMap(({ blocks }) => blocks).find(({ id }) => id === blockId);
	if (block?.kind !== "block") throw new Error(`No Block ${blockId} is saved.`);
	return block;
}

/** Saves over the version the screen shows; the screen does not learn about it. */
async function saveElsewhere(page: Page, blockId: string, body: string): Promise<void> {
	const { bodyVersion } = await savedBlock(page, blockId);
	await invoke(page, "save_block_body", {
		requestId: randomUUID(),
		blockId,
		baseBodyVersion: bodyVersion,
		body,
	});
}

test("a conflicting edit is kept until the user overwrites or discards it", async ({
	workspace,
}) => {
	const first = await workspace.start();
	const page = await first.open();
	await outline(page);
	const conflict = page.locator('[data-draft-issue="conflict"]');

	const topic = await blockIdOf(page, TOPIC);
	await saveElsewhere(page, topic, "他の操作の本文 1");
	await append(page, topic, "に自分の追記");
	await expect(conflict).toContainText("他の操作の本文 1");
	await expect(conflict).toContainText(`${TOPIC}に自分の追記`);
	await expectStatus(page, "conflict");
	await expect(editorOf(page, topic)).toHaveValue(`${TOPIC}に自分の追記`);
	expect((await savedBlock(page, topic)).body).toBe("他の操作の本文 1");
	await conflict.getByRole("button", { name: "自分の内容で上書き" }).click();
	await expect(conflict).toHaveCount(0);
	await expectStatus(page, "saved");

	const child = await blockIdOf(page, CHILD);
	await saveElsewhere(page, child, "他の操作の本文 2");
	await append(page, child, "に捨てる追記");
	await expect(conflict).toContainText("他の操作の本文 2");
	await conflict.getByRole("button", { name: "自分の入力を破棄" }).click();
	await expect(conflict).toHaveCount(0);
	await expect(editorOf(page, child)).toHaveValue("他の操作の本文 2");
	const decided = await outline(page);
	await first.close();

	const second = await workspace.start();
	const reopened = await second.open();
	expect(await outline(reopened)).toEqual(decided);
	await expect(editorOf(reopened, topic)).toHaveValue(`${TOPIC}に自分の追記`);
	await expect(editorOf(reopened, child)).toHaveValue("他の操作の本文 2");
	await second.close();
});
