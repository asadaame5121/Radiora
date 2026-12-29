import type { Meta, StoryObj } from "@storybook/svelte-vite";
import { expect, fireEvent, userEvent, waitFor, within } from "storybook/test";
import contract from "../crates/radiora-desktop/contract/saved_workspace.json";
import type { BlockBodyPort } from "../src/v3/block_body_port.ts";
import { BlockBodyEditController } from "../src/v3/block_body_edit_controller.svelte.ts";
import { SavedOutlineController } from "../src/v3/saved_outline_controller.svelte.ts";
import type { SavedWorkspacePort } from "../src/v3/saved_workspace_port.ts";
import SavedOutlineScreen from "../src/v3/SavedOutlineScreen.svelte";
import { createTauriWorkspaceAdapter } from "../src/v3/tauri_workspace_adapter.ts";
import { FakeWorkspaceBackend } from "../vitest/v3/fake_workspace_backend.ts";
import { uuid } from "../vitest/v3/saved_workspace_fixture.ts";

type Reply = () => Promise<unknown>;

function screenOn(port: SavedWorkspacePort & BlockBodyPort) {
	const controller = new SavedOutlineController(port);
	return { controller, editing: new BlockBodyEditController(port, controller) };
}

/** The real adapter and controllers over scripted reads; the last reply repeats. */
function screenReading(...replies: Reply[]) {
	let index = 0;
	return screenOn(
		createTauriWorkspaceAdapter((command) =>
			command === "read_saved_workspace"
				? replies[Math.min(index++, replies.length - 1)]()
				: Promise.resolve({ reopened: false }),
		),
	);
}

const saved: Reply = () => Promise.resolve(contract);
const busy: Reply = () =>
	Promise.reject({ kind: "busy", message: "保存中のため読み込めませんでした。", blockId: null });

const meta = {
	title: "V3/SavedOutlineScreen",
	component: SavedOutlineScreen,
	args: screenReading(saved),
	parameters: {
		a11y: {
			// Experimental axe rule, outside the WCAG A/AA gate: the shared Markdown preview is named
			// after its action, not after the text it shows.
			config: { rules: [{ id: "label-content-name-mismatch", enabled: false }] },
		},
	},
} satisfies Meta<typeof SavedOutlineScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The IPC contract file, with every state of a reference item. Only owned bodies are editable. */
export const Saved: Story = {
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		const rows = await canvas.findAllByRole("treeitem");
		await expect(rows.map((row) => row.getAttribute("aria-level"))).toEqual([
			"1",
			"2",
			"3",
			"2",
			"2",
		]);
		await expect(rows[0]).toHaveTextContent("🌱");
		await expect(rows[2]).toHaveTextContent(/参照\s*見出し/);
		await expect(rows[2]).toHaveTextContent("子");
		await expect(rows[3]).toHaveTextContent("参照先はゴミ箱内");
		await expect(rows[4]).toHaveTextContent("参照先が見つかりません");
		const editable = rows.map((row) => row.querySelector("textarea") !== null);
		await expect(editable).toEqual([true, true, false, false, false]);
		await expect(canvas.queryByRole("button", { name: /追加|作る/ })).toBeNull();
		const movable = rows.map((row) => within(row).queryByRole("button", { name: "代表へ移動" }));
		await expect(movable.map((button) => button !== null)).toEqual([
			false,
			false,
			true,
			false,
			false,
		]);
		await userEvent.click(within(rows[3]).getByRole("button", { name: /を選択$/ }));
		await expect(canvas.queryByRole("status")).toBeNull();
		await userEvent.click(within(rows[0]).getByRole("button", { name: /折りたたむ$/ }));
		await expect(canvas.getAllByRole("treeitem")).toHaveLength(1);
	},
};

export const Empty: Story = {
	args: screenReading(() => Promise.resolve({ generation: 0, topics: [] })),
	play: async ({ canvasElement }) => {
		await expect(await within(canvasElement).findByText(/まだありません/)).toBeVisible();
	},
};

