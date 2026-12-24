import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AUTOSAVE_IDLE_MS, AUTOSAVE_MAX_WAIT_MS } from "../../src/v3/autosave_timers.ts";
import { BlockBodyEditController } from "../../src/v3/block_body_edit_controller.svelte.ts";
import { SavedOutlineController } from "../../src/v3/saved_outline_controller.svelte.ts";
import { FakeWorkspaceBackend } from "./fake_workspace_backend.ts";
import { uuid } from "./saved_workspace_fixture.ts";

const A = uuid(1);
const B = uuid(2);

/** One editing place: an outline and an editor connected to `backend`. */
async function openOn(backend: FakeWorkspaceBackend) {
	const outline = new SavedOutlineController(backend);
	const editing = new BlockBodyEditController(backend, outline);
	await outline.load();
	return { outline, editing };
}

async function setup(bodies: Record<number, string> = { 1: "a", 2: "b" }) {
	const backend = new FakeWorkspaceBackend(bodies);
	return { backend, ...(await openOn(backend)) };
}

/** Holds back every save answer until the returned function is called. */
function holdAnswers(backend: FakeWorkspaceBackend): () => void {
	const gate = Promise.withResolvers<void>();
	backend.gate = gate.promise;
	return () => {
		backend.gate = null;
		gate.resolve();
	};
}

const settle = () => vi.advanceTimersByTimeAsync(0);
const bodiesSent = (backend: FakeWorkspaceBackend) => backend.received.map(({ body }) => body);

beforeEach(() => {
	vi.useFakeTimers();
});
afterEach(() => {
	vi.useRealTimers();
});

describe("saving", () => {
	it("publishes a saved body in the read model and drops its draft", async () => {
		const { backend, outline, editing } = await setup();
		editing.input(A, "a!");
		expect(editing.draftText(A)).toBe("a!");
		expect(editing.statusOf(A)).toBe("unsaved");
		expect(outline.savedBody(A)?.body).toBe("a");
		const saving = editing.save(A);
		expect(editing.statusOf(A)).toBe("saving");
		await saving;
		expect(backend.bodyOf(1)).toBe("a!");
		expect(outline.savedBody(A)?.body).toBe("a!");
		expect(editing.draftText(A)).toBeNull();
		expect(editing.statusOf(A)).toBe("saved");
	});

	it("does not save an unedited Block or text typed back to the saved one", async () => {
		const { backend, editing } = await setup();
		editing.input(A, "a");
		await editing.save(A);
		editing.input(A, "ab");
		editing.input(A, "a");
		expect(editing.draftText(A)).toBeNull();
		await vi.advanceTimersByTimeAsync(AUTOSAVE_MAX_WAIT_MS);
		expect(backend.received).toEqual([]);
	});

	it("ignores input for a Block without a body of its own", async () => {
		const { backend, editing } = await setup();
		editing.input(uuid(9), "x");
		await editing.flushForNavigation();
		expect(backend.received).toEqual([]);
	});

	it("keeps input made during a save as a new draft on the saved version", async () => {
		const { backend, editing } = await setup();
		const release = holdAnswers(backend);
		editing.input(A, "first");
		const saving = editing.save(A);
		editing.input(A, "first, second");
		release();
		await saving;
		expect(editing.draftText(A)).toBe("first, second");
		expect(editing.statusOf(A)).toBe("unsaved");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_IDLE_MS);
		expect(backend.appended).toEqual(["first", "first, second"]);
		expect(editing.issues).toEqual([]);
	});

	it("saves text typed back to the old body while another text was being saved", async () => {
		const { backend, editing } = await setup();
		const release = holdAnswers(backend);
		editing.input(A, "changed");
		const saving = editing.save(A);
		editing.input(A, "a");
		release();
		await saving;
		await editing.flushForNavigation();
		expect(backend.appended).toEqual(["changed", "a"]);
	});

	it("sends one write at a time, whatever Block it is for", async () => {
		const { backend, editing } = await setup();
		const release = holdAnswers(backend);
		editing.input(A, "a1");
		editing.input(B, "b1");
		const saving = editing.flushForNavigation();
		await settle();
		expect(bodiesSent(backend)).toEqual(["a1"]);
		release();
		await expect(saving).resolves.toBe(true);
		expect(backend.appended).toEqual(["a1", "b1"]);
	});

	it("replaces a lone surrogate, which could never be sent", async () => {
		const { backend, editing } = await setup();
		editing.input(A, "x\uD83C");
		await editing.save(A);
		expect(backend.appended).toEqual(["x\uFFFD"]);
		expect(editing.draftText(A)).toBeNull();
	});
});

