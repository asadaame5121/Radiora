import { expect } from "@playwright/test";
import { test } from "./desktop_app.ts";
import { append, blockIdOf, CHILD, expectStatus, outline, TOPIC } from "./outline_page.ts";

test("edited bodies and the outline come back after the app is closed and started again", async ({
	workspace,
}) => {
	const first = await workspace.start();
	const page = await first.open();
	const original = await outline(page);
	await append(page, await blockIdOf(page, TOPIC), "に追記 🌱");
	await expectStatus(page, "saved");
	await append(page, await blockIdOf(page, CHILD), "\n二行目 e\u0301");
	await expectStatus(page, "saved");
	const edited = await outline(page);
	expect(edited).not.toEqual(original);
	await first.close();

	const second = await workspace.start();
	const reopened = await second.open();
	expect(await outline(reopened)).toEqual(edited);
	await second.close();
});