/** A refused read shows why; reading again recovers. */
export const BusyThenReloaded: Story = {
	args: screenReading(busy, saved),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		await expect(await canvas.findByRole("alert")).toHaveTextContent("保存中のため");
		await userEvent.click(canvas.getByRole("button", { name: "再読込" }));
		await expect(await canvas.findAllByRole("treeitem")).toHaveLength(5);
		await expect(canvas.queryByRole("alert")).toBeNull();
	},
};

/** Opens the editor of a Block the way a user does: by clicking its preview. */
async function openEditor(canvasElement: HTMLElement, id: string): Promise<HTMLTextAreaElement> {
	const editor = await waitFor(() => {
		const found = canvasElement.querySelector<HTMLTextAreaElement>(
			`textarea[data-item-id="${id}"]`,
		);
		if (!found) throw new Error(`No editor for ${id}`);
		return found;
	});
	const preview = editor.parentElement?.querySelector(".overtype-preview");
	if (!preview) throw new Error(`No preview for ${id}`);
	await userEvent.click(preview);
	await waitFor(() => expect(editor).toHaveFocus());
	return editor;
}

async function type(editor: HTMLTextAreaElement, value: string): Promise<void> {
	await fireEvent.input(editor, { target: { value } });
}

const editingBackend = new FakeWorkspaceBackend({ 1: "一行目\r\n二行目", 2: "別のメモ" });

/** Input is saved by the shortcut, on leaving the editor, and after a pause. */
export const EditAndSave: Story = {
	args: screenOn(editingBackend),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		const first = await openEditor(canvasElement, uuid(1));
		await type(first, "一行目\n二行目\n三行目");
		await expect(canvas.getByRole("status")).toHaveTextContent("未保存");
		await userEvent.keyboard("{Control>}s{/Control}");
		await waitFor(() => expect(canvas.getByRole("status")).toHaveTextContent(/^\s*保存済み/));
		await expect(editingBackend.bodyOf(1)).toBe("一行目\r\n二行目\r\n三行目");
		await expect(first).toHaveFocus();

		await type(first, "一行目");
		const second = await openEditor(canvasElement, uuid(2));
		await waitFor(() => expect(editingBackend.bodyOf(1)).toBe("一行目"));
		await expect(canvas.getAllByRole("treeitem")[1]).toHaveAttribute("aria-selected", "true");

		await type(second, "別のメモ、続き");
		await waitFor(() => expect(editingBackend.bodyOf(2)).toBe("別のメモ、続き"));
	},
};

const steadyBackend = new FakeWorkspaceBackend({ 1: "本文" });
const steadyAdapter = {
	save: (request) => steadyBackend.save(request),
	retryPending: () => steadyBackend.retryPending(),
	reopen: () => steadyBackend.reopen(),
	read: async () => {
		await new Promise((resolve) => setTimeout(resolve, 30));
		return steadyBackend.read();
	},
} satisfies SavedWorkspacePort & BlockBodyPort;

/** The read after a save stays in the background: it must not move the rows while typing. */
export const SaveKeepsRowsStill: Story = {
	args: screenOn(steadyAdapter),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		const editor = await openEditor(canvasElement, uuid(1));
		const tree = canvas.getByRole("tree");
		const tops = new Set<number>();
		const observer = new MutationObserver(() => tops.add(tree.getBoundingClientRect().top));
		observer.observe(canvasElement, { childList: true, subtree: true, characterData: true });
		const reads = steadyBackend.calls.read;
		await type(editor, "続きの本文");
		await waitFor(() => expect(steadyBackend.calls.read).toBeGreaterThan(reads));
		await waitFor(() => expect(canvas.getByRole("status")).toHaveTextContent(/^\s*保存済み/));
		observer.disconnect();
		await expect(tops.size).toBe(1);
	},
};

