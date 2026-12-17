<script lang="ts">
	import type { Snippet } from 'svelte';
	import { VideoPreview, type OverlayPrimitive } from 'golden_video_ui';
	import { appState, type UiBrowserPreviewDependency } from 'golden_ui';
	import type { ChannelSnapshot } from './generated/ChannelSnapshot';
	import { usePreview } from '../preview/context.svelte';
	import { useViewSource } from '../preview/view-source.svelte';
	import PreviewMessage from '../preview/PreviewMessage.svelte';
	import type { PreviewSource } from '../preview/generated/PreviewSource';
	let {
		channel,
		fill = false,
		showTransparency = false,
		preview,
		label,
		ondependencies,
		overlays,
		overlayCapacity = 0,
		onpresentationchange,
		onextent,
		extent: explicitExtent,
		interaction
	}: {
		channel: Pick<ChannelSnapshot, 'label' | 'reference'>;
		fill?: boolean;
		showTransparency?: boolean;
		preview?: PreviewSource;
		label?: string;
		ondependencies?(dependencies: readonly UiBrowserPreviewDependency[]): void;
		overlays?: OverlayPrimitive[];
		overlayCapacity?: number;
		onpresentationchange?(nativeOverlays: boolean): void;
		onextent?(extent: { width: number; height: number }): void;
		extent?: { width: number; height: number };
		interaction?: Snippet;
	} = $props();
	const owner = usePreview();
	const identity = $derived<PreviewSource>(
		preview ?? {
			kind: showTransparency ? 'ChannelTransparency' : 'Channel',
			reference: channel.reference
		}
	);
	const view = useViewSource(() => identity);
	const status = $derived(view.status);
	const message = $derived(status?.error ?? status?.message);
	const extent = $derived(explicitExtent ?? view.extent);
	$effect(() => {
		if (extent) onextent?.(extent);
	});
</script>

<section aria-label="Channel preview" class:fill>
	<div
		class="surface"
		style:--preview-aspect={extent ? extent.width / extent.height : 16 / 9}
		style:aspect-ratio={extent ? `${extent.width} / ${extent.height}` : '16 / 9'}>
		<VideoPreview
			session={owner.session}
			source={view.wire}
			lifetime={appState.session?.projectGeneration ?? 0}
			onextent={view.onextent}
			{ondependencies}
			overlays={status?.error ? [] : overlays}
			{overlayCapacity}
			nativeBackdrop={overlayCapacity > 0}
			{onpresentationchange}
			label={`Preview of ${label ?? channel.label}`}>
			{#if message}<PreviewMessage {message} warning={!!status?.error} />{/if}
		</VideoPreview>
		{@render interaction?.()}
	</div>
</section>

<style>
	.fill,
	.fill .surface {
		height: 100%;
		min-height: 0;
	}
	.fill {
		container-type: size;
		display: grid;
		place-items: center;
	}
	.fill .surface {
		width: min(100cqw, calc(100cqh * var(--preview-aspect)));
		height: min(100cqh, calc(100cqw / var(--preview-aspect)));
	}
	.surface {
		position: relative;
		width: min(100%, calc(10rem * var(--preview-aspect)));
		margin: auto;
		background: transparent;
	}
</style>
