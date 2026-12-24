import * as v from "valibot";

/**
 * Runtime schemas of the `read_saved_workspace` DTOs and of the error every command answers with.
 * The contract is `docs/design/v3-ipc-read-model.md`; the Rust side is `dto.rs` and
 * `error_dto.rs` in `crates/radiora-desktop/src`.
 * IPC values are untrusted: unknown fields, oversized bodies and broken outlines are refused.
 */

/** Upper bound of one body or heading in UTF-8 bytes; equals `MAX_BODY_BYTES` in dto.rs. */
export const MAX_BODY_BYTES = 1_048_576;

const UUID_V7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export const LogicalIdSchema = v.pipe(v.string(), v.regex(UUID_V7));
const BodySchema = v.pipe(v.string(), v.maxBytes(MAX_BODY_BYTES));
/** Opaque: compared for equality only. */
export const BodyVersionSchema = v.pipe(v.string(), v.nonEmpty());
export const CountSchema = v.pipe(v.number(), v.safeInteger(), v.minValue(0));

const TargetSchema = v.variant("state", [
	v.strictObject({
		id: LogicalIdSchema,
		state: v.literal("live"),
		body: BodySchema,
		bodyVersion: BodyVersionSchema,
	}),
	v.strictObject({ id: LogicalIdSchema, state: v.literal("trashed") }),
	v.strictObject({ id: LogicalIdSchema, state: v.literal("missing") }),
]);

const placement = {
	id: LogicalIdSchema,
	parentId: v.nullable(LogicalIdSchema),
	depth: CountSchema,
};

const BlockRowSchema = v.variant("kind", [
	v.strictObject({
		...placement,
		kind: v.literal("block"),
		body: BodySchema,
		bodyVersion: BodyVersionSchema,
	}),
	v.strictObject({
		...placement,
		kind: v.literal("reference"),
		heading: v.nullable(BodySchema),
		target: TargetSchema,
	}),
]);

export type BlockRowDto = v.InferOutput<typeof BlockRowSchema>;
export type TargetDto = v.InferOutput<typeof TargetSchema>;

/** `blocks[0]` is the only root; every other row follows its parent in outline (pre-)order. */
function isOutline(blocks: readonly BlockRowDto[]): boolean {
	const path: string[] = [];
	return blocks.every((block, index) => {
		const isRoot = index === 0;
		if (isRoot !== (block.depth === 0) || block.depth > path.length) return false;
		const parentId = isRoot ? null : path[block.depth - 1];
		if (block.parentId !== parentId) return false;
		path.length = block.depth;
		path.push(block.id);
		return true;
	});
}

function hasUniqueIds(topics: readonly { readonly blocks: readonly BlockRowDto[] }[]): boolean {
	const ids = topics.flatMap((topic) => topic.blocks.map((block) => block.id));
	return new Set(ids).size === ids.length;
}

const TopicSchema = v.strictObject({
	blocks: v.pipe(
		v.array(BlockRowSchema),
		v.nonEmpty(),
		v.check((blocks) => isOutline(blocks), "blocks are not one tree in outline order"),
	),
});

export const SavedWorkspaceSchema = v.strictObject({
	generation: CountSchema,
	topics: v.pipe(
		v.array(TopicSchema),
		v.check((topics) => hasUniqueIds(topics), "duplicate block id"),
	),
});

export const WorkspaceErrorSchema = v.strictObject({
	kind: v.picklist([
		"invalid_request",
		"workspace_unavailable",
		"busy",
		"persist_pending",
		"persist_failed",
		"nothing_to_retry",
		"recovery_required",
		"body_conflict",
		"block_not_found",
		"block_in_trash",
		"reference_item",
		"request_reused",
		"body_too_large",
		"storage",
	]),
	message: v.string(),
	blockId: v.nullable(LogicalIdSchema),
});

export type SavedWorkspaceDto = v.InferOutput<typeof SavedWorkspaceSchema>;
export type WorkspaceErrorDto = v.InferOutput<typeof WorkspaceErrorSchema>;
