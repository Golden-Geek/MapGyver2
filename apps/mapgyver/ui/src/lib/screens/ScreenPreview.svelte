<script lang="ts">
	import { onDestroy, type Snippet } from 'svelte';
	import { VideoPreview, MAX_VIEW_OVERLAYS, type OverlayPrimitive } from 'golden_video_ui';
	import { appState, Viewport2D, pointBounds } from 'golden_ui';
	import { hasNativePresentation } from 'golden_ui/host/desktop';
	import type { ScreenSnapshot } from './generated/ScreenSnapshot';
	import type { PreviewSource } from '../preview/generated/PreviewSource';
	import { usePreview } from '../preview/context.svelte';
	import { useViewSource } from '../preview/view-source.svelte';
	import PreviewMessage from '../preview/PreviewMessage.svelte';
	import SurfaceHandles from './SurfaceHandles.svelte';
	import MaskGuides from './MaskGuides.svelte';
	import type { SurfaceId } from './generated/SurfaceId';
	import type { SurfaceReference } from './generated/SurfaceReference';
	import type { Point } from './generated/Point';
	import type { InnerWarpHandle } from './generated/InnerWarpHandle';
	import { createSurfaceKeyboard, type KeyboardTarget } from './surface-keyboard';
	import type { SurfaceHandle, SurfacePresentation } from './surface-gesture';
	import { warpDraft, warpOutlines, type WarpVertices } from './gesture-presentation';
	import type { ScreenHandleCandidate } from './generated/ScreenHandleCandidate';
	import type { ScreenHandleGroup } from './generated/ScreenHandleGroup';
	import type { CornerLinkEdit } from './warp-edit-group';
	import { customNodeColor } from '../node-color.svelte';
	let {
		snapping = false,
		candidates = [],
		groups = [],
		unlink = () => {},
		inner = false,
		showMasks = false,
		focused,
		resetInner = () => {},
		screen,
		inputAvailable,
		presentation = null,
		acknowledgedWarp = null,
		selected,
		disabled,
		select,
		start,
		pixelsActive,
		gestureActive,
		move,
		finish,
		stop,
		actions
	}: {
		snapping?: boolean;
		candidates?: ScreenHandleCandidate[];
		groups?: ScreenHandleGroup[];
		unlink?(corner: number): void;
		inner?: boolean;
		showMasks?: boolean;
		focused: boolean;
		resetInner?(handle: InnerWarpHandle): void;
		screen: ScreenSnapshot;
		inputAvailable: boolean;
		presentation?: SurfacePresentation | null;
		acknowledgedWarp?: WarpVertices | null;
		selected: SurfaceId | null;
		disabled: boolean;
		select(id: SurfaceId | null): void;
		start(reference: SurfaceReference, handle: SurfaceHandle): boolean;
		pixelsActive(): boolean;
		gestureActive: boolean;
		move(point: Point): void;
		finish(link?: CornerLinkEdit | null): void;
		stop(): void;
		actions?: Snippet;
	} = $props();
	const owner = usePreview();
	const screenColor = $derived(customNodeColor(screen.id));
	let overlays = $state<OverlayPrimitive[]>([]);
	let maskOverlays = $state.raw<OverlayPrimitive[]>([]);
	const decorations = $derived.by(() => {
		if (!maskOverlays.length) return overlays;
		const surfaces = overlays.slice(
			Math.max(0, overlays.length + maskOverlays.length - MAX_VIEW_OVERLAYS)
		);
		const firstControl = surfaces.findIndex(({ hit }) => hit?.includes(':'));
		if (firstControl < 0) return [...surfaces, ...maskOverlays];
		// Native input searches from the last overlay down. Keep Surface handles over Mask bodies.
		return [...surfaces.slice(0, firstControl), ...maskOverlays, ...surfaces.slice(firstControl)];
	});
	let nativeFrame = $state(false);
	function presentationChanged(painted: boolean) {
		nativeFrame = painted;
	}
	function setOverlays(next: OverlayPrimitive[]) {
		overlays = next;
	}
	const documentIdentity = $derived(`${appState.session?.projectGeneration ?? 0}:${screen.id}`);
	let corner = $state<{ document: string; surface: SurfaceId; index: number } | null>(null);
	const keyboardTarget = $derived.by<KeyboardTarget | null>(() => {
		if (
			!focused ||
			inner ||
			!corner ||
			corner.document !== documentIdentity ||
			corner.surface !== selected
		)
			return null;
		const surface = screen.surfaces.find((surface) => surface.reference.surface === selected);
		const origin = surface?.definition.quad.corners[corner.index];
		return surface && origin
			? { document: documentIdentity, reference: surface.reference, corner: corner.index, origin }
			: null;
	});
	const keyboard = createSurfaceKeyboard({
		start: (target) =>
			!disabled &&
			start(target.reference, {
				kind: 'QuadCornerPixels',
				corner: target.corner,
				origin: target.origin
			}),
		move: (pixels) => move(pixels),
		finish: () => {
			if (pixelsActive()) finish();
		},
		stop: () => {
			if (pixelsActive()) stop();
		}
	});
	$effect(() =>
		keyboard.observe(
			inputAvailable ? keyboardTarget : null,
			pixelsActive(),
			!disabled && !gestureActive
		)
	);
	onDestroy(() => keyboard.cancel());
	$effect(() => {
		if (corner && (inner || corner.document !== documentIdentity || corner.surface !== selected))
			corner = null;
	});
	const identity = $derived<PreviewSource>({ kind: 'Screen', screen: screen.id });
	const view = useViewSource(() => identity);
	const status = $derived(view.status);
	const target = $derived(screen.definition.target);
	// Unassigned Screens use the same default canvas as the backend's pixel edits.
	const extent = $derived(
		target?.kind === 'Rectangle'
			? target.bounds.extent
			: target?.kind === 'Fullscreen'
				? view.extent
				: (target?.extent ?? { width: 1920, height: 1080 })
	);
	const selectedSurface = $derived(
		screen.surfaces.find((surface) => surface.reference.surface === selected)
	);
	const outlines = $derived(
		warpOutlines(screen, presentation ? warpDraft(presentation, extent) : acknowledgedWarp, groups)
	);
	const selection = $derived(
		focused && selectedSurface
			? pointBounds(
					selectedSurface.warp_guides?.outline.length
						? selectedSurface.warp_guides.outline
						: (outlines.get(selectedSurface.reference.surface) ??
								selectedSurface.definition.quad.corners)
				)
			: null
	);
