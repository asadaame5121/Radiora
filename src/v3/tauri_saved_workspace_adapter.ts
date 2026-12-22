import { invoke } from "@tauri-apps/api/core";
import * as v from "valibot";
import { ReadErrorSchema, SavedWorkspaceSchema } from "./saved_workspace_dto.ts";
import { type SavedWorkspacePort, SavedWorkspaceReadError } from "./saved_workspace_port.ts";

type Invoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;

const READ_COMMAND = "read_saved_workspace";

/**
 * The only module that imports `@tauri-apps/api` (guarded by `tests/v3_ui_boundary_test.ts`).
 * Validates both outcomes, so callers never see a raw IPC value.
 */
export function createTauriSavedWorkspaceAdapter(call: Invoke = invoke): SavedWorkspacePort {
	return {
		async read() {
			let raw: unknown;
			try {
				raw = await call(READ_COMMAND, { request: {} });
			} catch (cause) {
				throw toReadError(cause);
			}
			const parsed = v.safeParse(SavedWorkspaceSchema, raw);
			if (parsed.success) return parsed.output;
			throw new SavedWorkspaceReadError(
				"invalid_response",
				"読み込んだデータの形式が正しくありません。",
				{ cause: new v.ValiError(parsed.issues) },
			);
		},
	};
}

function toReadError(cause: unknown): SavedWorkspaceReadError {
	const parsed = v.safeParse(ReadErrorSchema, cause);
	if (parsed.success) {
		const { kind, message, blockId } = parsed.output;
		return new SavedWorkspaceReadError(kind, message, { blockId, cause });
	}
	return new SavedWorkspaceReadError("transport", "アプリ本体と通信できませんでした。", { cause });
}
