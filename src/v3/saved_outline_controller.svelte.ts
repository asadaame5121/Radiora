import { SvelteSet } from "svelte/reactivity";
import { savedOutlineRows } from "./saved_outline_projection.ts";
import type { SavedBody } from "./block_body_draft.ts";
import type { SavedWorkspaceDto } from "./saved_workspace_dto.ts";
import type { SavedWorkspacePort } from "./saved_workspace_port.ts";
import { asWorkspaceCommandError, type WorkspaceCommandError } from "./workspace_command_error.ts";

/**
 * State owner of the v3 saved outline (`docs/design/v3-ipc-read-model.md`, 画面側の状態).
 *
 * - workspace: a rendering snapshot of the durable read model; the backend is its source of truth.
 * - selection and collapsed rows: screen state for this session only (saving folds is #408).
 * - Only the latest request publishes, an older generation never replaces a newer one, and
 *   nothing is published after `dispose`. A failed read keeps the last snapshot on screen.
 */
export class SavedOutlineController {
	#workspace = $state.raw<SavedWorkspaceDto | null>(null);
	#error = $state.raw<WorkspaceCommandError | null>(null);
	#loading = $state(false);
	#selectedId = $state<string | null>(null);
	readonly #collapsedIds = new SvelteSet<string>();
	readonly #rows = $derived.by(() =>
		this.#workspace ? savedOutlineRows(this.#workspace, this.#collapsedIds) : [],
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

	toggle(id: string): void {
		if (!this.#collapsedIds.delete(id)) this.#collapsedIds.add(id);
	}

	/** Revokes the pending request's right to publish. */
	dispose(): void {
		this.#request += 1;
		this.#loading = false;
	}

	#publish(workspace: SavedWorkspaceDto): void {
		if (this.#workspace && workspace.generation < this.#workspace.generation) return;
		this.#workspace = workspace;
		const ids = new Set(workspace.topics.flatMap((topic) => topic.blocks.map(({ id }) => id)));
		if (this.#selectedId && !ids.has(this.#selectedId)) this.#selectedId = null;
		for (const id of [...this.#collapsedIds]) if (!ids.has(id)) this.#collapsedIds.delete(id);
	}
}
