import { readFileSync } from "node:fs";
import * as v from "valibot";
import { describe, expect, it } from "vitest";
import { ReopenedSchema, SavedBodySchema } from "../../src/v3/block_body_dto.ts";
import { WorkspaceErrorSchema } from "../../src/v3/saved_workspace_dto.ts";

/** The same file is checked against the Rust DTOs in `write_dto.rs` and `error_dto.rs`. */
const contract = JSON.parse(
	readFileSync("crates/radiora-desktop/contract/block_body_write.json", "utf8"),
);

describe("body write DTOs", () => {
	it("accept the recorded Rust responses unchanged", () => {
		expect(v.parse(SavedBodySchema, contract.saved)).toEqual(contract.saved);
		expect(v.parse(ReopenedSchema, contract.reopened)).toEqual(contract.reopened);
	});

	it("reject unknown fields and wrong values", () => {
		for (const extra of [
			{ path: "C:/x" },
			{ requestId: "1" },
			{ blockId: "0190a6e0-0000-4000-8000-000000000001" },
			{ bodyVersion: "" },
			{ generation: -1 },
			{ replayed: null },
		])
			expect(v.is(SavedBodySchema, { ...contract.saved, ...extra })).toBe(false);
		expect(v.is(ReopenedSchema, { reopened: true, path: "x" })).toBe(false);
	});

	it("know exactly the recorded error kinds", () => {
		expect(WorkspaceErrorSchema.entries.kind.options).toEqual(contract.errorKinds);
	});
});
