import { describe, expect, it, vi } from "vitest";
import { createTauriWorkspaceAdapter } from "../../src/v3/tauri_workspace_adapter.ts";
import { block, uuid, workspace } from "./saved_workspace_fixture.ts";

describe("createTauriWorkspaceAdapter", () => {
	it("calls the read command with an empty request and returns the validated response", async () => {
		const saved = workspace(3, [block(1, null, 0)]);
		const call = vi.fn().mockResolvedValue(saved);
		await expect(createTauriWorkspaceAdapter(call).read()).resolves.toEqual(saved);
		expect(call).toHaveBeenCalledExactlyOnceWith("read_saved_workspace", { request: {} });
	});

	it("turns an invalid response into invalid_response", async () => {
		const adapter = createTauriWorkspaceAdapter(async () => ({ generation: 1 }));
		await expect(adapter.read()).rejects.toMatchObject({ kind: "invalid_response" });
	});

	it("keeps the kind, message and block of a backend error", async () => {
		const error = { kind: "body_too_large", message: "上限", blockId: uuid(4) };
		const adapter = createTauriWorkspaceAdapter(() => Promise.reject(error));
		await expect(adapter.read()).rejects.toMatchObject({
			name: "WorkspaceCommandError",
			...error,
			cause: error,
		});
	});

	it("reports any other rejection as transport without showing its text", async () => {
		for (const cause of ["C:/secret not allowed", new Error("no IPC"), { kind: "sql" }]) {
			const adapter = createTauriWorkspaceAdapter(() => Promise.reject(cause));
			await expect(adapter.read()).rejects.toMatchObject({
				kind: "transport",
				message: "アプリ本体と通信できませんでした。",
				cause,
			});
		}
	});

	const request = {
		requestId: uuid(0xa1),
		blockId: uuid(1),
		baseBodyVersion: "v1",
		body: "本文\r\n",
	};
	const saved = {
		requestId: request.requestId,
		blockId: request.blockId,
		bodyVersion: "v2",
		generation: 4,
		replayed: false,
	};

	it("sends a save as it is and returns the validated answer", async () => {
		const call = vi.fn().mockResolvedValue(saved);
		await expect(createTauriWorkspaceAdapter(call).save(request)).resolves.toEqual(saved);
		expect(call).toHaveBeenCalledExactlyOnceWith("save_block_body", { request });
	});

	it("refuses an answer to another save", async () => {
		for (const other of [{ requestId: uuid(0xa2) }, { blockId: uuid(2) }]) {
			const adapter = createTauriWorkspaceAdapter(async () => ({ ...saved, ...other }));
			await expect(adapter.save(request)).rejects.toMatchObject({ kind: "invalid_response" });
		}
	});

	it("retries and reopens with empty requests", async () => {
		const call = vi.fn().mockResolvedValueOnce(saved).mockResolvedValueOnce({ reopened: true });
		const adapter = createTauriWorkspaceAdapter(call);
		await expect(adapter.retryPending()).resolves.toEqual(saved);
		await expect(adapter.reopen()).resolves.toEqual({ reopened: true });
		expect(call.mock.calls).toEqual([
			["retry_pending_save", { request: {} }],
			["reopen_workspace", { request: {} }],
		]);
	});
});
