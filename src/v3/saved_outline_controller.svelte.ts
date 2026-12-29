import { SvelteSet } from "svelte/reactivity";
import { ancestorIds, savedOutlineRows } from "./saved_outline_projection.ts";
import type { SavedBody } from "./block_body_draft.ts";
import type { SavedWorkspaceDto } from "./saved_workspace_dto.ts";
import type { SavedWorkspacePort } from "./saved_workspace_port.ts";
import { asWorkspaceCommandError, type WorkspaceCommandError } from "./workspace_command_error.ts";

/**
 * State owner of the v3 saved outline (`docs/design/v3-ipc-read-model.md`, 画面側の状態).
 *
 * - workspace: a rendering snapshot of the durable read model; the backend is its source of truth.
 * - selection and collapsed rows: screen state for this session only (saving folds is #408).
 * - temporarily expanded rows: opened by `reveal` to show a row inside them. They stay in the
 *   collapsed rows, so that a move never changes the user's own folds; `toggle` ends it.
 * - Only the latest request publishes, an older generation never replaces a newer one, and
 *   nothing is published after `dispose`. A failed read keeps the last snapshot on screen.
 */
export class SavedOutlineController {
	#workspace = $state.raw<SavedWorkspaceDto | null>(null);
	#error = $state.raw<WorkspaceCommandError | null>(null);
	#loading = $state(false);
	#selectedId = $state<string | null>(null);
	readonly #collapsedIds = new SvelteSet<string>();
	readonly #temporarilyExpandedIds = new SvelteSet<string>();
	readonly #rows = $derived.by(() =>
		this.#workspace ? savedOutlineRows(this.#workspace, (id) => this.#isCollapsed(id)) : [],
	);
	/** Blocks that own their body; reference items are not editable. */
	readonly #bodies = $derived.by(() => {
		const blocks = this.#workspace?.topics.flatMap((topic) => topic.blocks) ?? [];
		return new Map(
			blocks.flatMap((block): [string, SavedBody][] =>
				block.kind === "block" ? [[block.id, block]] : [],
			),
		);
	});
	/** The Block shown by each reference item whose target is live. */
	readonly #liveTargets = $derived.by(() => {
		const blocks = this.#workspace?.topics.flatMap((topic) => topic.blocks) ?? [];
		return new Map(
			blocks.flatMap((block): [string, string][] =>
				block.kind === "reference" && block.target.state === "live"
					? [[block.id, block.target.id]]
					: [],
			),
		);
	});
	readonly #port: SavedWorkspacePort;
	#request = 0;

	constructor(port: SavedWorkspacePort) {
		this.#port = port;
	}

	get rows() {
		return this.#rows;
	}

	get loaded(): boolean {
		return this.#workspace !== null;
	}

	get blockCount(): number {
		return this.#workspace?.topics.reduce((sum, topic) => sum + topic.blocks.length, 0) ?? 0;
	}

	get loading(): boolean {
		return this.#loading;
	}

	get error(): WorkspaceCommandError | null {
		return this.#error;
	}

	get selectedId(): string | null {
		return this.#selectedId;
	}

	/** Generation of the shown read model; 0 before the first one. */
	get generation(): number {
		return this.#workspace?.generation ?? 0;
	}

	/** The saved body a Block owns, exactly as stored; `null` for reference items. */
	savedBody(id: string): SavedBody | null {
		return this.#bodies.get(id) ?? null;
	}

	/** The Block whose body a reference item shows; `null` unless that target is live. */
	liveTargetId(id: string): string | null {
		return this.#liveTargets.get(id) ?? null;
	}

	/** Reads the durable workspace again. Records failures in `error` and never rejects. */
	async load(): Promise<void> {
		const request = ++this.#request;
		this.#loading = true;
		try {
			const workspace = await this.#port.read();
			if (request !== this.#request) return;
			this.#publish(workspace);
			this.#error = null;
		} catch (cause) {
			if (request !== this.#request) return;
			this.#error = asWorkspaceCommandError(cause);
		} finally {
			if (request === this.#request) this.#loading = false;
		}
	}

	select(id: string | null): void {
		this.#selectedId = id;
	}

	/**
	 * Selects a row and makes it visible, expanding its collapsed ancestors temporarily. `false`,
	 * without any change, when the outline does not have it.
	 */
	reveal(id: string): boolean {
		const ancestors = this.#workspace && ancestorIds(this.#workspace, id);
		if (!ancestors) return false;
		for (const ancestor of ancestors)
			if (this.#collapsedIds.has(ancestor)) this.#temporarilyExpandedIds.add(ancestor);
		this.#selectedId = id;
		return true;
	}

	/** A temporarily expanded row goes back to being collapsed. */
	toggle(id: string): void {
		if (this.#temporarilyExpandedIds.delete(id)) return;
		if (!this.#collapsedIds.delete(id)) this.#collapsedIds.add(id);
	}

	/** Revokes the pending request's right to publish. */
	dispose(): void {
		this.#request += 1;
		this.#loading = false;
	}

	#isCollapsed(id: string): boolean {
		return this.#collapsedIds.has(id) && !this.#temporarilyExpandedIds.has(id);
	}

	#publish(workspace: SavedWorkspaceDto): void {
		if (this.#workspace && workspace.generation < this.#workspace.generation) return;
		this.#workspace = workspace;
		const ids = new Set(workspace.topics.flatMap((topic) => topic.blocks.map(({ id }) => id)));
		if (this.#selectedId && !ids.has(this.#selectedId)) this.#selectedId = null;
		for (const rows of [this.#collapsedIds, this.#temporarilyExpandedIds])
			for (const id of [...rows]) if (!ids.has(id)) rows.delete(id);
	}
}
