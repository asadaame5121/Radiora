import type { Meta, StoryObj } from "@storybook/svelte-vite";
import { expect, userEvent, within } from "storybook/test";
import contract from "../crates/radiora-desktop/contract/saved_workspace.json";
import { SavedOutlineController } from "../src/v3/saved_outline_controller.svelte.ts";
import SavedOutlineScreen from "../src/v3/SavedOutlineScreen.svelte";
import { createTauriSavedWorkspaceAdapter } from "../src/v3/tauri_saved_workspace_adapter.ts";

type Reply = () => Promise<unknown>;

/** The real adapter and controller over scripted IPC replies; the last reply repeats. */
function controllerFor(...replies: Reply[]): SavedOutlineController {
	let index = 0;
	return new SavedOutlineController(
		createTauriSavedWorkspaceAdapter(() => replies[Math.min(index++, replies.length - 1)]()),
	);
}

const saved: Reply = () => Promise.resolve(contract);
const busy: Reply = () =>
	Promise.reject({ kind: "busy", message: "保存中のため読み込めませんでした。", blockId: null });

const meta = {
	title: "V3/SavedOutlineScreen",
	component: SavedOutlineScreen,
	args: { controller: controllerFor(saved) },
} satisfies Meta<typeof SavedOutlineScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The IPC contract file shown read-only, with every state of a reference item. */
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
		await expect(canvas.queryByRole("textbox")).toBeNull();
		await expect(canvas.queryByRole("button", { name: /追加|作る/ })).toBeNull();
		await userEvent.click(within(rows[0]).getByRole("button", { name: /折りたたむ$/ }));
		await expect(canvas.getAllByRole("treeitem")).toHaveLength(1);
	},
};

export const Empty: Story = {
	args: { controller: controllerFor(() => Promise.resolve({ generation: 0, topics: [] })) },
	play: async ({ canvasElement }) => {
		await expect(await within(canvasElement).findByText(/まだありません/)).toBeVisible();
	},
};

/** A refused read shows why; reading again recovers. */
export const BusyThenReloaded: Story = {
	args: { controller: controllerFor(busy, saved) },
	play: async ({ canvasElement }) => {
		const canvas = within(canvasElement);
		await expect(await canvas.findByRole("alert")).toHaveTextContent("保存中のため");
		await userEvent.click(canvas.getByRole("button", { name: "再読込" }));
		await expect(await canvas.findAllByRole("treeitem")).toHaveLength(5);
		await expect(canvas.queryByRole("alert")).toBeNull();
	},
};
