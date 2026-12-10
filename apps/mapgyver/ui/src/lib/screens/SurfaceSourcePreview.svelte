<script lang="ts">
	import { VideoPreview, type OverlayPrimitive } from 'golden_video_ui';
	import { appState, IconButton, Viewport2D, pointBounds } from 'golden_ui';
	import { hasNativePresentation } from 'golden_ui/host/desktop';
	import type { Snippet } from 'svelte';
	import type { RelatedSurface } from './generated/RelatedSurface';
	import RelatedContours from './RelatedContours.svelte';
	import { cropCorners } from './gesture-presentation';
	import type { SurfaceSnapshot } from './generated/SurfaceSnapshot';
	import type { Point } from './generated/Point';
	import type { InnerWarpEdit } from './generated/InnerWarpEdit';
	import type { PreviewSource } from '../preview/generated/PreviewSource';
	import type { SurfaceHandle, SurfacePresentation } from './surface-gesture';
	import { usePreview } from '../preview/context.svelte';
	import { useViewSource } from '../preview/view-source.svelte';
	import PreviewMessage from '../preview/PreviewMessage.svelte';
	import CropHandles from './CropHandles.svelte';
	import SourceWarpPoints from './SourceWarpPoints.svelte';
	import AlignmentToggle from '../spatial/AlignmentToggle.svelte';
	import cropIcon from './icons/crop.svg';
	import pointsIcon from './icons/warp-points.svg';
	let {
		surface,
		preview,
		inputAvailable,
		selected,
		select,
		onselectionclear,
		presentation = null,
		disabled,
		start,
		move,
		finish,
		stop,
		editInner,
		actions,
		related = [],
		selectRelated = () => {}
	}: {
		surface: SurfaceSnapshot;
		preview: PreviewSource | null;
		inputAvailable: boolean;
		selected: boolean;
		select(): boolean;
		onselectionclear(): void;
		presentation?: SurfacePresentation | null;
		disabled: boolean;
		start(handle: SurfaceHandle): boolean;
		move(point: Point): void;
		finish(): void;
		stop(): void;
		editInner(edit: InnerWarpEdit): Promise<boolean>;
		actions?: Snippet;
		related?: RelatedSurface[];
		selectRelated?(uuid: string): void;
	} = $props();
	const owner = usePreview();
	let snapping = $state(false);
	let cropControls = $state<{ keydown(event: KeyboardEvent): void }>();
	let overlays = $state<OverlayPrimitive[]>([]);
	let pointOverlays = $state<OverlayPrimitive[]>([]);
	let relatedOverlays = $state<OverlayPrimitive[]>([]);
	let nativeFrame = $state(false);
	function presentationChanged(painted: boolean) {
		nativeFrame = painted;
	}
	function setOverlays(next: OverlayPrimitive[]) {
		overlays = next;
	}
	const identity = $derived(preview);
	const view = useViewSource(() => identity);
	const project = $derived(appState.session?.projectGeneration ?? 0);
	const source = $derived(view.wire);
	const status = $derived(view.status);
	const message = $derived(status?.error ?? status?.message);
	const extent = $derived(identity?.kind === 'Calibration' ? identity.extent : view.extent);
	let tool = $state<'crop' | 'points'>('crop');
	const editingPoints = $derived(tool === 'points' && surface.inner_warp?.mode === 'CustomPoints');
</script>

{#snippet controls()}
	<RelatedContours
		surfaces={related}
		selected={appState.session?.selectedNodeUuid ?? null}
		available={inputAvailable && !presentation}
		select={selectRelated}
		onoverlays={(next) => {
			relatedOverlays = next;
		}} />
	{#key `${project}:${surface.reference.surface}:${source}`}
		{#if editingPoints}
			<SourceWarpPoints
				{surface}
				{presentation}
				{inputAvailable}
				{disabled}
				{start}
				{move}
				{finish}
				{stop}
				edit={editInner}
				onoverlays={(next) => (pointOverlays = next)} />
		{:else}
			<CropHandles
				{snapping}
				{related}
				bind:this={cropControls}
				{surface}
				{selected}
				selectionAvailable={inputAvailable}
				{select}
				{presentation}
				onoverlays={setOverlays}
				crop={surface.definition.crop}
				{disabled}
				{start}
				{move}
				{finish}
				{stop} />
		{/if}
	{/key}
{/snippet}

<section aria-label="Surface Source preview">
	{#snippet toolbar()}
		{#if surface.inner_warp?.mode === 'CustomPoints'}
			<div class="source-tools" role="group" aria-label="Surface source controls">
				<IconButton
					class="source-tool"
					icon={cropIcon}
					label="Crop"
					title="Edit the source crop"
					aria-pressed={!editingPoints}
					disabled={disabled || !!presentation}
					onclick={() => (tool = 'crop')} />
				<IconButton
					class="source-tool"
					icon={pointsIcon}
					label="Custom Points"
					title="Edit custom warp points"
					aria-pressed={editingPoints}
					disabled={disabled || !!presentation}
					onclick={() => (tool = 'points')} />
			</div>
		{/if}
		{#if !editingPoints}
			<AlignmentToggle bind:enabled={snapping} disabled={!!presentation} />
		{/if}
		{@render actions?.()}
	{/snippet}
	<Viewport2D
		actions={toolbar}
		nativeFrame={identity !== null && nativeFrame}
		aspect={extent ? extent.width / extent.height : 16 / 9}
		identity={`${project}:${surface.reference.surface}`}
		selection={selected ? pointBounds(cropCorners(surface, presentation)) : null}
		onselectionclear={() => {
			if (inputAvailable) onselectionclear();
		}}
		onkeydown={(event) => {
			if (!editingPoints) cropControls?.keydown(event);
		}}
		label="Surface source view"
		native={identity !== null && hasNativePresentation()}>
		{#if identity}
			<VideoPreview
				nativeInput={inputAvailable}
				nativeBackdrop
				lifetime={project}
				onpresentationchange={presentationChanged}
				overlayCapacity={132}
				session={owner.session}
				{source}
				onextent={view.onextent}
				browserFill
				overlays={message && !editingPoints
					? []
					: [...relatedOverlays, ...(editingPoints ? pointOverlays : overlays)]}
				label={`Full source for ${surface.label}`}>
				{#if message}<PreviewMessage {message} warning={!!status?.error} />{/if}
				{@render controls()}
			</VideoPreview>
		{:else}
			<div class="message">No source assigned. Choose a channel in Surface settings.</div>
			{@render controls()}
		{/if}
	</Viewport2D>
</section>

<style>
	.source-tools {
		display: inline-flex;
		align-items: center;
		gap: 0.1rem;
		padding-inline-end: 0.25rem;
		border-inline-end: 1px solid var(--gc-border-color, #ffffff24);
	}
	.source-tools :global(.source-tool[aria-pressed='true']) {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	section {
		height: 100%;
		min-height: 0;
	}
	.message {
		position: absolute;
		inset: 0;
		display: grid;
		place-content: center;
		padding: 1em;
		background: #000;
		overflow-wrap: anywhere;
		pointer-events: none;
	}
</style>
