<script lang="ts">
	import { untrack } from 'svelte';
	import {
		appState,
		IconButton,
		readPanelPersistedState,
		writePanelPersistedState,
		type PanelProps,
		type PanelState
	} from 'golden_ui';
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
	import fillIcon from './icons/fill.svg';
	import fitIcon from './icons/fit.svg';
	import relatedIcon from './icons/related.svg';
	import previousIcon from './icons/previous.svg';
	import nextIcon from './icons/next.svg';
	import magnetIcon from './icons/magnet.svg';
	import gridIcon from './icons/grid.svg';
	import cornersIcon from './icons/warp-corners.svg';
	import innerIcon from './icons/warp-inner.svg';
	import maskIcon from './icons/mask.svg';
	import { createScreenHandles } from './handle-reader.svelte';
	import { createRelatedSurfaces } from './related.svelte';
	import type { SurfaceFitMode } from './generated/SurfaceFitMode';
	import type { InnerWarpEdit } from './generated/InnerWarpEdit';
	import { createScreenEditor } from './editor.svelte';
	import { screenPanelState, type ScreenPanelState } from './panel-state';
	import ScreenPreview from './ScreenPreview.svelte';
	import SurfaceSourcePreview from './SurfaceSourcePreview.svelte';
	import SourceDropZone from '../media/SourceDropZone.svelte';
	import { useDocumentSelection } from '../selection.svelte';
	import { pickSurfaceSource } from '../media/source-hit';
	import { mediaAssetDrop } from '../media/file-drop';
	import { matchesShaderDrag } from '../shader/library';
	import { followPanelTitle } from '../panel-title.svelte';
	let {
		panelId,
		panelType,
		panelApi,
		title,
		params,
		panel,
		editor
	}: PanelProps & { panel: PanelState | null; editor: 'screen' | 'source' } = $props();
	let choice = $state(
		untrack(() =>
			screenPanelState(
				readPanelPersistedState<ScreenPanelState>(params),
				editor === 'screen' ? 'Screen' : 'Surface'
			)
		)
	);
	$effect(() => {
		if (panel) {
			const next = screenPanelState(
				readPanelPersistedState<ScreenPanelState>(panel.params),
				editor === 'screen' ? 'Screen' : 'Surface'
			);
			untrack(() => {
				if (
					choice.document !== next.document ||
					JSON.stringify(choice.target) !== JSON.stringify(next.target)
				)
					owner.gesture.stop();
				choice = next;
			});
		}
	});
	const owner = createScreenEditor(() => ({
		editor: editor === 'screen' ? 'Screen' : 'Surface',
		selected: appState.session?.selectedNodeUuid ?? null,
		document: choice.document,
		locked: choice.locked ? choice.target : null,
		retained: choice.target,
		surface: choice.surface
	}));
	const selection = useDocumentSelection();
	const { view, controller, gestureState, gesture } = owner;
	const screen = $derived(owner.screen),
		surface = $derived(owner.surface);
	const visibility = usePanelVisibility();
	let editorElement: HTMLElement;
	let warpFocused = $state(false);
	const focused = $derived(visibility.visible && warpFocused);
	// An editor may retain its target after the document selection moves elsewhere.
	const selectedWarpSurface = $derived(
		surface && surface.reference.surface === appState.session?.selectedNodeUuid
			? surface.reference.surface
			: null
	);
	$effect(() => {
		if (editor !== 'screen') return;
		function followInteraction(target: EventTarget | null) {
			const tab =
				target instanceof Element &&
				(target.closest('[data-content-panel-id]') ??
					target.closest('[role="tab"]')?.querySelector('[data-content-panel-id]'));
			warpFocused =
				(target instanceof Node && editorElement.contains(target)) ||
				(tab && tab.getAttribute('data-content-panel-id') === panelId) ||
				false;
		}
		const follow = (event: Event) => followInteraction(event.target);
		followInteraction(document.activeElement);
		// A pointer press on another panel's background may never move DOM focus.
		window.addEventListener('pointerdown', follow, true);
		window.addEventListener('focusin', follow, true);
		return () => {
			window.removeEventListener('pointerdown', follow, true);
			window.removeEventListener('focusin', follow, true);
		};
	});
	$effect(() => {
		if (!visibility.visible) warpFocused = false;
	});
	const allSurfacesGrid = $derived(controller.page?.all_surfaces_grid ?? null);
	let warpTool = $state<'corners' | 'inner'>('corners');
	const warp = $derived(surface?.inner_warp);
	const inner = $derived(warpTool === 'inner' && !!warp && warp.mode !== 'Off');
	const warpBusy = $derived(
		controller.busy || gestureState.active || !!appState.session?.hasActiveEditSession
	);
	const warpToolBusy = $derived(controller.unavailable || gestureState.active);
	const dragDisabled = $derived(
		controller.busy || (!!appState.session?.hasActiveEditSession && !gestureState.active)
	);
	async function editInner(edit: InnerWarpEdit) {
		if (!surface || warpBusy) return false;
		const result = await controller.edit({
			kind: 'EditInnerWarp',
			reference: surface.reference,
			edit
		});
		if (result?.kind !== 'SurfaceChanged') return false;
		controller.acceptSurface(result.snapshot);
		return true;
	}
	const inputAvailable = $derived(
		appState.session?.status === 'connected' && !appState.session.loading.visible
	);
	const cropTarget = $derived(
		surface ? `${appState.session?.projectGeneration}:${surface.reference.surface}` : null
	);
	let cropSelection = $state<string | null>(null);
	const cropSelected = $derived(
		cropSelection !== null &&
			cropSelection === cropTarget &&
			appState.session?.selectedNodeUuid === surface?.reference.surface
	);
	$effect(() => {
		if (!cropSelected) cropSelection = null;
	});
	const screenHandles = createScreenHandles(
		() =>
			editor === 'screen' && !inner && choice.snap && surface && controller.page
				? {
						document: controller.page.document,
						reference: surface.reference,
						include_candidates: true,
						cursor: null
					}
				: null,
		() => gestureState.active
	);
	let cursors = $state<(string | null)[]>([null]);
	const relatedKey = $derived(
		JSON.stringify([
			appState.session?.projectGeneration,
			appState.session?.currentHistoryStateId,
			controller.page?.document,
			surface?.reference,
			surface?.definition.source,
			surface?.definition.calibration,
			choice.related
		])
	);
	$effect(() => {
		void relatedKey;
		untrack(() => {
			cursors = [null];
		});
	});
	const related = createRelatedSurfaces(() =>
		editor === 'source' && choice.related && surface && controller.page
			? {
					document: controller.page.document,
					reference: surface.reference,
					cursor: cursors.at(-1) ?? null
				}
			: null
	);
	let canonical = $state('');
	$effect(() => {
		const source = related.page?.source;
		if (!related.page) return;
		const next = JSON.stringify(source);
		untrack(() => {
			if (canonical && canonical !== next) cursors = [null];
			canonical = next;
		});
	});
	function persist() {
		writePanelPersistedState(panelApi, { ...choice });
	}
	$effect(() => {
		const page = controller.page;
		if (!page?.screen || !page.target || !page.document_matches) return;
		const selected = page.selected_surface;
		if (
			choice.document === page.document &&
			JSON.stringify(choice.target) === JSON.stringify(page.target) &&
			choice.surface === selected
		)
			return;
		choice.document = page.document;
		choice.target = page.target;
		choice.surface = selected;
		untrack(persist);
	});
	$effect(() => {
		panelApi.setContentBinding({
			locked: choice.locked,
			canLock: !!screen && (editor === 'screen' || !!surface),
			toggle: () => {
				gesture.stop();
				choice.locked = !choice.locked;
				persist();
			}
		});
	});
	followPanelTitle(
		() => panelApi,
		() => (editor === 'screen' ? 'Screen Warping' : 'Surface Source'),
		() => (editor === 'screen' ? screen?.label : surface?.label)
	);
	function screenPoint(area: HTMLElement, event: DragEvent) {
		const controls = area.querySelector('svg[aria-label="Surface mapping controls"]');
		const rect = controls?.getBoundingClientRect();
		if (!rect || rect.width <= 0 || rect.height <= 0) return null;
		return {
			x: (event.clientX - rect.left) / rect.width,
			y: (event.clientY - rect.top) / rect.height
		};
	}
	function pickDropTarget(event: DragEvent) {
		const point = screenPoint(event.currentTarget as HTMLElement, event);
		return screen && point ? pickSurfaceSource(point, screen.surfaces) : null;
	}
	function assetDestination(area: HTMLDivElement, event: DragEvent) {
		if (!screen) return null;
		const sourceEditor = editor === 'source';
		const surfaceId = sourceEditor ? surface?.reference.surface : undefined;
		if (sourceEditor && !surfaceId) return null;
		// Surface Source always supplies an explicit target. Only Screen Warping hit-tests a point.
		const point = sourceEditor ? { x: 0, y: 0 } : screenPoint(area, event);
		if (!point) return null;
		const screenId = screen.id;
		const handle =
			!sourceEditor && event.target instanceof Element
				? event.target.closest('button[data-source-drop-object]')
				: null;
		const explicit = surfaceId ?? handle?.getAttribute('data-source-drop-object') ?? null;
		const target = explicit ?? pickSurfaceSource(point, screen.surfaces);
		const label = sourceEditor
			? surface?.label
			: screen.surfaces.find((surface) => surface.reference.surface === target)?.label;
		const bounds =
			target && !sourceEditor
				? (area.querySelector(`polygon[data-source-drop-object="${CSS.escape(target)}"]`) ??
					handle ??
					area)
				: area;
		const asset = matchesShaderDrag(event) ? 'shader' : 'file';
		return mediaAssetDrop(
			{
				bounds,
				label: target ? `Assign ${asset} to ${label ?? 'Surface'}` : `Add Surface from ${asset}`,
				action: target ? 'replace' : 'add'
			},
			async (input) => {
				if (screen?.id !== screenId || (sourceEditor && surface?.reference.surface !== surfaceId))
					return;
				const selectDropped = selection.capture();
				const destination = { screen: screenId, point, surface: explicit };
				const result = await controller.edit(
					'shader' in input
						? { kind: 'DropShader', ...destination, shader: input.shader }
						: { kind: 'DropMediaFile', ...destination, path: input.path }
				);
				if (result?.kind === 'SurfaceCreated') selectDropped(result.reference.surface);
				else if (result?.kind === 'SurfaceChanged')
					selectDropped(result.snapshot.reference.surface);
			}
		);
	}
	function selectSurface(uuid: string | null) {
		if (gestureState.active || !screen) return;
		selection.select(uuid ?? screen.id);
	}
	function fitSurface(mode: SurfaceFitMode) {
		if (!surface || gestureState.active) return;
		void controller.edit({ kind: 'FitSurface', reference: surface.reference, mode });
	}
	function toggleScreenGrid() {
		if (!screen || allSurfacesGrid === null || gestureState.active) return;
		void controller.edit({ kind: 'SetScreenGrid', screen: screen.id, enabled: !allSurfacesGrid });
	}
	function selectCrop() {
		if (gestureState.active || !surface || !selection.select(surface.reference.surface))
			return false;
		cropSelection = cropTarget;
		return true;
	}
	function clearCrop() {
		if (gestureState.active || !surface) return;
		cropSelection = null;
		selection.select(surface.reference.surface);
	}
