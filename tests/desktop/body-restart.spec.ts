import { expect, type Locator, type Page } from "@playwright/test";
import { test } from "./desktop_app.ts";

/** Bodies of the synthetic workspace (`bodies` in radiora-infra `workspace/fixture.rs`). */
const TOPIC = "二つ目のTopic";
const CHILD = "参照項目の子";
const REFERENCE_HEADING = "固有見出し";

function editorOf(row: Locator): Locator {
	return row.locator("textarea[data-item-id]");
}

/** The rows as the user sees them, in order: nesting, and the editable body or the reference item. */
async function outline(page: Page): Promise<unknown[]> {
	await expect(page.getByRole("treeitem").first()).toBeVisible();
	return page.getByRole("treeitem").evaluateAll((rows) =>
		rows.map((row) => ({
			id: row.getAttribute("data-outline-row-id"),
			level: row.getAttribute("aria-level"),
			body: row.querySelector("textarea")?.value ?? null,
			reference: row.querySelector("[data-reference-state]")?.parentElement?.innerText ?? null,
		})),
	);
}

/** Appends to the row that shows `body`, as typed input, and waits until the app reports a save. */
async function append(page: Page, body: string, addition: string): Promise<void> {
	const row = page.getByRole("treeitem").filter({ hasText: body });
	const editor = editorOf(row);
	await row.locator(".overtype-preview").click();
	await expect(editor).toBeFocused();
	await editor.press("Control+End");
	await page.keyboard.insertText(addition);
	await expect(editor).toHaveValue(body + addition);
	await expect(page.locator("[data-save-status]")).toHaveAttribute("data-save-status", "saved");
}

test("edited bodies and the outline come back after the app is closed and started again", async ({
	workspace,
}) => {
	const first = await workspace.start();
	const page = await first.open();
	const original = await outline(page);
	// Otherwise a renamed attribute would leave reference items out of the comparison unnoticed.
	expect(original).toContainEqual(
		expect.objectContaining({ reference: expect.stringContaining(REFERENCE_HEADING) }),
	);
	await append(page, TOPIC, "に追記 🌱");
	await append(page, CHILD, "\n二行目 e\u0301");
	const edited = await outline(page);
	expect(edited).not.toEqual(original);
	await first.close();

	const second = await workspace.start();
	const reopened = await second.open();
	expect(await outline(reopened)).toEqual(edited);
	await second.close();
});
