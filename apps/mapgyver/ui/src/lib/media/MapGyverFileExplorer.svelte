<script lang="ts">
	import {
		FileExplorerPanel,
		type FileExplorerEntry,
		type PanelProps,
		type PanelState
	} from 'golden_ui';
	import ExplorerFilePreview from './ExplorerFilePreview.svelte';
	import ThumbnailSizeSlider from './ThumbnailSizeSlider.svelte';
	import { useThumbnailSize } from './thumbnail-size.svelte';

	const props: PanelProps = $props();
	const setting = useThumbnailSize();
	let explorer: ReturnType<typeof FileExplorerPanel> | undefined;
	export const setPanelState = (state: PanelState) => explorer?.setPanelState(state);
</script>

{#snippet thumbnailControls()}
	<ThumbnailSizeSlider />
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
	{thumbnailOverlay} />