</script>

<svelte:window onkeyup={(event) => keyboard.keyup(event.key)} onblur={() => keyboard.finish()} />

<section aria-label="Screen preview">
	<Viewport2D
		frameColor={screenColor ? `#${screenColor}` : undefined}
		{actions}
		{nativeFrame}
		aspect={extent ? extent.width / extent.height : 16 / 9}
		identity={documentIdentity}
		onselectionclear={() => {
			if (!focused || !inputAvailable || gestureActive) return;
			corner = null;
			select(null);
		}}
		onkeydown={(event) => {
			if (event.key === 'Escape' && focused && corner) {
				keyboard.cancel();
				corner = null;
				select(null);
				event.preventDefault();
			} else if (keyboard.keydown(event, inputAvailable ? keyboardTarget : null)) {
				event.preventDefault();
				event.stopPropagation();
			}
		}}
		onfocusout={() => keyboard.finish()}
		{selection}
		label="Screen view"
		native={hasNativePresentation()}>
		<VideoPreview
			nativeInput={inputAvailable}
			nativeBackdrop
			lifetime={documentIdentity}
			onpresentationchange={presentationChanged}
			overlayCapacity={MAX_VIEW_OVERLAYS}
			session={owner.session}
			source={view.wire}
			onextent={view.onextent}
			browserFill
			overlays={status?.error ? [] : decorations}
			label={`Preview of ${screen.label}`}>
			{#if !screen.definition.enabled}
				<PreviewMessage message="Screen disabled, enable it to show content" />
			{:else if status?.error}
				<div class="error" role="alert">{status.error}</div>
			{/if}
			{#key documentIdentity}
				<SurfaceHandles
					{snapping}
					{candidates}
					{groups}
					{unlink}
					{inner}
					{resetInner}
					unlinkDisabled={gestureActive}
					{outlines}
					{presentation}
					onoverlays={setOverlays}
					{screen}
					selected={focused ? selected : null}
					{disabled}
					selectionAvailable={inputAvailable}
					{select}
					{start}
					{move}
					{finish}
					{stop}
					selectedCorner={corner &&
					corner.document === documentIdentity &&
					corner.surface === selected
						? corner.index
						: null}
					pickCorner={(surface, index) => {
						select(surface);
						corner = { document: documentIdentity, surface, index };
					}} />
				<MaskGuides
					screen={screen.id}
					extent={extent ?? null}
					{showMasks}
					{inputAvailable}
					enabled={inputAvailable && !gestureActive}
					onoverlays={(next) => (maskOverlays = next)} />
			{/key}
		</VideoPreview>
	</Viewport2D>
</section>

<style>
	section {
		height: 100%;
		min-height: 0;
	}
	.error {
		position: absolute;
		inset: 0;
		display: grid;
		place-content: center;
		padding: 1em;
		background: #000;
		overflow-wrap: anywhere;
	}
</style>