describe("when to save", () => {
	it("saves once input pauses", async () => {
		const { backend, editing } = await setup();
		editing.input(A, "a1");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_IDLE_MS - 1);
		editing.input(A, "a12");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_IDLE_MS - 1);
		expect(backend.received).toEqual([]);
		await vi.advanceTimersByTimeAsync(1);
		expect(backend.appended).toEqual(["a12"]);
	});

	it("saves at the longest interval while input goes on", async () => {
		const { backend, editing } = await setup();
		const step = AUTOSAVE_IDLE_MS / 2;
		for (let elapsed = 0; elapsed < AUTOSAVE_MAX_WAIT_MS; elapsed += step) {
			editing.input(A, `a${elapsed}`);
			await vi.advanceTimersByTimeAsync(step);
		}
		expect(backend.appended).toHaveLength(1);
	});

	it("does not save during a composition and starts counting again after it", async () => {
		const { backend, editing } = await setup();
		editing.input(A, "a1");
		editing.compositionStart(A);
		await vi.advanceTimersByTimeAsync(AUTOSAVE_MAX_WAIT_MS);
		await editing.save(A);
		await expect(editing.flushForNavigation()).resolves.toBe(false);
		expect(backend.received).toEqual([]);
		editing.compositionEnd(A);
		editing.input(A, "a1確定");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_IDLE_MS - 1);
		expect(backend.received).toEqual([]);
		await vi.advanceTimersByTimeAsync(1);
		expect(backend.appended).toEqual(["a1確定"]);
	});

	it("reports text being composed as unsaved although the editor holds it back", async () => {
		const { editing } = await setup();
		editing.compositionStart(A);
		expect(editing.statusOf(A)).toBe("unsaved");
		expect(editing.statusOf(B)).toBe("saved");
		editing.compositionEnd(A);
		expect(editing.statusOf(A)).toBe("saved");
	});

	it("saves the earlier input when a composition is cancelled", async () => {
		const { backend, editing } = await setup();
		editing.input(A, "a1");
		editing.compositionStart(A);
		editing.compositionEnd(A);
		await vi.advanceTimersByTimeAsync(AUTOSAVE_IDLE_MS);
		expect(backend.appended).toEqual(["a1"]);
	});
});

describe("line breaks", () => {
	it("keeps CRLF, ignores a difference in line breaks only, and unifies mixed ones", async () => {
		const { backend, editing } = await setup({ 1: "一\r\n二", 2: "x\r\ny\r\nz\nw" });
		editing.input(A, "一\n二");
		editing.input(B, "x\ny\nz\nw");
		await editing.flushForNavigation();
		expect(backend.received).toEqual([]);
		editing.input(A, "一\n二\n三");
		editing.input(B, "x\ny\nz\nw!");
		await editing.flushForNavigation();
		expect(backend.appended).toEqual(["一\r\n二\r\n三", "x\r\ny\r\nz\r\nw!"]);
		expect(editing.draftText(A)).toBeNull();
	});
});

