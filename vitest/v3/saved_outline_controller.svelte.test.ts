import { describe, expect, it } from "vitest";
import { SavedOutlineController } from "../../src/v3/saved_outline_controller.svelte.ts";
import type { SavedWorkspaceDto } from "../../src/v3/saved_workspace_dto.ts";
import { WorkspaceCommandError } from "../../src/v3/workspace_command_error.ts";
import { block, reference, uuid, workspace } from "./saved_workspace_fixture.ts";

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
const busy = () => new WorkspaceCommandError("busy", "保存中");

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
		const { controller } = await loadedWith(
			workspace(1, [
				block(1, null, 0),
				reference(
					2,
					1,
					1,
					{ id: uuid(1), state: "live", body: "代表", bodyVersion: "v" },
					"見出し",
				),
				reference(3, 1, 1, { id: uuid(8), state: "trashed" }),
				reference(4, 1, 1, { id: uuid(9), state: "missing" }),
			]),
		);
		expect(controller.rows.map((row) => [row.item.text, row.item.reference])).toEqual([
			["b1", undefined],
			["代表", { heading: "見出し", state: "live" }],
			["", { heading: null, state: "trashed" }],
			["", { heading: null, state: "missing" }],
		]);
	});

	describe("reveal", () => {
		const nested = (generation = 1) =>
			workspace(
				generation,
				[block(1, null, 0), block(2, 1, 1), block(3, 2, 2), block(4, 2, 2)],
				[block(5, null, 0), block(6, 5, 1)],
			);

		it("expands only the collapsed ancestors, and only temporarily", async () => {
			const { controller, reads } = await loadedWith(nested());
			for (const n of [1, 2, 5]) controller.toggle(uuid(n));
			expect(texts(controller)).toEqual(["b1", "b5"]);
			expect(controller.reveal(uuid(3))).toBe(true);
			expect(controller.selectedId).toBe(uuid(3));
			expect(texts(controller)).toEqual(["b1", "b2", "b3", "b4", "b5"]);

			const reading = controller.load();
			reads[1].resolve(nested(2));
			await reading;
			expect(texts(controller)).toContain("b3");

			// The user's own fold is still there: one toggle collapses, the next one expands.
			controller.toggle(uuid(2));
			expect(texts(controller)).toEqual(["b1", "b2", "b5"]);
			controller.toggle(uuid(1));
			expect(texts(controller)).toEqual(["b1", "b5"]);
			controller.toggle(uuid(1));
			expect(texts(controller)).toEqual(["b1", "b2", "b5"]);
		});

		it("does not turn into a fold when the row was expanded", async () => {
			const { controller } = await loadedWith(nested());
			controller.reveal(uuid(3));
			controller.toggle(uuid(2));
			expect(texts(controller)).toEqual(["b1", "b2", "b5", "b6"]);
			controller.toggle(uuid(2));
			expect(texts(controller)).toEqual(["b1", "b2", "b3", "b4", "b5", "b6"]);
		});

		it("leaves the revealed row itself collapsed and changes nothing for an unknown ID", async () => {
			const { controller } = await loadedWith(nested());
			controller.toggle(uuid(2));
			controller.reveal(uuid(2));
			expect(texts(controller)).toEqual(["b1", "b2", "b5", "b6"]);
			expect(controller.reveal(uuid(9))).toBe(false);
			expect(controller.selectedId).toBe(uuid(2));
		});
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
