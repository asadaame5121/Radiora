import type { BlockRowDto, SavedWorkspaceDto } from "../../src/v3/saved_workspace_dto.ts";

/** Fixed UUIDv7 for test rows. */
export const uuid = (n: number): string =>
	`0190a6e0-0000-7000-8000-${n.toString(16).padStart(12, "0")}`;

export const block = (n: number, parent: number | null, depth: number, body = `b${n}`) =>
	({
		id: uuid(n),
		parentId: parent === null ? null : uuid(parent),
		depth,
		kind: "block",
		body,
		bodyVersion: `v${n}`,
	}) satisfies BlockRowDto;

type ReferenceTarget = Extract<BlockRowDto, { kind: "reference" }>["target"];

export const reference = (
	n: number,
	parent: number,
	depth: number,
	target: ReferenceTarget,
	heading: string | null = null,
) =>
	({
		id: uuid(n),
		parentId: uuid(parent),
		depth,
		kind: "reference",
		heading,
		target,
	}) satisfies BlockRowDto;

export const workspace = (generation: number, ...topics: BlockRowDto[][]): SavedWorkspaceDto => ({
	generation,
	topics: topics.map((blocks) => ({ blocks })),
});
