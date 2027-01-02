import { expect } from "@playwright/test";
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

/** Four attempts that each wait 5 s for the SQLite lock, with pauses of 0.5, 1 and 2 s. */
const FAILURE_TIMEOUT_MS = 45_000;

for (const recovery of ["保存を再試行", "再読込"]) {
	test(`input survives a failed save and is saved by 「${recovery}」`, async ({ workspace }) => {
		const first = await workspace.start();
		const page = await first.open();
		await outline(page);
		const topic = await blockIdOf(page, TOPIC);
		const child = await blockIdOf(page, CHILD);
		const failure = page.locator('[data-error-kind="persist_failed"]');

		const allowWrites = workspace.blockWrites();
		await append(page, topic, "に保存できない追記");
		await expect(failure).toBeVisible({ timeout: FAILURE_TIMEOUT_MS });
		await expectStatus(page, "stopped");
		await append(page, child, "に停止中の追記");
		await expectStatus(page, "stopped");
		await expect(editorOf(page, topic)).toHaveValue(`${TOPIC}に保存できない追記`);

		allowWrites();
		await page.getByRole("button", { name: recovery }).click();
		await expect(failure).toHaveCount(0);
		await expectStatus(page, "saved");
		const recovered = await outline(page);
		await first.close();

		const second = await workspace.start();
		const reopened = await second.open();
		expect(await outline(reopened)).toEqual(recovered);
		await expect(editorOf(reopened, topic)).toHaveValue(`${TOPIC}に保存できない追記`);
		await expect(editorOf(reopened, child)).toHaveValue(`${CHILD}に停止中の追記`);
		await second.close();
	});
}
