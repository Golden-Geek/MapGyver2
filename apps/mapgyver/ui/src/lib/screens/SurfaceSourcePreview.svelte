<script lang="ts">
	import { MAX_VIEW_OVERLAYS, VideoPreview, type OverlayPrimitive } from 'golden_video_ui';
	import {
		appState,
		IconButton,
		Viewport2D,
		pointBounds,
		type UiCreatableUserItem
	} from 'golden_ui';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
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
	import MaskGuides from './MaskGuides.svelte';
	import { expandMaskItem, maskItemShape, maskType } from './mask-creation';
	import { invokeScreenEdit } from './operations';
	import { useDocumentSelection } from '../selection.svelte';
	import { overlayRem, quadOverlay } from '../preview/overlays';
	import AlignmentToggle from '../spatial/AlignmentToggle.svelte';
	import cropIcon from './icons/crop.svg';
	import pointsIcon from './icons/warp-points.svg';
	import maskIcon from './icons/mask.svg';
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
	const selection = useDocumentSelection();
	const componentId = $props.id();
	const dimId = `${componentId}-source-dim`;
	let snapping = $state(false);
	let cropControls = $state<{ keydown(event: KeyboardEvent): void }>();
	let overlays = $state<OverlayPrimitive[]>([]);
	let pointOverlays = $state<OverlayPrimitive[]>([]);
	let relatedOverlays = $state<OverlayPrimitive[]>([]);
	let maskOverlays = $state<OverlayPrimitive[]>([]);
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
	const session = $derived(appState.session);
	const graph = $derived(session?.graph.state);
	const surfaceNode = $derived(graph?.nodesById.getByUuid(surface.reference.surface));
	const maskItems = $derived(
		(surfaceNode?.creatable_user_items ?? [])
			.filter((item) => item.node_type === maskType)
			.flatMap(expandMaskItem)
	);
	const maskSelected = $derived.by(() => {
		let node = session?.selectedNodeUuid
			? graph?.nodesById.getByUuid(session.selectedNodeUuid)
			: undefined;
		while (node && graph) {
			const parent = graph.parentById.get(node.node_id);
			if (node.node_type === maskType) return parent === surfaceNode?.node_id;
			node = parent === undefined ? undefined : graph.nodesById.get(parent);
		}
		return false;
	});
	let tool = $state<'crop' | 'points' | 'masks'>('crop');
	let createError = $state('');
	const editingMasks = $derived(tool === 'masks' || maskSelected);
	const editingPoints = $derived(tool === 'points' && surface.inner_warp?.mode === 'CustomPoints');
	const currentCrop = $derived(cropCorners(surface, presentation));
	const outlinePoints = $derived(currentCrop.map(({ x, y }) => `${x},${y}`).join(' '));
	const shownCrops = $derived([
		currentCrop,
		...related.map(({ surface }) => cropCorners(surface, null))
	]);
	const cropBounds = $derived(shownCrops.map(pointBounds));
	const primaryOutline = $derived.by(() => {
		const rem = overlayRem();
		const rim = quadOverlay(currentCrop, rem, { selected });
		return [
			{ ...rim, fill: [0, 0, 0, 0], stroke: [0.03, 0.04, 0.06, 0.95], width: 0.28 * rem },
			{ ...rim, fill: [0, 0, 0, 0], stroke: [0.88, 0.92, 0.99, 1], width: 0.13 * rem }
		] satisfies OverlayPrimitive[];
	});
	const decorations = $derived.by(() => {
		const controls = editingMasks ? maskOverlays : editingPoints ? pointOverlays : overlays;
		return [
			...relatedOverlays.slice(
				0,
				Math.max(0, MAX_VIEW_OVERLAYS - primaryOutline.length - controls.length)
			),
			...primaryOutline,
			...controls
		];
	});
	function changeTool(next: typeof tool) {
		if (next !== 'masks' && maskSelected) onselectionclear();
		tool = next;
	}
	async function createMask(item: UiCreatableUserItem) {
		const shape = maskItemShape(item);
		if (!shape || !session) return;
		const selectCreated = selection.capture();
		createError = '';
		try {
			const result = await invokeScreenEdit(session, {
				kind: 'AddSurfaceMask',
				reference: surface.reference,
				shape
			});
			if (result.kind === 'MaskCreated') selectCreated(result.mask);
		} catch (error) {
			createError = String(error);
		}
	}
