import { toEditorText } from "./body_newlines.ts";
import type { WorkspaceErrorKind } from "./workspace_command_error.ts";

export type SavedBody = { readonly body: string; readonly bodyVersion: string };

/** Why a draft is not being saved until the user acts. */
export type DraftProblem = {
	readonly kind: "conflict" | "refused";
	readonly message: string;
};

/** Unsaved input of one Block, kept until the saved body shows the same text. */
export type BodyDraft = {
	/** Editor form: LF line breaks only. */
	readonly text: string;
	/** The saved body this input was written against. */
	readonly base: SavedBody;
	/** The read model shows `base` from this generation on; 0 when it already did. */
	readonly baseGeneration: number;
	readonly problem: DraftProblem | null;
};

/** Line breaks alone are not an edit. */
export function isEdited(draft: BodyDraft): boolean {
	return draft.text !== toEditorText(draft.base.body);
}

/** A lone surrogate cannot cross the IPC boundary; it becomes U+FFFD. */
export function wellFormed(text: string): string {
	return text.replace(/\p{Surrogate}/gu, "\uFFFD");
}

/** Errors about the Block or the request itself: other Blocks can still be saved. */
const PROBLEM_KINDS: ReadonlySet<WorkspaceErrorKind> = new Set([
	"body_conflict",
	"block_not_found",
	"block_in_trash",
	"reference_item",
	"body_too_large",
	"invalid_request",
	"request_reused",
]);

/** `null` for a failure of the workspace, which stops every save. */
export function draftProblem(kind: WorkspaceErrorKind, message: string): DraftProblem | null {
	if (!PROBLEM_KINDS.has(kind)) return null;
	return { kind: kind === "body_conflict" ? "conflict" : "refused", message };
}