const conflictBackend = new FakeWorkspaceBackend({ 1: "元の本文" });

/** Another editing place saved first: the draft stays until the user overwrites or discards. */
export const Conflict: Story = {
	args: screenOn(conflictBackend),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		const editor = await openEditor(canvasElement, uuid(1));
		conflictBackend.blocks.set(uuid(1), { body: "他の操作の本文", bodyVersion: "other" });
		await type(editor, "自分の本文");
		const issue = within(await canvas.findByRole("alert"));
		await expect(issue.getByText("自分の本文")).toBeVisible();
		await expect(issue.getByText("他の操作の本文")).toBeVisible();
		await expect(editor).toHaveValue("自分の本文");
		await userEvent.click(issue.getByRole("button", { name: "自分の内容で上書き" }));
		await waitFor(() => expect(canvas.queryByRole("alert")).toBeNull());
		await expect(conflictBackend.bodyOf(1)).toBe("自分の本文");
	},
};

const failingBackend = new FakeWorkspaceBackend({ 1: "本文", 2: "別のメモ" });

/** Saving is stopped but input goes on; the manual retry saves everything that is left. */
export const FailureAndRetry: Story = {
	args: screenOn(failingBackend),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		failingBackend.failing = true;
		await type(await openEditor(canvasElement, uuid(1)), "保存できない本文");
		await expect(await canvas.findByRole("alert")).toHaveTextContent("保存を停止しています");
		await type(await openEditor(canvasElement, uuid(2)), "停止中の入力");
		await expect(canvas.getByRole("status")).toHaveTextContent("保存を停止中");
		failingBackend.failing = false;
		await userEvent.click(canvas.getByRole("button", { name: "保存を再試行" }));
		await waitFor(() => expect(canvas.queryByRole("alert")).toBeNull());
		await waitFor(() => expect(failingBackend.bodyOf(2)).toBe("停止中の入力"));
		await expect(failingBackend.bodyOf(1)).toBe("保存できない本文");
	},
};

/** Topics whose references point across Topics, into a fold, to an ancestor and far down. */
function referenceBackend(body20 = "本文が空になる代表") {
	const FAR_ROWS = 60;
	const FIRST_FILLER = 100;
	const bodies: Record<number, string> = {
		1: "代表のあるTopic",
		2: "折りたたむ親",
		3: "代表の本文",
		10: "参照するTopic",
		20: body20,
		99: "遠くの代表",
	};
	const fillers = Array.from({ length: FAR_ROWS }, (_, index) => FIRST_FILLER + index);
	for (const n of fillers) bodies[n] = `行${n}`;
	const backend = new FakeWorkspaceBackend(bodies);
	backend.outline = [
		[
			{ n: 10 },
			...[3, 3, 10, 99, 20].map((target, index) => ({
				n: 11 + index,
				under: 10,
				depth: 1,
				target,
			})),
		],
		[{ n: 1 }, { n: 2, under: 1, depth: 1 }, { n: 3, under: 2, depth: 2 }],
		...fillers.map((n) => [{ n }]),
		[{ n: 99 }],
		[{ n: 20 }],
	];
	return backend;
}

const rowOf = (canvasElement: HTMLElement, n: number) => {
	const row = canvasElement.querySelector<HTMLElement>(`[data-outline-row-id="${uuid(n)}"]`);
	if (!row) throw new Error(`No row ${n}`);
	return within(row);
};
const moveFrom = (canvasElement: HTMLElement, n: number) =>
	userEvent.click(rowOf(canvasElement, n).getByRole("button", { name: "代表へ移動" }));
const expectEditing = (canvasElement: HTMLElement, n: number) =>
	waitFor(async () => {
		const editor = canvasElement.querySelector(`textarea[data-item-id="${uuid(n)}"]`);
		await expect(editor).toHaveFocus();
		await expect(editor?.closest("[role=treeitem]")).toHaveAttribute("aria-selected", "true");
		const { top, bottom } = (editor as HTMLElement).getBoundingClientRect();
		await expect(top).toBeGreaterThanOrEqual(0);
		await expect(bottom).toBeLessThanOrEqual(window.innerHeight);
	});

