<script lang="ts">
	import {
		appState,
		beginNodeDrag,
		type UiNodeDto,
		type NodeInspectorChildFilter
	} from 'golden_ui';
	import type { Snippet } from 'svelte';
	import { particleOutputFaces, sequenceOutputRows, visibleChannel } from './hierarchy';

	let {
		node,
		level,
		includeChildren = true,
		maxChildLevel = null,
		defaultHeader,
		defaultContent,
		defaultChildren
	}: {
		node: UiNodeDto;
		level: number;
		includeChildren?: boolean;
		maxChildLevel?: number | null;
		defaultHeader?: Snippet;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
	} = $props();
	const exports = $derived([
		...sequenceOutputRows(node, appState.session),
		...particleOutputFaces(node, appState.session)
	]);
</script>

{@render defaultHeader?.()}
{#snippet content()}
	{@render defaultChildren?.(undefined, (child) => visibleChannel(child, appState.session))}
	{#if includeChildren && (maxChildLevel === null || level < maxChildLevel)}
		<div class="sequence-outputs">
			{#each exports as { row, output } (output.uuid)}
				<button
					type="button"
					draggable="true"
					ondragstart={(event) =>
						beginNodeDrag(
							event,
							{
								...output,
								meta: { ...output.meta, label: row.meta.label }
							},
							appState.session
						)}
					onclick={() => appState.session?.selectNode(output.node_id)}>
					{row.meta.label}
				</button>
			{/each}
		</div>
	{/if}
{/snippet}
{@render defaultContent?.(content)}

<style>
	.sequence-outputs {
		display: grid;
		gap: 0.25rem;
		padding: 0 0.3rem;
	}

	.sequence-outputs:empty {
		display: none;
	}

	button {
		text-align: left;
	}
</style>