describe("conflicts between two editing places", () => {
	async function conflicting() {
		const { backend, ...first } = await setup();
		const second = await openOn(backend);
		first.editing.input(A, "mine");
		second.editing.input(A, "theirs");
		await second.editing.save(A);
		await first.editing.save(A);
		return { backend, first, second };
	}

	it("keeps the draft, shows the latest body and stops saving that Block only", async () => {
		const { backend, first } = await conflicting();
		expect(first.editing.statusOf(A)).toBe("conflict");
		expect(first.editing.issues).toMatchObject([
			{ id: A, kind: "conflict", text: "mine", latest: "theirs" },
		]);
		first.editing.input(A, "mine, more");
		first.editing.input(B, "unrelated");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_MAX_WAIT_MS);
		expect(backend.appended).toEqual(["theirs", "unrelated"]);
		expect(first.editing.draftText(A)).toBe("mine, more");
		expect(first.editing.failure).toBeNull();
	});

	it("overwrites on top of the latest version with a new request", async () => {
		const { backend, first } = await conflicting();
		await first.editing.overwrite(A);
		expect(backend.bodyOf(1)).toBe("mine");
		expect(new Set(backend.received.map(({ requestId }) => requestId)).size).toBe(3);
		expect(first.editing.issues).toEqual([]);
		expect(first.editing.draftText(A)).toBeNull();
	});

	it("conflicts again when the body changed once more after it was shown", async () => {
		const { backend, first, second } = await conflicting();
		second.editing.input(A, "theirs again");
		await second.editing.save(A);
		await first.editing.overwrite(A);
		expect(backend.bodyOf(1)).toBe("theirs again");
		expect(first.editing.issues).toMatchObject([{ text: "mine", latest: "theirs again" }]);
	});

	it("shows the latest body after discarding", async () => {
		const { backend, first } = await conflicting();
		first.editing.discard(A);
		expect(first.editing.draftText(A)).toBeNull();
		expect(first.outline.savedBody(A)?.body).toBe("theirs");
		expect(backend.appended).toEqual(["theirs"]);
	});

	it("does not conflict when only other Blocks were saved", async () => {
		const { backend, ...first } = await setup();
		const second = await openOn(backend);
		second.editing.input(B, "theirs");
		await second.editing.save(B);
		first.editing.input(A, "mine");
		await first.editing.save(A);
		expect(backend.appended).toEqual(["theirs", "mine"]);
	});

	it("conflicts on an old version although the text returned to it", async () => {
		const { backend, ...first } = await setup();
		const second = await openOn(backend);
		for (const text of ["x", "a"]) {
			second.editing.input(A, text);
			await second.editing.save(A);
		}
		first.editing.input(A, "mine");
		await first.editing.save(A);
		expect(first.editing.issues).toMatchObject([{ kind: "conflict", latest: "a" }]);
	});
});

describe("refused Blocks", () => {
	it("keeps the draft of a trashed Block and judges it again after the restore", async () => {
		const { backend, outline, editing } = await setup();
		editing.input(A, "written before the trash");
		backend.trashed.add(A);
		await editing.save(A);
		expect(outline.savedBody(A)).toBeNull();
		expect(editing.issues).toMatchObject([
			{ id: A, kind: "refused", message: "block_in_trash", text: "written before the trash" },
		]);
		backend.trashed.delete(A);
		await editing.resubmit(A);
		expect(backend.bodyOf(1)).toBe("written before the trash");
		expect(editing.issues).toEqual([]);
	});
});

describe("a failing save", () => {
	async function failed() {
		const all = await setup();
		all.backend.failing = true;
		all.editing.input(A, "a1");
		await all.editing.save(A);
		return all;
	}

	it("stops every save, keeps the shown content and the input, and recovers by retry", async () => {
		const { backend, outline, editing } = await failed();
		expect(editing.failure?.kind).toBe("persist_failed");
		expect(editing.statusOf(A)).toBe("stopped");
		editing.input(A, "a12");
		editing.input(B, "b1");
		await vi.advanceTimersByTimeAsync(AUTOSAVE_MAX_WAIT_MS);
		await expect(editing.flushForNavigation()).resolves.toBe(false);
		expect(backend.received).toHaveLength(1);
		expect(outline.savedBody(A)?.body).toBe("a");
		expect(outline.error).toBeNull();

		await editing.retry();
		expect(editing.failure?.kind).toBe("persist_failed");
		backend.failing = false;
		await editing.retry();
		expect(editing.failure).toBeNull();
		expect(backend.appended).toEqual(["a1", "a12", "b1"]);
		expect([editing.draftText(A), editing.draftText(B)]).toEqual([null, null]);
	});

	it("reopens to the durable state, keeps the draft and sends the same request once", async () => {
		const { backend, outline, editing } = await failed();
		backend.failing = false;
		const shown: (string | undefined)[] = [];
		const load = outline.load.bind(outline);
		vi.spyOn(outline, "load").mockImplementation(async () => {
			await load();
			shown.push(outline.savedBody(A)?.body);
		});
		await editing.reload();
		expect(backend.calls.reopen).toBe(1);
		expect(shown).toEqual(["a", "a1"]);
		const [first, resent] = backend.received;
		expect(resent).toEqual(first);
		expect(backend.appended).toEqual(["a1"]);
		expect(editing.draftText(A)).toBeNull();
	});

	it("shows a failed reopening and keeps the draft", async () => {
		const { backend, editing } = await failed();
		backend.reopenFails = true;
		await editing.reload();
		expect(editing.failure?.kind).toBe("workspace_unavailable");
		expect(editing.draftText(A)).toBe("a1");
		backend.reopenFails = false;
		backend.failing = false;
		await editing.reload();
		expect(backend.appended).toEqual(["a1"]);
	});

	it("stops the other editing place too, which saves its draft after the recovery", async () => {
		const { backend, editing } = await failed();
		const second = new SavedOutlineController(backend);
		await second.load();
		expect(second.error?.kind).toBe("persist_pending");
		const other = new BlockBodyEditController(backend, second);
		backend.failing = false;
		await other.retry();
		expect(second.savedBody(A)?.body).toBe("a1");
		await editing.retry();
		expect(backend.appended).toEqual(["a1"]);
		expect(editing.draftText(A)).toBeNull();
	});
});

