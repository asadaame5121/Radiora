import { readFileSync } from "node:fs";
import * as v from "valibot";
import { describe, expect, it } from "vitest";
import {
	MAX_BODY_BYTES,
	ReadErrorSchema,
	SavedWorkspaceSchema,
} from "../../src/v3/saved_workspace_dto.ts";
import { block, uuid, workspace } from "./saved_workspace_fixture.ts";

/** The same file is compared with the serialized Rust DTO in `crates/radiora-desktop/src/dto.rs`. */
const recorded = (): unknown =>
	JSON.parse(readFileSync("crates/radiora-desktop/contract/saved_workspace.json", "utf8"));
const accepts = (value: unknown) => v.is(SavedWorkspaceSchema, value);
const row = (extra: object) => ({
	generation: 1,
	topics: [{ blocks: [{ ...block(1, null, 0), ...extra }] }],
});
const reference = (target: object) => ({
	generation: 1,
	topics: [
		{
			blocks: [
				block(1, null, 0),
				{ id: uuid(2), parentId: uuid(1), depth: 1, kind: "reference", heading: null, target },
			],
		},
	],
});

describe("SavedWorkspaceSchema", () => {
	it("accepts the recorded Rust contract unchanged", () => {
		expect(v.parse(SavedWorkspaceSchema, recorded())).toEqual(recorded());
		expect(accepts(workspace(0))).toBe(true);
	});

	it("rejects unknown fields at every level", () => {
		expect(accepts(row({}))).toBe(true);
		expect(accepts({ ...workspace(1), path: "C:/x" })).toBe(false);
		expect(accepts({ generation: 1, topics: [{ blocks: [block(1, null, 0)], x: 1 }] })).toBe(false);
		expect(accepts(row({ treeId: "0@1" }))).toBe(false);
		expect(accepts(reference({ id: uuid(9), state: "missing" }))).toBe(true);
		expect(accepts(reference({ id: uuid(9), state: "missing", body: "purged" }))).toBe(false);
		expect(accepts(reference({ id: uuid(9), state: "trashed", body: "x" }))).toBe(false);
	});

	it("rejects missing fields, wrong types, unknown variants and arrays", () => {
		for (const value of [
			null,
			[],
			{},
			{ generation: 1 },
			row({ kind: "work" }),
			row({ body: null }),
			row({ bodyVersion: "" }),
			row({ id: "1" }),
			row({ id: "0190a6e0-0000-4000-8000-000000000001" }),
			reference({ id: uuid(9), state: "live" }),
			reference({ id: uuid(9), state: "purged" }),
		])
			expect(accepts(value)).toBe(false);
	});

	it("limits bodies by UTF-8 bytes, not by characters", () => {
		expect(accepts(row({ body: "a".repeat(MAX_BODY_BYTES) }))).toBe(true);
		const over = "あ".repeat(Math.floor(MAX_BODY_BYTES / 3) + 1);
		expect(over.length).toBeLessThan(MAX_BODY_BYTES);
		expect(accepts(row({ body: over }))).toBe(false);
	});

	it("accepts only safe non-negative integer generations", () => {
		expect(accepts(workspace(Number.MAX_SAFE_INTEGER))).toBe(true);
		for (const generation of [-1, 0.5, Number.MAX_SAFE_INTEGER + 1])
			expect(accepts(workspace(generation))).toBe(false);
	});

	it("rejects rows that are not one tree in outline order", () => {
		const a = block(1, null, 0);
		expect(accepts(workspace(1, [a, block(2, 1, 1), block(3, 2, 2), block(4, 1, 1)]))).toBe(true);
		expect(accepts(workspace(1, []))).toBe(false);
		expect(accepts(workspace(1, [block(2, 1, 1)]))).toBe(false);
		expect(accepts(workspace(1, [a, block(2, null, 0)]))).toBe(false);
		expect(accepts(workspace(1, [a, block(2, 1, 2)]))).toBe(false);
		expect(accepts(workspace(1, [a, block(2, 1, 1), block(3, 1, 2)]))).toBe(false);
		expect(accepts(workspace(1, [a], [a]))).toBe(false);
	});
});

describe("ReadErrorSchema", () => {
	it("accepts the stable kinds and nothing else", () => {
		for (const kind of [
			"invalid_request",
			"workspace_unavailable",
			"busy",
			"persist_pending",
			"recovery_required",
			"body_too_large",
			"storage",
		])
			expect(v.is(ReadErrorSchema, { kind, message: "m", blockId: null })).toBe(true);
		expect(v.is(ReadErrorSchema, { kind: "sql", message: "m", blockId: null })).toBe(false);
		expect(v.is(ReadErrorSchema, { kind: "busy", message: "m", blockId: null, path: "x" })).toBe(
			false,
		);
	});
});
