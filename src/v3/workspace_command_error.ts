import type { WorkspaceErrorDto } from "./saved_workspace_dto.ts";

/** Backend kinds plus the two the frontend adapter detects itself. */
export type WorkspaceErrorKind = WorkspaceErrorDto["kind"] | "invalid_response" | "transport";

/** A refused or failed command: branch on `kind`, show `message`. */
export class WorkspaceCommandError extends Error {
	readonly kind: WorkspaceErrorKind;
	readonly blockId: string | null;

	constructor(
		kind: WorkspaceErrorKind,
		message: string,
		options: { readonly blockId?: string | null; readonly cause?: unknown } = {},
	) {
		super(message, { cause: options.cause });
		this.name = "WorkspaceCommandError";
		this.kind = kind;
		this.blockId = options.blockId ?? null;
	}
}

/** Anything a port threw, as a `WorkspaceCommandError`; unknown causes become `transport`. */
export function asWorkspaceCommandError(cause: unknown): WorkspaceCommandError {
	return cause instanceof WorkspaceCommandError
		? cause
		: new WorkspaceCommandError("transport", "アプリ本体と通信できませんでした。", { cause });
}
