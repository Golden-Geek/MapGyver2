<script lang="ts">
	import {
		FileExplorerPanel,
		type FileExplorerEntry,
		type PanelProps,
		type PanelState
	} from 'golden_ui';
	import AddToMediasButton from './AddToMediasButton.svelte';
	import ExplorerFilePreview from './ExplorerFilePreview.svelte';
	import ThumbnailSizeSlider from './ThumbnailSizeSlider.svelte';
	import { useThumbnailSize } from './thumbnail-size.svelte';

	const props: PanelProps = $props();
	const setting = useThumbnailSize();
	let explorer: ReturnType<typeof FileExplorerPanel> | undefined;
	export const setPanelState = (state: PanelState) => explorer?.setPanelState(state);
	const mediaFile =
		/\.(png|jpe?g|webp|html?|glsl|frag|fs|isf|shadertoy\.json|mp4|mov|mkv|m4v|webm|avi|mpe?g|ts|m2ts|wmv)$/i;
</script>

{#snippet thumbnailControls()}
	<ThumbnailSizeSlider />
{/snippet}

{#snippet entryActions(entry: FileExplorerEntry)}
	{#if !entry.directory && mediaFile.test(entry.name)}
		<div class="mapgyver-explorer-add-action">
			<AddToMediasButton name={entry.name} source={{ path: entry.path }} />
		</div>
	{/if}
{/snippet}

{#snippet thumbnailOverlay(entry: FileExplorerEntry, root: string)}
	{#if !entry.directory}
		<ExplorerFilePreview name={entry.name} path={entry.path} {root} />
	{/if}
{/snippet}

<FileExplorerPanel
	bind:this={explorer}
	{...props}
	thumbnailSize={setting.size}
	{thumbnailControls}
	{entryActions}
	{thumbnailOverlay} />

<style>
	.mapgyver-explorer-add-action {
		display: flex;
		flex: none;
	}
	:global(.tree-entry:not(:hover) > .mapgyver-explorer-add-action:not(:has(:focus-visible))),
	:global(
		.tiles
			> li:not(:hover)
			> .tile-actions:has(> .mapgyver-explorer-add-action):not(:has(:focus-visible))
	) {
		opacity: 0;
		pointer-events: none;
	}
</style>
