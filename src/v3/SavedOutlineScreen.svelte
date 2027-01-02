<script lang="ts">
	import { onMount } from "svelte";
	import { DEFAULT_UI_VOCABULARY } from "../shared/ui_vocabulary.ts";
	import { OutlineFocusAdapter } from "../ui/outline_focus_adapter.ts";
	import type { OutlineRowSource } from "../ui/outline_row_source.ts";
	import type { OutlineHelpers, OutlineRowHandlers } from "../ui/outline_row_types.ts";
	import type { EnsureOutlineRowMounted } from "../ui/outline_viewport_adapter.ts";
	import { outlineEditorId } from "../ui/outline_virtual_view_adapter.ts";
	import { OutlineVirtualViewportController } from "../ui/outline_virtual_viewport_controller.svelte.ts";
	import OutlineView from "../ui/OutlineView.svelte";
	import type {
		BlockBodyEditController,
		BodySaveStatus,
	} from "./block_body_edit_controller.svelte.ts";
	import DraftIssueList from "./DraftIssueList.svelte";
	import type { SavedOutlineController } from "./saved_outline_controller.svelte.ts";
	import { editableOutlineRows } from "./saved_outline_projection.ts";

	/** Shows the state of both controllers in the shared Outline View and forwards callbacks. */
	let {
		controller,
		editing,
	}: { controller: SavedOutlineController; editing: BlockBodyEditController } = $props();

	const STATUS_LABEL: Record<BodySaveStatus, string> = {
		saved: "保存済み",
		unsaved: "未保存",
		saving: "保存中…",
		stopped: "未保存（保存を停止中）",
		conflict: "未保存（競合）",
		refused: "未保存（保存できません）",
	};

	const rows = $derived(editableOutlineRows(controller.rows, (id) => editing.draftText(id)));
	/** Every save reads again; showing that would move the rows for a moment after each autosave. */
	const firstLoading = $derived(controller.loading && !controller.loaded);
	const canRetry = $derived(
		editing.failure !== null || controller.error?.kind === "persist_pending",
	);
	/** The Block whose save state is shown: the selected one, or the target it refers to. */
	const statusTarget = $derived.by(() => {
		const id = controller.selectedId;
		if (!id) return null;
		if (controller.savedBody(id)) return { id, prefix: "" };
		const target = controller.liveTargetId(id);
		return target ? { id: target, prefix: "参照先: " } : null;
	});
	let ensureMounted: EnsureOutlineRowMounted | null = null;
	/** Only the latest move may take the focus, and only while its target stays selected. */
	const focus = new OutlineFocusAdapter({
		context: () => ({ pane: "saved-outline", origin: null }),
		canFocus: (id) => controller.selectedId === id,
		ensureMounted: async (id, current) => (await ensureMounted?.(id, current)) ?? false,
	});
	const viewport = new OutlineVirtualViewportController({
		rowIds: () => controller.rows.map((row) => row.item.id),
		protectedIds: () => (controller.selectedId ? [controller.selectedId] : []),
		focusFallback: select,
	});
	const handlers: OutlineRowHandlers<OutlineRowSource> = {
		deselectFromBlank: (event) => {
			if (event.button === 0) select(null);
		},
		toggle: (row) => controller.toggle(row.item.id),
		selectOccurrence: select,
		openReferenceTarget: openTarget,
		editing: {
			updateLocalText: (id, textarea) => editing.input(id, textarea.value),
		},
	};
	const helpers: OutlineHelpers<OutlineRowSource> = {
		bodyFor: () => "",
		titleFor: (item) =>
			item.reference?.heading || item.text.trim().split(/\r?\n/, 1)[0] || "無題のメモ",
	};

	/** Starts saving the drafts first; the selection itself never waits for a save. */
	function select(id: string | null): void {
		if (id !== controller.selectedId) void editing.flushForNavigation();
		controller.select(id);
	}

	/** Moves to the Block a reference item shows; like a selection, it never waits for a save. */
	function openTarget(referenceId: string): void {
		const target = controller.liveTargetId(referenceId);
		if (!target) return;
		void editing.flushForNavigation();
		if (controller.reveal(target)) focus.request(target, undefined, () => true);
	}

	function registerEnsureMounted(port: EnsureOutlineRowMounted): () => void {
		ensureMounted = port;
		return () => {
			if (ensureMounted === port) ensureMounted = null;
		};
	}

	function saveOnShortcut(event: KeyboardEvent): void {
		if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "s") return;
		event.preventDefault();
		void editing.flushForNavigation();
	}

	function withEditor(event: Event, action: (id: string) => unknown): void {
		const id = outlineEditorId(event.target);
		if (id) void action(id);
	}

	onMount(() => {
		void controller.load();
		return () => {
			focus.dispose();
			editing.dispose();
			controller.dispose();
		};
	});
</script>

<svelte:window onkeydown={saveOnShortcut} />

<main
	class="saved-outline"
	oncompositionstart={(event) => withEditor(event, (id) => editing.compositionStart(id))}
	oncompositionend={(event) => withEditor(event, (id) => editing.compositionEnd(id))}
	onfocusout={(event) => withEditor(event, (id) => editing.save(id))}
>
	<div class="toolbar">
		{#if statusTarget}
			<span role="status" data-save-status={editing.statusOf(statusTarget.id)}>
				{statusTarget.prefix}{STATUS_LABEL[editing.statusOf(statusTarget.id)]}
			</span>
		{/if}
		<button
			type="button"
			disabled={firstLoading || editing.recovering}
			onclick={() => editing.reload()}
		>
			再読込
		</button>
	</div>
	{#if editing.failure}
		<div class="failure" role="alert" data-error-kind={editing.failure.kind}>
			<p>{editing.failure.message}</p>
			<p>保存を停止しています。入力した内容はこの画面に残っています。</p>
		</div>
	{/if}
	{#if controller.error}
		<div class="failure" role="alert" data-error-kind={controller.error.kind}>
			<p>{controller.error.message}</p>
			{#if controller.loaded}<p>前回読み込んだ内容を表示しています。</p>{/if}
		</div>
	{/if}
	{#if canRetry}
		<div class="recovery">
			<button type="button" disabled={editing.recovering} onclick={() => editing.retry()}>
				保存を再試行
			</button>
			<span>「再読込」は、最後に保存できた状態からワークスペースを開き直します。</span>
		</div>
	{/if}
	<DraftIssueList
		issues={editing.issues}
		onOverwrite={(id) => editing.overwrite(id)}
		onResubmit={(id) => editing.resubmit(id)}
		onDiscard={(id) => editing.discard(id)}
	/>
	{#if controller.loaded || controller.loading}
		<OutlineView
			{viewport}
			{registerEnsureMounted}
			outlineContextTitle="アウトライン"
			visibleRows={rows}
			vocabulary={DEFAULT_UI_VOCABULARY}
			loading={firstLoading}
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
		align-items: center;
		justify-content: flex-end;
		gap: 12px;
	}
	.toolbar span,
	.recovery span {
		color: var(--muted);
		font-size: 12px;
	}
	.failure {
		margin: 12px 0;
		padding: 10px 14px;
		border: 1px solid var(--theme-error-border, var(--red));
		border-radius: 6px;
		color: var(--theme-error-text, var(--text));
		background: var(--theme-error-bg, var(--surface-raised));
	}
	.failure p {
		margin: 0;
	}
	.recovery {
		display: flex;
		align-items: center;
		gap: 12px;
		margin: 12px 0;
	}
	.empty {
		color: var(--muted);
	}
</style>