const reflectedBackend = referenceBackend();

/** From a reference item to the folded Block it shows; the saved body comes back to both items. */
export const MoveToTargetAndEdit: Story = {
	args: screenOn(reflectedBackend),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		await canvas.findAllByRole("treeitem");
		await userEvent.click(
			rowOf(canvasElement, 2).getByRole("button", { name: "折りたたむ親を折りたたむ" }),
		);
		await expect(canvasElement.querySelector(`[data-outline-row-id="${uuid(3)}"]`)).toBeNull();
		rowOf(canvasElement, 11).getByRole("button", { name: "代表へ移動" }).focus();
		await userEvent.keyboard("{Enter}");
		await expectEditing(canvasElement, 3);

		const editor = canvasElement.querySelector<HTMLTextAreaElement>(
			`textarea[data-item-id="${uuid(3)}"]`,
		);
		if (!editor) throw new Error("No editor of the target");
		await type(editor, "直した本文");
		await expect(rowOf(canvasElement, 11).getByText("代表の本文")).toBeVisible();
		await userEvent.keyboard("{Control>}s{/Control}");
		for (const n of [11, 12])
			await waitFor(() => expect(rowOf(canvasElement, n).getByText("直した本文")).toBeVisible());

		await userEvent.click(
			rowOf(canvasElement, 2).getByRole("button", { name: "折りたたむ親を折りたたむ" }),
		);
		await expect(
			rowOf(canvasElement, 2).getByRole("button", { name: "折りたたむ親を展開" }),
		).toBeVisible();
	},
};

/** Targets that are an ancestor or outside the rendered rows; the last of two moves wins. */
export const MoveToAncestorAndFarTarget: Story = {
	args: screenOn(referenceBackend()),
	play: async ({ canvasElement }) => {
		await within(canvasElement).findAllByRole("treeitem");
		await moveFrom(canvasElement, 13);
		await expectEditing(canvasElement, 10);
		const far = rowOf(canvasElement, 14).getByRole("button", { name: "代表へ移動" });
		const near = rowOf(canvasElement, 11).getByRole("button", { name: "代表へ移動" });
		near.click();
		far.click();
		await expectEditing(canvasElement, 99);
	},
};

const draftBackend = referenceBackend("");

/** The state shown for a reference item is its target's; a failed save does not stop a move. */
export const ReferenceSaveState: Story = {
	args: screenOn(draftBackend),
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		await canvas.findAllByRole("treeitem");
		await expect(rowOf(canvasElement, 15).getByText("無題")).toBeVisible();
		await userEvent.click(rowOf(canvasElement, 11).getByRole("button", { name: /を選択$/ }));
		await expect(canvas.getByRole("status")).toHaveTextContent(/^\s*参照先: 保存済み\s*$/);

		draftBackend.failing = true;
		await moveFrom(canvasElement, 11);
		await expectEditing(canvasElement, 3);
		const editor = canvasElement.querySelector<HTMLTextAreaElement>(
			`textarea[data-item-id="${uuid(3)}"]`,
		);
		if (!editor) throw new Error("No editor of the target");
		await type(editor, "保存できない本文");
		await moveFrom(canvasElement, 13);
		await expectEditing(canvasElement, 10);
		await expect(await canvas.findByRole("alert")).toHaveTextContent("保存を停止しています");
		await expect(editor).toHaveValue("保存できない本文");
		await userEvent.click(rowOf(canvasElement, 11).getByRole("button", { name: /を選択$/ }));
		await expect(canvas.getByRole("status")).toHaveTextContent("参照先: 未保存（保存を停止中）");
		await expect(rowOf(canvasElement, 11).getByText("代表の本文")).toBeVisible();
	},
};
