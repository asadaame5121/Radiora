import type { SaveBlockBodyRequest, SavedBodyDto } from "../../src/v3/block_body_dto.ts";
import type { BlockBodyPort } from "../../src/v3/block_body_port.ts";
import type { BlockRowDto } from "../../src/v3/saved_workspace_dto.ts";
import type { SavedWorkspacePort } from "../../src/v3/saved_workspace_port.ts";
import {
	WorkspaceCommandError,
	type WorkspaceErrorKind,
} from "../../src/v3/workspace_command_error.ts";
import { block, reference, uuid, workspace } from "./saved_workspace_fixture.ts";

type Body = { body: string; bodyVersion: string };
/** Place of a Block or, with `target`, of a reference item. The first row of a Topic is its root. */
type Place = { n: number; under?: number; depth?: number; target?: number; heading?: string };
type Pending = { request: SaveBlockBodyRequest; next: Body };

const refuse = (kind: WorkspaceErrorKind, blockId: string | null = null) =>
	new WorkspaceCommandError(kind, kind, { blockId });

/**
 * A small model of the Rust writer: receipts before the version check, per-Block versions that
 * never repeat, and one applied change that may await persistence. Each Block is a Topic root
 * unless `outline` places it.
 */
export class FakeWorkspaceBackend implements SavedWorkspacePort, BlockBodyPort {
	readonly blocks = new Map<string, Body>();
	readonly trashed = new Set<string>();
	/** Topics in outline order. The caller lists no descendant of a trashed Block. */
	outline: readonly (readonly Place[])[] | null = null;
	/** Every save request received, in order. */
	readonly received: SaveBlockBodyRequest[] = [];
	/** Bodies made durable, in order: a save applied twice would show up twice. */
	readonly appended: string[] = [];
	readonly calls = { read: 0, retry: 0, reopen: 0 };
	/** Persistence fails while set. */
	failing = false;
	reopenFails = false;
	/** The next answers are lost although the save was handled. */
	lostAnswers = 0;
	/** While set, save answers wait for it. */
	gate: Promise<void> | null = null;
	#generation = 0;
	#issued = 0;
	#pending: Pending | null = null;
	readonly #receipts = new Map<string, { content: string; saved: SavedBodyDto }>();

	constructor(bodies: Record<number, string>) {
		for (const [n, body] of Object.entries(bodies))
			this.blocks.set(uuid(Number(n)), { body, bodyVersion: this.#newVersion() });
	}

	bodyOf(n: number): string | undefined {
		return this.blocks.get(uuid(n))?.body;
	}

	async read() {
		this.calls.read += 1;
		if (this.#pending) throw refuse("persist_pending");
		if (this.outline) {
			const topics = this.outline.map((places) => places.flatMap((place) => this.#row(place)));
			return workspace(this.#generation, ...topics);
		}
		const topics = [...this.blocks]
			.filter(([id]) => !this.trashed.has(id))
			.map(([id, body]): BlockRowDto[] => [
				{ id, parentId: null, depth: 0, kind: "block", ...body },
			]);
		return workspace(this.#generation, ...topics);
	}

	#row({ n, under, depth = 0, target, heading }: Place): BlockRowDto[] {
		const id = uuid(target ?? n);
		const body = this.blocks.get(id);
		if (target !== undefined && under !== undefined) {
			const row = (target: Parameters<typeof reference>[3]) => [
				reference(n, under, depth, target, heading),
			];
			if (!body) return row({ id, state: "missing" });
			return row(this.trashed.has(id) ? { id, state: "trashed" } : { id, state: "live", ...body });
		}
		if (!body || this.trashed.has(id)) return [];
		return [{ ...block(n, under ?? null, depth), ...body }];
	}

	async save(request: SaveBlockBodyRequest) {
		this.received.push(request);
		if (this.gate) await this.gate;
		const saved = this.#execute(request);
		if (this.lostAnswers > 0) {
			this.lostAnswers -= 1;
			throw refuse("transport");
		}
		return saved;
	}

	async retryPending() {
		this.calls.retry += 1;
		if (!this.#pending) throw refuse("nothing_to_retry");
		return this.#persist(this.#pending);
	}

	async reopen() {
		this.calls.reopen += 1;
		if (this.reopenFails) throw refuse("workspace_unavailable");
		const reopened = this.#pending !== null;
		this.#pending = null;
		return { reopened };
	}

	#execute(request: SaveBlockBodyRequest): SavedBodyDto {
		if (this.#pending) {
			if (this.#pending.request.requestId !== request.requestId) throw refuse("persist_pending");
			return this.#persist(this.#pending);
		}
		const receipt = this.#receipts.get(request.requestId);
		if (receipt) {
			if (receipt.content !== JSON.stringify(request)) throw refuse("request_reused");
			return { ...receipt.saved, replayed: true };
		}
		const current = this.blocks.get(request.blockId);
		if (!current) throw refuse("block_not_found", request.blockId);
		if (this.trashed.has(request.blockId)) throw refuse("block_in_trash", request.blockId);
		if (current.bodyVersion !== request.baseBodyVersion)
			throw refuse("body_conflict", request.blockId);
		const next = { body: request.body, bodyVersion: this.#newVersion() };
		this.#pending = { request, next };
		return this.#persist(this.#pending);
	}

	#persist({ request, next }: Pending): SavedBodyDto {
		if (this.failing) throw refuse("persist_failed");
		this.#pending = null;
		this.blocks.set(request.blockId, next);
		this.appended.push(request.body);
		this.#generation += 1;
		const saved: SavedBodyDto = {
			requestId: request.requestId,
			blockId: request.blockId,
			bodyVersion: next.bodyVersion,
			generation: this.#generation,
			replayed: false,
		};
		this.#receipts.set(request.requestId, { content: JSON.stringify(request), saved });
		return saved;
	}

	#newVersion(): string {
		this.#issued += 1;
		return `v${this.#issued}`;
	}
}
