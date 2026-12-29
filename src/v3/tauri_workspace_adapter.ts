import { invoke } from "@tauri-apps/api/core";
import * as v from "valibot";
import { ReopenedSchema, SavedBodySchema } from "./block_body_dto.ts";
import type { BlockBodyPort } from "./block_body_port.ts";
import { SavedWorkspaceSchema, WorkspaceErrorSchema } from "./saved_workspace_dto.ts";
import type { SavedWorkspacePort } from "./saved_workspace_port.ts";
import { asWorkspaceCommandError, WorkspaceCommandError } from "./workspace_command_error.ts";

type Invoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;

/**
 * The only module that imports `@tauri-apps/api` (guarded by `tests/v3_ui_boundary_test.ts`).
 * Validates both outcomes, so callers never see a raw IPC value.
 */
export function createTauriWorkspaceAdapter(
	call: Invoke = invoke,
): SavedWorkspacePort & BlockBodyPort {
	async function send<T>(
		command: string,
		request: object,
		schema: v.GenericSchema<unknown, T>,
	): Promise<T> {
		let raw: unknown;
		try {
			raw = await call(command, { request });
		} catch (cause) {
			throw toCommandError(cause);
		}
		const parsed = v.safeParse(schema, raw);
		if (parsed.success) return parsed.output;
		throw invalidResponse(new v.ValiError(parsed.issues));
	}

	return {
		read: () => send("read_saved_workspace", {}, SavedWorkspaceSchema),
		async save(request) {
			const saved = await send("save_block_body", request, SavedBodySchema);
			if (saved.requestId === request.requestId && saved.blockId === request.blockId) return saved;
			throw invalidResponse(new Error("The answer belongs to another save request."));
		},
		retryPending: () => send("retry_pending_save", {}, SavedBodySchema),
		reopen: () => send("reopen_workspace", {}, ReopenedSchema),
	};
}

function invalidResponse(cause: Error): WorkspaceCommandError {
	return new WorkspaceCommandError(
		"invalid_response",
		"アプリ本体から受け取ったデータの形式が正しくありません。",
		{ cause },
	);
}

function toCommandError(cause: unknown): WorkspaceCommandError {
	const parsed = v.safeParse(WorkspaceErrorSchema, cause);
	if (!parsed.success) return asWorkspaceCommandError(cause);
	const { kind, message, blockId } = parsed.output;
	return new WorkspaceCommandError(kind, message, { blockId, cause });
}
