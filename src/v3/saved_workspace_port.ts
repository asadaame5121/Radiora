import type { SavedWorkspaceDto } from "./saved_workspace_dto.ts";

/** Reads the durable workspace. Rejects only with `WorkspaceCommandError`. */
export interface SavedWorkspacePort {
	read(): Promise<SavedWorkspaceDto>;
}
