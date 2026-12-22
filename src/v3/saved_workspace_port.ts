import type { ReadErrorDto, SavedWorkspaceDto } from "./saved_workspace_dto.ts";

/** Backend kinds plus the two the frontend adapter detects itself. */
export type ReadErrorKind = ReadErrorDto["kind"] | "invalid_response" | "transport";

/** Reads the durable workspace. Rejects only with `SavedWorkspaceReadError`. */
export interface SavedWorkspacePort {
	read(): Promise<SavedWorkspaceDto>;
}

/** A refused read: branch on `kind`, show `message`. */
export class SavedWorkspaceReadError extends Error {
	readonly kind: ReadErrorKind;
	readonly blockId: string | null;

	constructor(
		kind: ReadErrorKind,
		message: string,
		options: { readonly blockId?: string | null; readonly cause?: unknown } = {},
	) {
		super(message, { cause: options.cause });
		this.name = "SavedWorkspaceReadError";
		this.kind = kind;
		this.blockId = options.blockId ?? null;
	}
}
