<script lang="ts">
	import type { DraftIssue } from "./block_body_edit_controller.svelte.ts";

	/** Drafts that are not saved until the user decides; also those whose row is gone. */
	let {
		issues,
		onOverwrite,
		onResubmit,
		onDiscard,
	}: {
		issues: readonly DraftIssue[];
		onOverwrite: (id: string) => void;
		onResubmit: (id: string) => void;
		onDiscard: (id: string) => void;
	} = $props();
</script>

{#each issues as issue (issue.id)}
	<section class="issue" role="alert" data-draft-issue={issue.kind}>
		<p>{issue.message}</p>
		<div class="texts">
			<div>
				<h2>自分の入力（未保存）</h2>
				<pre>{issue.text}</pre>
			</div>
			{#if issue.latest !== null}
				<div>
					<h2>最新の本文</h2>
					<pre>{issue.latest}</pre>
				</div>
			{/if}
		</div>
		<div class="actions">
			{#if issue.kind === "conflict"}
				<button
					type="button"
					disabled={issue.latest === null}
					onclick={() => onOverwrite(issue.id)}
				>
					自分の内容で上書き
				</button>
			{:else}
				<button type="button" onclick={() => onResubmit(issue.id)}>もう一度保存する</button>
			{/if}
			<button type="button" onclick={() => onDiscard(issue.id)}>自分の入力を破棄</button>
		</div>
	</section>
{/each}

<style>
	.issue {
		margin: 12px 0;
		padding: 10px 14px;
		border: 1px solid var(--amber);
		border-radius: 6px;
		background: var(--surface-raised);
	}
	.issue p {
		margin: 0;
	}
	.texts {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
		gap: 12px;
		margin: 10px 0;
	}
	h2 {
		margin: 0 0 4px;
		color: var(--muted);
		font-size: 11px;
		font-weight: normal;
	}
	pre {
		max-height: 160px;
		margin: 0;
		padding: 6px 8px;
		overflow: auto;
		border: 1px solid var(--border);
		border-radius: 4px;
		font-family: inherit;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		gap: 8px;
	}
</style>
