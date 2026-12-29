import { SvelteMap } from "svelte/reactivity";
import { AutosaveTimers } from "./autosave_timers.ts";
import type { SaveBlockBodyRequest, SavedBodyDto } from "./block_body_dto.ts";
import {
	type BodyDraft,
	type DraftProblem,
	draftProblem,
	isEdited,
	type SavedBody,
	wellFormed,
} from "./block_body_draft.ts";
import type { BlockBodyPort } from "./block_body_port.ts";
import { restoreLineBreaks } from "./body_newlines.ts";
import { asWorkspaceCommandError, type WorkspaceCommandError } from "./workspace_command_error.ts";

/** The saved read model as this feature needs it; `SavedOutlineController` owns it. */
export interface SavedBodySource {
	/** Generation of the shown read model; 0 before the first one. */
	readonly generation: number;
	savedBody(id: string): SavedBody | null;
	/** Reads again. Records its own failures and never rejects. */
	load(): Promise<void>;
}

/** `stopped`: unsaved while saving is stopped for the whole workspace. */
export type BodySaveStatus = "saved" | "unsaved" | "saving" | "stopped" | DraftProblem["kind"];

/** A draft the user has to decide about. */
export type DraftIssue = DraftProblem & {
	readonly id: string;
	readonly text: string;
	/** Conflicts only: the body saved by the other operation, once it has been read. */
	readonly latest: string | null;
};

/**
 * State owner of body editing and saving in v3 (`docs/design/ui-state-ownership.md`).
 *
 * - drafts: unsaved input per Block. No failure drops them; only the saved read model showing the
 *   same text, or the user's explicit discard, does.
 * - One write at a time. A save whose result is not settled is sent again unchanged (same request
 *   ID), so the backend settles it from its receipt instead of applying it twice.
 * - `failure` stops all saves of the workspace until `retry` or `reload` succeeds; input goes on.
 * - Results belong to a Block, never to the selection, so changing the selection cannot
 *   misplace them. After `dispose` nothing is sent or published; a running save completes.
 */
