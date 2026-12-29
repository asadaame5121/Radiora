import type { ReopenedDto, SaveBlockBodyRequest, SavedBodyDto } from "./block_body_dto.ts";

/**
 * The single way to write a Block body. Every method rejects only with `WorkspaceCommandError`.
 * Sending the same request again never applies it twice.
 */
export interface BlockBodyPort {
	/** Resolves once the change is durable. The backend retries a failing save by itself. */
	save(request: SaveBlockBodyRequest): Promise<SavedBodyDto>;
	/** Tries again to make the applied change durable; applies nothing. */
	retryPending(): Promise<SavedBodyDto>;
	/** Opens the workspace again from its durable state, unless nothing is pending. */
	reopen(): Promise<ReopenedDto>;
}
