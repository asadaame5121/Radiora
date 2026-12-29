import type { OutlineRowSource } from "../ui/outline_row_source.ts";
import type { VisibleRow } from "../ui/outline_view_model.ts";
import { toEditorText } from "./body_newlines.ts";
import type { BlockRowDto, SavedWorkspaceDto } from "./saved_workspace_dto.ts";

function rowSource(block: BlockRowDto, collapsed: boolean): OutlineRowSource {
	const base = { id: block.id, parentId: block.parentId, collapsed };
	if (block.kind === "block") return { ...base, text: block.body };
	const { target, heading } = block;
	return {
		...base,
		text: target.state === "live" ? target.body : "",
		reference: { heading, state: target.state },
	};
}

/**
 * Rows of the saved outline with descendants of collapsed rows left out. The DTO is already in
 * outline order, so a single pass over depths is enough.
 */
export function savedOutlineRows(
	workspace: SavedWorkspaceDto,
	isCollapsed: (id: string) => boolean,
): VisibleRow<OutlineRowSource>[] {
	const rows: VisibleRow<OutlineRowSource>[] = [];
	for (const { blocks } of workspace.topics) {
		let hiddenBelow = Number.POSITIVE_INFINITY;
		blocks.forEach((block, index) => {
			if (block.depth > hiddenBelow) return;
			const collapsed = isCollapsed(block.id);
			hiddenBelow = collapsed ? block.depth : Number.POSITIVE_INFINITY;
			rows.push({
				item: rowSource(block, collapsed),
				depth: block.depth,
				hasChildren: (blocks[index + 1]?.depth ?? 0) > block.depth,
				stash: false,
			});
		});
	}
	return rows;
}

/** The Blocks above `id`, nearest first; `null` when the outline has no such Block. */
export function ancestorIds(workspace: SavedWorkspaceDto, id: string): readonly string[] | null {
	for (const { blocks } of workspace.topics) {
		const parents = new Map(blocks.map((block) => [block.id, block.parentId]));
		if (!parents.has(id)) continue;
		const ancestors: string[] = [];
		for (let next = parents.get(id); next; next = parents.get(next)) ancestors.push(next);
		return ancestors;
	}
	return null;
}

/**
 * The rows as the editors show them: unsaved text where a Block has a draft, and LF line breaks.
 * A reference item keeps showing the saved body of its target.
 */
export function editableOutlineRows(
	rows: readonly VisibleRow<OutlineRowSource>[],
	draftText: (id: string) => string | null,
): VisibleRow<OutlineRowSource>[] {
	return rows.map((row) => {
		if (row.item.reference) return row;
		const text = draftText(row.item.id) ?? toEditorText(row.item.text);
		return text === row.item.text ? row : { ...row, item: { ...row.item, text } };
	});
}