</script>

{#snippet controls()}
	{#if identity}
		<svg class="source-dim" viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
			<mask id={dimId} maskContentUnits="userSpaceOnUse">
				<rect width="1" height="1" fill="white" />
				{#each cropBounds as crop}
					{#if crop}<rect {...crop} fill="black" />{/if}
				{/each}
			</mask>
			<rect width="1" height="1" fill="#000" opacity="0.22" mask={`url(#${dimId})`} />
		</svg>
	{/if}
	<RelatedContours
		surfaces={related}
		selected={appState.session?.selectedNodeUuid ?? null}
		available={inputAvailable && !presentation}
		select={selectRelated}
		onoverlays={(next) => {
			relatedOverlays = next;
		}} />
	<svg
		class="source-outline"
		data-native-overlay-control
		viewBox="0 0 1 1"
		preserveAspectRatio="none"
		aria-hidden="true">
		<polygon points={outlinePoints} class="outline-shadow" />
		<polygon points={outlinePoints} class="outline-edge" />
	</svg>
	{#key `${project}:${surface.reference.surface}:${source}`}
		{#if editingMasks}
			<MaskGuides
				owner={surface.reference.surface}
				extent={extent ?? null}
				showMasks
				{inputAvailable}
				enabled={inputAvailable && !presentation}
				onoverlays={(next) => (maskOverlays = next)} />
		{:else if editingPoints}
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
		<div class="source-tools" role="group" aria-label="Surface source controls">
			<IconButton
				class="source-tool"
				icon={cropIcon}
				label="Crop"
				title="Edit the source crop"
				aria-pressed={!editingMasks && !editingPoints}
				disabled={disabled || !!presentation}
				onclick={() => changeTool('crop')} />
			{#if surface.inner_warp?.mode === 'CustomPoints'}
				<IconButton
					class="source-tool"
					icon={pointsIcon}
					label="Custom Points"
					title="Edit custom warp points"
					aria-pressed={!editingMasks && editingPoints}
					disabled={disabled || !!presentation}
					onclick={() => changeTool('points')} />
			{/if}
			<IconButton
				class="source-tool"
				icon={maskIcon}
				label="Masks"
				title="Edit masks in the full source view"
				aria-pressed={editingMasks}
				disabled={disabled || !!presentation}
				onclick={() => (tool = 'masks')} />
			{#if editingMasks && surfaceNode}
				<NodeAddButton node={surfaceNode} items={maskItems} onCreateItem={createMask} {disabled} />
			{/if}
		</div>
		{#if !editingMasks && !editingPoints}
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
			if (!editingMasks && !editingPoints) cropControls?.keydown(event);
		}}
		label="Surface source view"
		native={identity !== null && hasNativePresentation()}>
		{#if identity}
			<VideoPreview
				nativeInput={inputAvailable}
				nativeBackdrop
				lifetime={project}
				onpresentationchange={presentationChanged}
				overlayCapacity={MAX_VIEW_OVERLAYS}
				session={owner.session}
				{source}
				onextent={view.onextent}
				browserFill
				overlays={decorations}
				label={`Full source for ${surface.label}`}>
				{#if message}<PreviewMessage {message} warning={!!status?.error} />{/if}
				{@render controls()}
			</VideoPreview>
		{:else}
			<div class="message">No source assigned. Choose a channel in Surface settings.</div>
			{@render controls()}
		{/if}
		{#if createError}<PreviewMessage message={createError} warning />{/if}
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
	.source-dim,
	.source-outline {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	.source-outline {
		overflow: visible;
	}
	.source-outline polygon {
		fill: none;
		vector-effect: non-scaling-stroke;
	}
	.outline-shadow {
		stroke: #080a0ff2;
		stroke-width: 0.28rem;
	}
	.outline-edge {
		stroke: #e0ebfc;
		stroke-width: 0.13rem;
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
