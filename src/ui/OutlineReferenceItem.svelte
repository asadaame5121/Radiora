<script lang="ts">
	import type { OutlineRowSource } from "./outline_row_source.ts";

	/** Content of a v3 reference item: its state, own heading and the target's body, read-only. */
	let {
		itemId,
		reference,
		body,
		onOpenTarget,
	}: {
		itemId: string;
		reference: NonNullable<OutlineRowSource["reference"]>;
		/** The target's saved body; empty unless the target is live. */
		body: string;
		onOpenTarget?: (itemId: string) => void;
	} = $props();

	const STATE_LABEL = {
		live: "参照",
		trashed: "参照先はゴミ箱内",
		missing: "参照先が見つかりません",
	} as const;
	const live = $derived(reference.state === "live");
</script>

<p class="reference" data-reference-state={reference.state}>
	<span>{STATE_LABEL[reference.state]}</span>
	{#if reference.heading}<strong>{reference.heading}</strong>{/if}
	{#if live && onOpenTarget}
		<button type="button" onclick={() => onOpenTarget(itemId)}>代表へ移動</button>
	{/if}
</p>
{#if live}
	{#if body.trim()}
		<p class="body">{body}</p>
	{:else}
		<p class="body untitled">無題</p>
	{/if}
{/if}

<style>
	p {
		margin: 0;
	}
	.reference {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 6px;
		padding-top: 4px;
		color: var(--muted);
		font-size: 11px;
	}
	.reference strong {
		color: var(--text);
	}
	.reference[data-reference-state="trashed"] span {
		color: var(--amber);
	}
	.reference[data-reference-state="missing"] span {
		color: var(--red);
	}
	.reference button {
		border: 0;
		padding: 0;
		color: var(--text);
		background: transparent;
		font-size: inherit;
		text-decoration: underline;
		cursor: pointer;
	}
	.reference button:hover {
		text-decoration-thickness: 2px;
	}
	.reference button:focus-visible {
		outline: 1px solid var(--cyan);
		border-radius: 4px;
	}
	.body {
		padding: 2px 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.untitled {
		color: var(--muted);
	}
</style>