describe("a lost answer", () => {
	it("is settled by sending the same request again", async () => {
		const { backend, editing } = await setup();
		backend.lostAnswers = 1;
		editing.input(A, "a1");
		await editing.save(A);
		const [first, resent] = backend.received;
		expect(resent).toEqual(first);
		expect(backend.appended).toEqual(["a1"]);
		expect(editing.failure).toBeNull();
		expect(editing.draftText(A)).toBeNull();
	});

	it("stops saving when it is lost again, and later input waits for its result", async () => {
		const { backend, editing } = await setup();
		backend.lostAnswers = 2;
		editing.input(A, "a1");
		await editing.save(A);
		expect(editing.failure?.kind).toBe("transport");
		editing.input(A, "a12");
		await editing.retry();
		expect(backend.appended).toEqual(["a1", "a12"]);
		expect(editing.issues).toEqual([]);
	});

	it("does not hide an edit made before the result was known", async () => {
		const { backend, ...first } = await setup();
		backend.lostAnswers = 2;
		first.editing.input(A, "mine");
		await first.editing.save(A);
		const second = await openOn(backend);
		second.editing.input(A, "theirs");
		await second.editing.save(A);
		first.editing.input(A, "mine, more");
		await first.editing.retry();
		expect(backend.bodyOf(1)).toBe("theirs");
		expect(first.editing.issues).toMatchObject([{ text: "mine, more", latest: "theirs" }]);
	});
});

describe("selection changes, reloads and dispose", () => {
	it("finishes a save after the selection changed and touches nothing else", async () => {
		const { backend, outline, editing } = await setup();
		outline.select(A);
		const release = holdAnswers(backend);
		editing.input(A, "a1");
		const saving = editing.flushForNavigation();
		outline.select(B);
		editing.input(B, "b1");
		release();
		await saving;
		expect(outline.selectedId).toBe(B);
		expect(backend.bodyOf(1)).toBe("a1");
		expect(editing.draftText(B)).toBe("b1");
		expect(editing.statusOf(B)).toBe("unsaved");
	});

	it("saves the drafts before reading again and keeps a healthy workspace open", async () => {
		const { backend, outline, editing } = await setup();
		editing.input(A, "a1");
		await editing.reload();
		expect(backend.appended).toEqual(["a1"]);
		expect(outline.savedBody(A)?.body).toBe("a1");
		expect(editing.failure).toBeNull();
	});

	it("keeps showing the saved text when the read after a save fails", async () => {
		const { backend, outline, editing } = await setup();
		vi.spyOn(backend, "read").mockRejectedValueOnce(new Error("no answer"));
		editing.input(A, "a1");
		await editing.save(A);
		expect(outline.savedBody(A)?.body).toBe("a");
		expect(editing.draftText(A)).toBe("a1");
		expect(editing.statusOf(A)).toBe("saved");
		await editing.reload();
		expect(editing.draftText(A)).toBeNull();
		expect(backend.appended).toEqual(["a1"]);
	});

	it("neither sends nor publishes after dispose, while a running save completes", async () => {
		const { backend, outline, editing } = await setup();
		const release = holdAnswers(backend);
		editing.input(A, "a1");
		const saving = editing.save(A);
		editing.input(B, "b1");
		editing.dispose();
		const reads = backend.calls.read;
		release();
		await saving;
		await editing.retry();
		await vi.advanceTimersByTimeAsync(AUTOSAVE_MAX_WAIT_MS);
		expect(backend.appended).toEqual(["a1"]);
		expect(backend.calls.read).toBe(reads);
		expect(outline.savedBody(A)?.body).toBe("a");
	});
});
