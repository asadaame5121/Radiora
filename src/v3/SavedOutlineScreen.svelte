<script lang="ts">
	import { onMount } from "svelte";
	import { DEFAULT_UI_VOCABULARY } from "../shared/ui_vocabulary.ts";
	import type { OutlineRowSource } from "../ui/outline_row_source.ts";
	import type { OutlineHelpers, OutlineRowHandlers } from "../ui/outline_row_types.ts";
	import { OutlineVirtualViewportController } from "../ui/outline_virtual_viewport_controller.svelte.ts";
	import OutlineView from "../ui/OutlineView.svelte";
	import type { SavedOutlineController } from "./saved_outline_controller.svelte.ts";

	/** Read-only screen: shows controller state in the shared Outline View and forwards callbacks. */
	let { controller }: { controller: SavedOutlineController } = $props();

	const viewport = new OutlineVirtualViewportController({
		rowIds: () => controller.rows.map((row) => row.item.id),
		protectedIds: () => (controller.selectedId ? [controller.selectedId] : []),
		focusFallback: (id) => controller.select(id),
	});
	const handlers: OutlineRowHandlers<OutlineRowSource> = {
		deselectFromBlank: (event) => {
			if (event.button === 0) controller.select(null);
		},
		toggle: (row) => controller.toggle(row.item.id),
		selectOccurrence: (id) => controller.select(id),
	};
	const helpers: OutlineHelpers<OutlineRowSource> = {
		bodyFor: () => "",
		titleFor: (item) =>
			item.reference?.heading || item.text.trim().split(/\r?\n/, 1)[0] || "無題のメモ",
	};

	onMount(() => {
		void controller.load();
		return () => controller.dispose();
	});
</script>

<main class="saved-outline">
	<div class="toolbar">
		<button type="button" disabled={controller.loading} onclick={() => controller.load()}>
			再読込
		</button>
	</div>
	{#if controller.error}
		<div class="read-error" role="alert" data-error-kind={controller.error.kind}>
			<p>{controller.error.message}</p>
			{#if controller.loaded}<p>前回読み込んだ内容を表示しています。</p>{/if}
		</div>
	{/if}
	{#if controller.loaded || controller.loading}
		<OutlineView
			{viewport}
			outlineContextTitle="アウトライン"
			visibleRows={controller.rows}
			vocabulary={DEFAULT_UI_VOCABULARY}
			loading={controller.loading}
			hasSnapshot={controller.loaded}
			snapshotItemsLength={controller.blockCount}
			selectedId={controller.selectedId}
			{handlers}
			{helpers}
		/>
	{/if}
	{#if controller.loaded && controller.blockCount === 0}
		<p class="empty">保存済みのメモはまだありません。</p>
	{/if}
</main>

<style>
	.saved-outline {
		height: 100vh;
		overflow-y: auto;
		padding: 18px 24px;
	}
	.toolbar {
		display: flex;
		justify-content: flex-end;
	}
	.read-error {
		margin: 12px 0;
		padding: 10px 14px;
		border: 1px solid var(--theme-error-border, var(--red));
		border-radius: 6px;
		color: var(--theme-error-text, var(--text));
		background: var(--theme-error-bg, var(--surface-raised));
	}
	.read-error p {
		margin: 0;
	}
	.empty {
		color: var(--muted);
	}
</style>
