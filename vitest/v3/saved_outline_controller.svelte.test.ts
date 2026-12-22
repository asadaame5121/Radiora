import { describe, expect, it } from "vitest";
import { SavedOutlineController } from "../../src/v3/saved_outline_controller.svelte.ts";
import type { BlockRowDto, SavedWorkspaceDto } from "../../src/v3/saved_workspace_dto.ts";
import { SavedWorkspaceReadError } from "../../src/v3/saved_workspace_port.ts";
import { block, uuid, workspace } from "./saved_workspace_fixture.ts";

/** A port whose reads settle by hand, in any order. */
function manualPort() {
	const reads: PromiseWithResolvers<SavedWorkspaceDto>[] = [];
	const read = () => {
		const next = Promise.withResolvers<SavedWorkspaceDto>();
		reads.push(next);
		return next.promise;
	};
	return { port: { read }, reads };
}

async function loadedWith(saved: SavedWorkspaceDto) {
	const { port, reads } = manualPort();
	const controller = new SavedOutlineController(port);
	const loading = controller.load();
	reads[0].resolve(saved);
	await loading;
	return { controller, reads };
}

const texts = (controller: SavedOutlineController) => controller.rows.map((row) => row.item.text);
const busy = () => new SavedWorkspaceReadError("busy", "保存中");

describe("SavedOutlineController", () => {
	it("shows Topics, depth and order, and hides descendants of collapsed rows", async () => {
		const { controller } = await loadedWith(
			workspace(
				1,
				[block(1, null, 0), block(2, 1, 1), block(3, 2, 2), block(4, 1, 1)],
				[block(5, null, 0)],
			),
		);
		const shape = () => controller.rows.map((r) => [r.item.text, r.depth, r.hasChildren]);
		expect(shape()).toEqual([
			["b1", 0, true],
			["b2", 1, true],
			["b3", 2, false],
			["b4", 1, false],
			["b5", 0, false],
		]);
		controller.toggle(uuid(2));
		expect(texts(controller)).toEqual(["b1", "b2", "b4", "b5"]);
		controller.toggle(uuid(1));
		expect(texts(controller)).toEqual(["b1", "b5"]);
		controller.toggle(uuid(1));
		expect(texts(controller)).toEqual(["b1", "b2", "b4", "b5"]);
		expect(controller.blockCount).toBe(5);
	});

	it("shows a live target's body and keeps trashed and missing targets apart", async () => {
		const reference = (n: number, target: object, heading: string | null = null) =>
			({
				id: uuid(n),
				parentId: uuid(1),
				depth: 1,
				kind: "reference",
				heading,
				target,
			}) as BlockRowDto;
		const { controller } = await loadedWith(
			workspace(1, [
				block(1, null, 0),
				reference(2, { id: uuid(1), state: "live", body: "代表", bodyVersion: "v" }, "見出し"),
				reference(3, { id: uuid(8), state: "trashed" }),
				reference(4, { id: uuid(9), state: "missing" }),
			]),
		);
		expect(controller.rows.map((row) => [row.item.text, row.item.reference])).toEqual([
			["b1", undefined],
			["代表", { heading: "見出し", state: "live" }],
			["", { heading: null, state: "trashed" }],
			["", { heading: null, state: "missing" }],
		]);
	});

	it("publishes only the latest request, whatever order the answers arrive in", async () => {
		const { port, reads } = manualPort();
		const controller = new SavedOutlineController(port);
		const first = controller.load();
		const second = controller.load();
		reads[1].resolve(workspace(2, [block(1, null, 0, "new")]));
		await second;
		reads[0].reject(busy());
		await first;
		expect(texts(controller)).toEqual(["new"]);
		expect(controller.error).toBeNull();
		expect(controller.loading).toBe(false);
	});

	it("does not end the loading state of a newer request", async () => {
		const { port, reads } = manualPort();
		const controller = new SavedOutlineController(port);
		const first = controller.load();
		void controller.load();
		reads[0].resolve(workspace(1, [block(1, null, 0)]));
		await first;
		expect(controller.loading).toBe(true);
		expect(controller.loaded).toBe(false);
	});

	it("never replaces the snapshot with an older generation", async () => {
		const { controller, reads } = await loadedWith(workspace(5, [block(1, null, 0, "gen5")]));
		const reload = controller.load();
		reads[1].resolve(workspace(4, [block(1, null, 0, "gen4")]));
		await reload;
		expect(texts(controller)).toEqual(["gen5"]);
	});

	it("keeps the snapshot on failure and clears the error on the next success", async () => {
		const { controller, reads } = await loadedWith(workspace(1, [block(1, null, 0)]));
		const failed = controller.load();
		reads[1].reject(busy());
		await failed;
		expect(controller.error?.kind).toBe("busy");
		expect(texts(controller)).toEqual(["b1"]);
		const retried = controller.load();
		reads[2].resolve(workspace(2, [block(1, null, 0, "after")]));
		await retried;
		expect(controller.error).toBeNull();
		expect(texts(controller)).toEqual(["after"]);
	});

	it("drops the selection and folds of rows that are gone and keeps the others", async () => {
		const { controller, reads } = await loadedWith(
			workspace(1, [block(1, null, 0), block(2, 1, 1)], [block(3, null, 0), block(4, 3, 1)]),
		);
		controller.select(uuid(4));
		controller.toggle(uuid(1));
		controller.toggle(uuid(3));
		const reload = controller.load();
		reads[1].resolve(workspace(2, [block(1, null, 0), block(2, 1, 1)]));
		await reload;
		expect(controller.selectedId).toBeNull();
		expect(texts(controller)).toEqual(["b1"]);
	});

	it("publishes nothing after dispose", async () => {
		const { port, reads } = manualPort();
		const controller = new SavedOutlineController(port);
		const loading = controller.load();
		controller.dispose();
		reads[0].resolve(workspace(1, [block(1, null, 0)]));
		await loading;
		expect(controller.loaded).toBe(false);
		expect(controller.loading).toBe(false);
	});
});