export class BlockBodyEditController {
	readonly #drafts = new SvelteMap<string, BodyDraft>();
	#unsettled = $state.raw<SaveBlockBodyRequest | null>(null);
	#sending = $state(false);
	#recovering = $state(false);
	#failure = $state.raw<WorkspaceCommandError | null>(null);
	readonly #issues = $derived.by(() =>
		[...this.#drafts].flatMap(([id, { text, problem }]) =>
			problem ? [{ ...problem, id, text, latest: this.#latestFor(id)?.body ?? null }] : [],
		),
	);
	readonly #timers = new AutosaveTimers((id) => void this.save(id));
	readonly #due = new Set<string>();
	#sent: Promise<void> = Promise.resolve();
	#composingId = $state<string | null>(null);
	#disposed = false;
	readonly #port: BlockBodyPort;
	readonly #source: SavedBodySource;
	readonly #newRequestId: () => string;

	constructor(
		port: BlockBodyPort,
		source: SavedBodySource,
		newRequestId: () => string = () => crypto.randomUUID(),
	) {
		this.#port = port;
		this.#source = source;
		this.#newRequestId = newRequestId;
	}

	/** Why saving is stopped for the whole workspace. */
	get failure(): WorkspaceCommandError | null {
		return this.#failure;
	}

	get recovering(): boolean {
		return this.#recovering;
	}

	get issues(): readonly DraftIssue[] {
		return this.#issues;
	}

	/** The unsaved text of a Block in editor form, or `null` when the saved body is current. */
	draftText(id: string): string | null {
		return this.#drafts.get(id)?.text ?? null;
	}

	statusOf(id: string): BodySaveStatus {
		const draft = this.#drafts.get(id);
		if (draft?.problem) return draft.problem.kind;
		if (this.#sending && this.#unsettled?.blockId === id) return "saving";
		// The editor hands over composed text (IME) only once it is confirmed.
		if (this.#composingId !== id && (!draft || !isEdited(draft))) return "saved";
		return this.#failure ? "stopped" : "unsaved";
	}

	/** Takes the editor's text after an input. */
	input(id: string, value: string): void {
		const text = wellFormed(value);
		const current = this.#drafts.get(id);
		const base = current?.base ?? this.#source.savedBody(id);
		if (!base) return;
		// A refused draft is judged again with its new text; a conflict needs a decision.
		const problem = current?.problem?.kind === "conflict" ? current.problem : null;
		this.#drafts.set(id, { text, base, baseGeneration: current?.baseGeneration ?? 0, problem });
		if (this.#dropShown(id)) this.#timers.cancel(id);
		else if (!problem && this.#composingId !== id) this.#timers.restart(id);
	}

	/** Nothing of this Block is saved while its text is being composed (IME). */
	compositionStart(id: string): void {
		this.#composingId = id;
		this.#timers.cancel(id);
	}

	compositionEnd(id: string): void {
		if (this.#composingId !== id) return;
		this.#composingId = null;
		if (this.#isSavable(id)) this.#timers.restart(id);
	}

	/** Saves the draft of one Block now, or right after the running save. */
	save(id: string): Promise<void> {
		this.#timers.cancel(id);
		this.#due.add(id);
		return this.#sendDue();
	}

	/**
	 * Saves every draft now; call it before the selection or the screen changes. `false` when some
	 * input is still unsaved, which stays in its draft.
	 */
	async flushForNavigation(): Promise<boolean> {
		this.#queueDrafts();
		await this.#sendDue();
		return ![...this.#drafts.values()].some(isEdited);
	}

	/** Retries only the persistence of the change that failed, then saves the remaining drafts. */
	retry(): Promise<void> {
		return this.#recover(async () => {
			try {
				await this.#port.retryPending();
			} catch (cause) {
				const error = asWorkspaceCommandError(cause);
				// Settled already, or never applied: sending the unsettled save again decides it.
				if (error.kind !== "nothing_to_retry") throw error;
			}
		});
	}

	/** Reads the workspace again, reopening it from its durable state when a change is stuck. */
	async reload(): Promise<void> {
		await this.flushForNavigation();
		await this.#recover(async () => {
			await this.#port.reopen();
		});
	}

	/** Conflict: saves the draft on top of the latest body, which `issues` shows. */
	async overwrite(id: string): Promise<void> {
		const draft = this.#drafts.get(id);
		const latest = this.#latestFor(id);
		if (!draft || !latest) return;
		this.#drafts.set(id, { ...draft, base: latest, baseGeneration: 0, problem: null });
		if (!this.#dropShown(id)) await this.save(id);
	}

	/** Refused: asks the backend again, e.g. after the Block was restored from the trash. */
	async resubmit(id: string): Promise<void> {
		const draft = this.#drafts.get(id);
		if (draft?.problem?.kind !== "refused") return;
		this.#drafts.set(id, { ...draft, problem: null });
		await this.save(id);
	}

	/** Drops the draft of a Block with a problem; the saved body is shown again. */
	discard(id: string): void {
		if (this.#drafts.get(id)?.problem) this.#drafts.delete(id);
	}

	/** Cancels the timers and revokes the right to publish. */
	dispose(): void {
		this.#disposed = true;
		this.#timers.cancelAll();
		this.#due.clear();
	}

	#sendDue(): Promise<void> {
		if (!this.#sending) this.#sent = this.#sendAll();
		return this.#sent;
	}

	async #sendAll(): Promise<void> {
		this.#sending = true;
		try {
			for (let next = this.#nextSave(); next; next = this.#nextSave()) await this.#send(next);
		} finally {
			this.#sending = false;
		}
	}

	#nextSave(): SaveBlockBodyRequest | null {
		if (this.#disposed || this.#failure || this.#recovering) return null;
		if (this.#unsettled) return this.#unsettled;
		for (const id of this.#due) {
			this.#due.delete(id);
			const draft = this.#drafts.get(id);
			if (!draft || !this.#isSavable(id)) continue;
			return {
				requestId: this.#newRequestId(),
				blockId: id,
				baseBodyVersion: draft.base.bodyVersion,
				body: restoreLineBreaks(draft.text, draft.base.body),
			};
		}
		return null;
	}

	async #send(request: SaveBlockBodyRequest): Promise<void> {
		this.#unsettled = request;
		try {
			const saved = await this.#saveOnce(request);
			if (!this.#disposed) await this.#settle(request, saved);
		} catch (cause) {
			if (!this.#disposed) await this.#recordFailure(request, asWorkspaceCommandError(cause));
		}
	}

	/** When the answer is lost the outcome is unknown: the same request asks for it once more. */
	async #saveOnce(request: SaveBlockBodyRequest): Promise<SavedBodyDto> {
		try {
			return await this.#port.save(request);
		} catch (cause) {
			const { kind } = asWorkspaceCommandError(cause);
			if (this.#disposed || (kind !== "transport" && kind !== "invalid_response")) throw cause;
			return this.#port.save(request);
		}
	}

	/** Input made during the save stays a draft, now based on the body just saved. */
	async #settle(request: SaveBlockBodyRequest, saved: SavedBodyDto): Promise<void> {
		this.#unsettled = null;
		const draft = this.#drafts.get(request.blockId);
		if (draft) {
			this.#drafts.set(request.blockId, {
				...draft,
				base: { body: request.body, bodyVersion: saved.bodyVersion },
				baseGeneration: saved.generation,
			});
		}
		await this.#readSaved();
	}

	async #recordFailure(request: SaveBlockBodyRequest, error: WorkspaceCommandError): Promise<void> {
		const problem = draftProblem(error.kind, error.message);
		if (!problem) {
			this.#failure = error;
			return;
		}
		this.#unsettled = null;
		const draft = this.#drafts.get(request.blockId);
		if (draft) this.#drafts.set(request.blockId, { ...draft, problem });
		await this.#readSaved();
	}

	async #recover(step: () => Promise<void>): Promise<void> {
		if (this.#recovering || this.#disposed) return;
		this.#recovering = true;
		try {
			await this.#sent;
			await step();
			if (this.#disposed) return;
			this.#failure = null;
			await this.#readSaved();
		} catch (cause) {
			if (!this.#disposed) this.#failure = asWorkspaceCommandError(cause);
		} finally {
			this.#recovering = false;
		}
		this.#queueDrafts();
		await this.#sendDue();
	}

	async #readSaved(): Promise<void> {
		await this.#source.load();
		if (this.#disposed) return;
		for (const id of [...this.#drafts.keys()]) this.#dropShown(id);
		// The editor of a Block that is gone cannot report the end of its composition.
		if (this.#composingId && !this.#source.savedBody(this.#composingId)) this.#composingId = null;
	}

	/** Drops a draft the read model already shows; returns whether it did. */
	#dropShown(id: string): boolean {
		const draft = this.#drafts.get(id);
		if (!draft || isEdited(draft) || this.#unsettled?.blockId === id) return false;
		if (this.#source.generation < draft.baseGeneration) return false;
		return this.#drafts.delete(id);
	}

	#queueDrafts(): void {
		for (const id of this.#drafts.keys()) {
			if (!this.#isSavable(id)) continue;
			this.#timers.cancel(id);
			this.#due.add(id);
		}
	}

	#isSavable(id: string): boolean {
		const draft = this.#drafts.get(id);
		return !!draft && !draft.problem && isEdited(draft) && this.#composingId !== id;
	}

	/** The saved body of a conflicting Block, once the read model shows the other operation. */
	#latestFor(id: string): SavedBody | null {
		const draft = this.#drafts.get(id);
		const saved = this.#source.savedBody(id);
		if (draft?.problem?.kind !== "conflict" || !saved) return null;
		return saved.bodyVersion === draft.base.bodyVersion ? null : saved;
	}
}
