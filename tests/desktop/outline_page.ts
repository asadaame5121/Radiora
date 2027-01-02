import { expect, type Locator, type Page } from "@playwright/test";

/** Bodies of the synthetic workspace (`bodies` in radiora-infra `workspace/fixture.rs`). */
export const TOPIC = "二つ目のTopic";
export const CHILD = "参照項目の子";
const REFERENCE_HEADING = "固有見出し";

/** The rows as the user sees them, in order: nesting, and the editable body or the reference item. */
export async function outline(page: Page): Promise<unknown[]> {
	await expect(page.getByRole("treeitem").first()).toBeVisible();
	const rows = await page.getByRole("treeitem").evaluateAll((elements) =>
		elements.map((row) => ({
			id: row.getAttribute("data-outline-row-id"),
			level: row.getAttribute("aria-level"),
			body: row.querySelector("textarea")?.value ?? null,
			reference: row.querySelector("[data-reference-state]")?.parentElement?.innerText ?? null,
		})),
	);
	// Otherwise a renamed attribute would leave reference items out of the comparison unnoticed.
	expect(rows).toContainEqual(
		expect.objectContaining({ reference: expect.stringContaining(REFERENCE_HEADING) }),
	);
	return rows;
}

/** The ID of the Block that shows `body`; it stays the same while the body changes. */
export async function blockIdOf(page: Page, body: string): Promise<string> {
	const row = page.getByRole("treeitem").filter({ hasText: body });
	const id = await row.getAttribute("data-outline-row-id");
	if (!id) throw new Error(`The row of "${body}" has no Block ID.`);
	return id;
}

export function editorOf(page: Page, blockId: string): Locator {
	return page.locator(`textarea[data-item-id="${blockId}"]`);
}

/** Types at the end of a body, which selects the Block. Does not wait for the save. */
export async function append(page: Page, blockId: string, addition: string): Promise<void> {
	const row = page.locator(`[data-outline-row-id="${blockId}"]`);
	const editor = editorOf(page, blockId);
	const before = await editor.inputValue();
	await row.locator(".overtype-preview").click();
	await expect(editor).toBeFocused();
	await editor.press("Control+End");
	await page.keyboard.insertText(addition);
	await expect(editor).toHaveValue(before + addition);
}

/** The save status of the selected Block. */
export async function expectStatus(page: Page, status: string): Promise<void> {
	await expect(page.locator("[data-save-status]")).toHaveAttribute("data-save-status", status);
}