</script>

<section
	bind:this={editorElement}
	class="workbench-editor"
	aria-label={panel?.title ?? title ?? (editor === 'screen' ? 'Screen Warping' : 'Surface Source')}
	data-panel-id={panelId}
	data-panel-type={panelType}
	data-screen-target={screen?.id ?? ''}
	data-surface-target={surface?.reference.surface ?? ''}
	data-content-locked={choice.locked}
	aria-busy={controller.busy ||
		gestureState.active ||
		(editor === 'screen' && choice.snap && screenHandles.loading)}>
	{#snippet actions()}
		{#if editor === 'screen'}
			<IconButton
				class="screen-masks-toggle"
				icon={maskIcon}
				label="Show masks"
				title="Show all yellow mask guides"
				aria-pressed={choice.showMasks}
				disabled={!screen || gestureState.active}
				onclick={() => {
					choice.showMasks = !choice.showMasks;
					persist();
				}} />
			{#if warp}
				<div class="warp-tools" role="group" aria-label="Warp handles">
					<IconButton
						class="warp-tool"
						icon={cornersIcon}
						label="Corners"
						title="Edit corner perspective"
						aria-pressed={!inner}
						disabled={warpToolBusy}
						onclick={() => (warpTool = 'corners')} />
					<IconButton
						class="warp-tool"
						icon={innerIcon}
						label="Inner"
						title={warp.mode === 'Off'
							? 'Choose a mode in the Surface Inspector'
							: 'Edit inner warp handles'}
						aria-pressed={inner}
						disabled={warpToolBusy || warp.mode === 'Off'}
						onclick={() => (warpTool = 'inner')} />
				</div>
			{/if}
			<IconButton
				class="screen-grid-toggle"
				icon={gridIcon}
				label="Grid test pattern"
				aria-pressed={allSurfacesGrid === true}
				title={allSurfacesGrid
					? 'Show source textures on all Surfaces'
					: 'Show Grid on all Surfaces'}
				disabled={allSurfacesGrid === null || warpBusy}
				onclick={toggleScreenGrid} />
			<IconButton
				class="screen-snap-toggle"
				icon={magnetIcon}
				label="Snap Surface handles"
				aria-pressed={choice.snap}
				title={screenHandles.error ||
					'Snap to other Surfaces in this Screen and link corners; existing links stay active when off'}
				disabled={!surface || gestureState.active || inner}
				onclick={() => {
					choice.snap = !choice.snap;
					persist();
				}} />
			<IconButton
				icon={fillIcon}
				label="Fill Screen"
				title="Stretch Surface to Screen bounds"
				disabled={warpBusy || !surface || inner}
				onclick={() => fitSurface('Fill')} />
			<IconButton
				icon={fitIcon}
				label="Fit to Screen"
				title="Center Surface with cropped-source aspect preserved"
				disabled={warpBusy || !surface || inner}
				onclick={() => fitSurface('Fit')} />
		{:else}
			<IconButton
				icon={relatedIcon}
				label="Show related Surfaces"
				aria-pressed={choice.related}
				title={related.error ||
					(surface && surface.definition.calibration !== 'Off'
						? 'Show all Surface crops over the test pattern'
						: 'Show Surfaces using the same source')}
				disabled={!surface || gestureState.active}
				onclick={() => {
					choice.related = !choice.related;
					persist();
				}} />
			{#if choice.related}
				<IconButton
					icon={previousIcon}
					label="Previous related Surfaces"
					disabled={cursors.length < 2 || related.loading}
					onclick={() => {
						cursors = cursors.slice(0, -1);
					}} />
				<IconButton
					icon={nextIcon}
					label="Next related Surfaces"
					disabled={!related.page?.next || related.loading}
					onclick={() => {
						if (related.page?.next) cursors = [...cursors, related.page.next];
					}} />
			{/if}
		{/if}
	{/snippet}
	<SourceDropZone
		class="editor-canvas"
		data-screen-drop-target={editor === 'screen' ? '' : undefined}
		data-surface-source-drop-target={editor === 'source' ? '' : undefined}
		addLabel="Add Surface"
		replaceOnly={editor === 'source' ? surface?.reference.surface : null}
		hitTest={editor === 'screen' ? pickDropTarget : undefined}
		{assetDestination}
		disabled={controller.busy ||
			gestureState.active ||
			!screen ||
			(editor === 'source' && !surface)}
		onsource={async (source, target, event) => {
			if (!screen) return;
			const selectDropped = selection.capture();
			const point =
				event.currentTarget instanceof HTMLElement ? screenPoint(event.currentTarget, event) : null;
			const explicit =
				event.target instanceof Element && event.target.closest('button[data-source-drop-object]');
			const result = await controller.edit(
				editor === 'screen' && !explicit && point
					? {
							kind: 'DropSourceAt',
							screen: screen.id,
							point,
							source
						}
					: { kind: 'DropSource', screen: screen.id, surface: target, source }
			);
			if (result?.kind === 'SurfaceCreated') selectDropped(result.reference.surface);
			else if (result?.kind === 'SurfaceChanged') selectDropped(result.snapshot.reference.surface);
		}}>
		{#if view.error || view.readError || gestureState.error}<p class="editor-error" role="alert">
				{view.error || view.readError || gestureState.error}
			</p>{/if}
		{#if editor === 'screen' && screen}
			<ScreenPreview
				{focused}
				{inner}
				showMasks={choice.showMasks}
				resetInner={(handle) => void editInner({ kind: 'ResetHandle', handle })}
				snapping={choice.snap && !inner}
				candidates={screenHandles.candidates}
				groups={controller.page?.linked_corners ?? []}
				unlink={(corner) => {
					if (surface)
						void controller.edit({
							kind: 'UnlinkScreenCorners',
							member: { reference: surface.reference, corner }
						});
				}}
				{inputAvailable}
				presentation={owner.presentation}
				acknowledgedWarp={owner.acknowledgedWarp}
				{actions}
				{screen}
				selected={selectedWarpSurface}
				disabled={dragDisabled}
				select={selectSurface}
				start={(reference, handle) => gesture.start(reference, handle)}
				pixelsActive={() => gesture.pixelsActive}
				gestureActive={gestureState.active}
				move={(point) => gesture.move(point)}
				finish={(link) => owner.finishWarp(link ?? null)}
				stop={() => gesture.stop()} />
		{:else if editor === 'source' && surface}
			<SurfaceSourcePreview
				{editInner}
				preview={controller.page?.source_preview ?? null}
				{actions}
				related={related.surfaces}
				selectRelated={(uuid) => {
					if (inputAvailable && !gestureState.active) selection.select(uuid);
				}}
				{inputAvailable}
				presentation={owner.presentation}
				{surface}
				selected={cropSelected}
				select={selectCrop}
				onselectionclear={clearCrop}
				disabled={dragDisabled}
				start={(handle) => gesture.start(surface.reference, handle)}
				move={(point) => gesture.move(point)}
				finish={() => gesture.finish()}
				stop={() => gesture.stop()} />
		{:else}<p class="editor-empty">
				{choice.locked
					? 'Locked target unavailable in this project.'
					: `Select ${editor === 'screen' ? 'a Screen' : 'a Surface'} in Screens.`}
			</p>{/if}
	</SourceDropZone>
</section>

<style>
	.warp-tools {
		display: inline-flex;
		align-items: center;
		gap: 0.1rem;
		padding-inline-end: 0.25rem;
		border-inline-end: 1px solid var(--gc-border-color, #ffffff24);
	}
	:global(.warp-tool[aria-pressed='true']),
	:global(.screen-grid-toggle[aria-pressed='true']) {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	:global(.screen-grid-toggle[aria-pressed='false'] img) {
		opacity: 0.6;
	}
	:global(.screen-snap-toggle[aria-pressed='false'] img) {
		filter: grayscale(1);
		opacity: 0.45;
	}
	:global(.screen-snap-toggle[aria-pressed='true'] img) {
		filter: none;
		opacity: 1;
	}
</style>
