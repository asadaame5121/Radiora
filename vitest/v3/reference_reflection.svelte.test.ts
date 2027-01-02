import { describe, expect, it } from "vitest";
import { BlockBodyEditController } from "../../src/v3/block_body_edit_controller.svelte.ts";
import { SavedOutlineController } from "../../src/v3/saved_outline_controller.svelte.ts";
import { editableOutlineRows } from "../../src/v3/saved_outline_projection.ts";
import { FakeWorkspaceBackend } from "./fake_workspace_backend.ts";
import { uuid } from "./saved_workspace_fixture.ts";

const TARGET = uuid(1);

/** Topic 1 owns the body; Topic 2 shows it twice, once with a heading and a child of its own. */
async function setup() {
	const backend = new FakeWorkspaceBackend({ 1: "元の本文", 2: "別のTopic", 5: "参照項目の子" });
	backend.outline = [
		[{ n: 1 }],
		[
			{ n: 2 },
			{ n: 3, under: 2, depth: 1, target: 1 },
			{ n: 4, under: 2, depth: 1, target: 1, heading: "固有見出し" },
			{ n: 5, under: 4, depth: 2 },
		],
	];
	const outline = new SavedOutlineController(backend);
	const editing = new BlockBodyEditController(backend, outline);
	await outline.load();
	const rows = () => editableOutlineRows(outline.rows, (id) => editing.draftText(id));
	const shown = (n: number) => rows().find(({ item }) => item.id === uuid(n))?.item;
	return { backend, outline, editing, rows, shown };
}

describe("a saved body in reference items", () => {
	it("appears in every reference to the Block, but only once it is saved", async () => {
		const { editing, shown } = await setup();
		editing.input(TARGET, "新しい本文");
		expect(shown(1)?.text).toBe("新しい本文");
		expect([shown(3)?.text, shown(4)?.text]).toEqual(["元の本文", "元の本文"]);
		await editing.save(TARGET);
		expect([shown(3)?.text, shown(4)?.text]).toEqual(["新しい本文", "新しい本文"]);
	});

	it("does not appear while the save fails, and does after the retry", async () => {
		const { backend, editing, shown } = await setup();
		backend.failing = true;
		editing.input(TARGET, "新しい本文");
		await editing.save(TARGET);
		expect(editing.failure?.kind).toBe("persist_failed");
		expect(shown(3)?.text).toBe("元の本文");
		backend.failing = false;
		await editing.retry();
		expect(shown(3)?.text).toBe("新しい本文");
	});

	it("keeps the heading, children and fold of the reference item", async () => {
		const { outline, editing, rows, shown } = await setup();
		const shape = () =>
			rows().map(({ item, depth, hasChildren }) => [item.id, depth, hasChildren, item.collapsed]);
		const before = shape();
		editing.input(TARGET, "新しい本文");
		await editing.save(TARGET);
		expect(shape()).toEqual(before);
		expect(shown(4)?.reference?.heading).toBe("固有見出し");
		expect(shown(5)?.text).toBe("参照項目の子");

		outline.toggle(uuid(4));
		editing.input(TARGET, "もう一度");
		await editing.save(TARGET);
		expect(shown(4)).toMatchObject({ text: "もう一度", collapsed: true });
		expect(shown(5)).toBeUndefined();
	});

	it("follows the target into the trash, back, and out of existence", async () => {
		const { backend, outline, shown } = await setup();
		const body = backend.blocks.get(TARGET);
		expect(outline.liveTargetId(uuid(3))).toBe(TARGET);

		backend.trashed.add(TARGET);
		await outline.load();
		expect(shown(3)).toMatchObject({ text: "", reference: { state: "trashed" } });
		expect(outline.liveTargetId(uuid(3))).toBeNull();

		backend.trashed.delete(TARGET);
		await outline.load();
		expect(shown(3)).toMatchObject({ text: body?.body, reference: { state: "live" } });
		expect(outline.liveTargetId(uuid(3))).toBe(TARGET);

		backend.blocks.delete(TARGET);
		await outline.load();
		expect(shown(3)).toMatchObject({ text: "", reference: { state: "missing" } });
		expect(outline.liveTargetId(uuid(3))).toBeNull();
	});

	it("has no target to move to on a Block that owns its body", async () => {
		const { outline } = await setup();
		expect(outline.liveTargetId(TARGET)).toBeNull();
	});
});
