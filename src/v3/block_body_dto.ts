import * as v from "valibot";
import { BodyVersionSchema, CountSchema, LogicalIdSchema } from "./saved_workspace_dto.ts";

/**
 * Runtime schemas of the body write DTOs. The contract is `docs/design/v3-ipc-read-model.md`; the
 * Rust side is `crates/radiora-desktop/src/write_dto.rs`.
 */

/** Response of `save_block_body` and `retry_pending_save`; sent only after the change is durable. */
export const SavedBodySchema = v.strictObject({
	requestId: v.pipe(v.string(), v.uuid()),
	blockId: LogicalIdSchema,
	/** The version right after this request, also when `replayed`. */
	bodyVersion: BodyVersionSchema,
	generation: CountSchema,
	replayed: v.boolean(),
});

export const ReopenedSchema = v.strictObject({ reopened: v.boolean() });

export type SavedBodyDto = v.InferOutput<typeof SavedBodySchema>;
export type ReopenedDto = v.InferOutput<typeof ReopenedSchema>;

/** Request of `save_block_body`; validated by the backend. */
export type SaveBlockBodyRequest = {
	readonly requestId: string;
	readonly blockId: string;
	readonly baseBodyVersion: string;
	readonly body: string;
};
