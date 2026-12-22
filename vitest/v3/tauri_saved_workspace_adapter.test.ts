import { describe, expect, it, vi } from "vitest";
import { createTauriSavedWorkspaceAdapter } from "../../src/v3/tauri_saved_workspace_adapter.ts";
import { block, uuid, workspace } from "./saved_workspace_fixture.ts";

describe("createTauriSavedWorkspaceAdapter", () => {
	it("calls the read command with an empty request and returns the validated response", async () => {
		const saved = workspace(3, [block(1, null, 0)]);
		const call = vi.fn().mockResolvedValue(saved);
		await expect(createTauriSavedWorkspaceAdapter(call).read()).resolves.toEqual(saved);
		expect(call).toHaveBeenCalledExactlyOnceWith("read_saved_workspace", { request: {} });
	});

	it("turns an invalid response into invalid_response", async () => {
		const adapter = createTauriSavedWorkspaceAdapter(async () => ({ generation: 1 }));
		await expect(adapter.read()).rejects.toMatchObject({ kind: "invalid_response" });
	});

	it("keeps the kind, message and block of a backend error", async () => {
		const error = { kind: "body_too_large", message: "上限", blockId: uuid(4) };
		const adapter = createTauriSavedWorkspaceAdapter(() => Promise.reject(error));
		await expect(adapter.read()).rejects.toMatchObject({
			name: "SavedWorkspaceReadError",
			...error,
			cause: error,
		});
	});

	it("reports any other rejection as transport without showing its text", async () => {
		for (const cause of ["C:/secret not allowed", new Error("no IPC"), { kind: "sql" }]) {
			const adapter = createTauriSavedWorkspaceAdapter(() => Promise.reject(cause));
			await expect(adapter.read()).rejects.toMatchObject({
				kind: "transport",
				message: "アプリ本体と通信できませんでした。",
				cause,
			});
		}
	});
});
