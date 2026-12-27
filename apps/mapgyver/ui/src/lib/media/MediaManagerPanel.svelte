<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import {
		appState,
		FileDropFeedback,
		IconButton,
		ManagerListPanel,
		readPanelPersistedState,
		writePanelPersistedState,
		type CustomDropDestination,
		type FileDropDestination,
		type PanelProps,
		type PanelState,
		type UiNodeDto
	} from 'golden_ui';
	import { workbenchSettingsNode } from 'golden_ui/store/session/runtime-settings';
	import { projectFileState } from 'golden_ui/store/project-files.svelte';
	import gridIcon from 'golden_ui/style/icons/grid.svg';
	import { isMediaSource, isMediaTreeNode, canRenderMediaTreeChildren } from './tree';
	import MediaTreeActions from './MediaTreeActions.svelte';
	import MediaGrid from './MediaGrid.svelte';
	import MediaHoverPreview from './MediaHoverPreview.svelte';
	import { MediaThumbnails } from './thumbnails.svelte';
	import { mediaThumbnailRevisions } from './thumbnail-revisions';
	import { invokeMediaEdit } from './operations';
	import { mediaManagerNode } from './add-menu';
	import { mediaFileDrop } from './file-drop';
	import { provideMediaActivity } from './activity.svelte';
	import { loadLibraryShader, matchesShaderDrag, readShaderDrop } from '../shader/library';
	import { usePreview } from '../preview/context.svelte';

	let props: PanelProps = $props();
	let area: HTMLElement | undefined = $state();
	let visible = $state(false);
	$effect(() => props.panelApi.observeVisibility((next) => (visible = next)));
	provideMediaActivity(() => visible);
	const preview = usePreview();
	const thumbnails = new MediaThumbnails();
	const visibleTiles = new SvelteSet<string>();
	const session = $derived(appState.session);
	const graph = $derived(session?.graph.state);
	const canPreview = $derived(
		visible &&
			session?.status === 'connected' &&
			!session.loading.visible &&
			!!session.client.browserPreview &&
			preview.thumbnailsEnabled()
	);
	const createDisabled = $derived(
		session?.status !== 'connected' || session.loading.visible || session.hasActiveEditSession
	);
	let query = $state('');
	type MediaManagerState = { grid?: boolean };
	const gridMode = (params: PanelState['params']) =>
		readPanelPersistedState<MediaManagerState>(params)?.grid === true;
	let grid = $state(untrack(() => gridMode(props.params)));
	export const setPanelState = (next: PanelState) => {
		grid = gridMode(next.params);
	};
	const manager = $derived(mediaManagerNode(session) ?? null);
	const autoThumbnailKey = 'mapgyver.auto-media-thumbnails';
	let automatic = $state(true);
	try {
		automatic = globalThis.localStorage?.getItem(autoThumbnailKey) !== 'false';
	} catch {
		// The mode can still be changed for the current workbench.
	}
	function toggleAutomatic() {
		automatic = !automatic;
		try {
			globalThis.localStorage?.setItem(autoThumbnailKey, String(automatic));
		} catch {
			// Keep the selected mode in memory.
		}
	}
	const ready = $derived(canPreview && !session?.hasActiveEditSession && !projectFileState.busy);
	const thumbnailRevisions = $derived.by(() => {
		// Observe committed edits and snapshot replacements. Playback and drag drafts don't
		// change the thumbnail inputs until the user commits an edit.
		void session?.currentHistoryStateId;
		void session?.snapshotGeneration;
		const managerId = manager?.node_id;
		return untrack(() => {
			if (managerId == null || !session) return new Map<string, string>();
			const currentGraph = session.graph.state;
			const root = currentGraph.nodesById.get(managerId);
			return root ? mediaThumbnailRevisions(currentGraph, root) : new Map<string, string>();
		});
	});
	let openFolderId = $state<number | null>(null);
	const gridFolder = $derived(
		openFolderId == null ? null : (graph?.nodesById.get(openFolderId) ?? null)
	);
	const selectedFolder = $derived.by(() => {
		const node =
			session?.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId);
		return node?.node_type === 'mapgyver.media.folder' ? node : null;
	});

	const mediaRow = (element: EventTarget | null) =>
		element instanceof Element
			? element.closest<HTMLElement>(
					grid ? '.media-grid-card[data-node-id]' : '.outliner-item-content[data-node-id]'
				)
			: null;

	const hoverDelay = $derived.by(() => {
		if (!session || !graph) return 500;
		const preferences = workbenchSettingsNode(session.graph, 'preferences');
		const interfaceId = preferences?.children.find(
			(id) => graph.nodesById.get(id)?.decl_id === 'interface'
		);
		const settings = interfaceId == null ? null : graph.nodesById.get(interfaceId);
		const delayId = settings?.children.find(
			(id) => graph.nodesById.get(id)?.decl_id === 'mapgyver_media_hover_delay_ms'
		);
		const parameter = delayId == null ? null : graph.nodesById.get(delayId)?.data;
		const value = parameter?.kind === 'parameter' ? parameter.param.value : null;
		return value?.kind === 'int' ? Math.max(0, value.value) : 500;
	});

	let hover = $state.raw<{ row: HTMLElement; node: UiNodeDto; x: number; y: number } | null>(null);
	let prefetch = $state<string | null>(null);
	let showHover = $state(false);
	const dismissHover = () => {
		hover = null;
		prefetch = null;
		showHover = false;
	};

	function pointerOver(event: PointerEvent) {
		if (!canPreview || event.pointerType === 'touch' || event.buttons) return;
		if (event.target instanceof Element && event.target.closest('.media-card-refresh')) {
			dismissHover();
			return;
		}
		const row = mediaRow(event.target);
		if (!row || row === hover?.row) return;
		dismissHover();
		const node = session?.getNodeData(Number(row.dataset.nodeId));
		if (node && isMediaSource(node)) hover = { row, node, x: event.clientX, y: event.clientY };
	}

	function pointerOut(event: PointerEvent) {
		if (hover && mediaRow(event.relatedTarget) !== hover.row) dismissHover();
	}

	$effect(() => {
		const item = hover;
		const delay = hoverDelay;
		if (!item) return;
		const warm = setTimeout(
			() => {
				if (item.row.isConnected) prefetch = item.node.uuid;
			},
			Math.min(120, delay)
		);
		const reveal = setTimeout(() => {
			if (item.row.isConnected) showHover = true;
		}, delay);
		return () => {
			clearTimeout(warm);
			clearTimeout(reveal);
		};
	});
	$effect(() => {
		session?.snapshotGeneration;
		openFolderId = null;
		dismissHover();
	});
	$effect(() => {
		const item = hover;
		if (!canPreview || (item && graph?.nodesById.get(item.node.node_id)?.uuid !== item.node.uuid))
			dismissHover();
	});
	$effect(() => {
		const current = session;
		const generation = current?.projectGeneration ?? null;
		const path = projectFileState.currentPath;
		const project = path && manager ? JSON.stringify([path, manager.uuid]) : null;
		const media =
			canPreview && !projectFileState.busy
				? [...(prefetch ? [prefetch] : []), ...(grid ? visibleTiles : [])]
				: [];
		const revisions = thumbnailRevisions;
		const enabled = ready;
		const auto = automatic;
		untrack(() => thumbnails.update(current, generation, project, revisions, media, enabled, auto));
	});
	onDestroy(() => thumbnails.destroy());

	function setFolder(node: UiNodeDto | null) {
		dismissHover();
		openFolderId = node?.node_id ?? null;
	}

	function canRenderChildren(node: UiNodeDto) {
		const session = appState.session;
		const parent = session?.graph.state.parentById.get(node.node_id);
		return canRenderMediaTreeChildren(
			node,
			(id) => session?.getNodeData(id),
			parent == null ? null : session?.getNodeData(parent)
		);
	}

	function fileDestination(element: Element): FileDropDestination | null {
		const session = appState.session;
		if (!area || !session) return null;
		const row = mediaRow(element);
		const node = row ? session.getNodeData(Number(row.dataset.nodeId)) : grid ? gridFolder : null;
		const folder = node?.node_type === 'mapgyver.media.folder';
		const replace = node?.node_type === 'mapgyver.media';
		if (row && !folder && !replace) return null;
		return mediaFileDrop(
			{
				bounds: row ?? area,
				label: replace
					? `Replace file in ${node.meta.label}`
					: folder
						? `Import into ${node.meta.label}`
						: 'Import Media',
				action: replace ? 'replace' : 'add'
			},
			async (path, session) => {
				await invokeMediaEdit(session, {
					kind: 'DropMediaFile',
					path,
					target: node?.uuid ?? null
				});
			}
		);
	}

	function shaderDestination(element: Element): CustomDropDestination | null {
		const session = appState.session;
		if (
			!area ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession
		)
			return null;
		const row = mediaRow(element);
		const folder = row ? session.getNodeData(Number(row.dataset.nodeId)) : grid ? gridFolder : null;
		if (row && folder?.node_type !== 'mapgyver.media.folder') return null;
		const generation = session.snapshotGeneration;
		return {
			bounds: row ?? area,
			label: folder ? `Import into ${folder.meta.label}` : 'Import Shader',
			action: 'add',
			async drop(event, signal) {
				const selection = readShaderDrop(event);
				if (!selection) return;
				const shader = await loadLibraryShader(selection);
				if (
					signal.aborted ||
					appState.session !== session ||
					session.snapshotGeneration !== generation ||
					session.status !== 'connected' ||
					session.loading.visible ||
					session.hasActiveEditSession
				)
					return;
				await invokeMediaEdit(session, {
					kind: 'ImportLibraryShader',
					shader,
					folder: folder?.uuid ?? null
				});
			}
		};
	}
	const shaderDrop = { matches: matchesShaderDrag, resolve: shaderDestination };
</script>

<svelte:window
	onblur={dismissHover}
	ondragstart={dismissHover}
	onkeydown={(event) => {
		if (event.key === 'Escape') dismissHover();
	}} />

<section
	class="manager"
	bind:this={area}
	aria-label={props.title ?? 'Medias'}
	data-panel-id={props.panelId}
	onpointerover={pointerOver}
	onpointerout={pointerOut}
	onpointerdown={dismissHover}
	onwheel={dismissHover}>
	<IconButton
		icon={gridIcon}
		label="Grid view"
		title={grid ? 'Switch to list view' : 'Switch to grid view'}
		class="media-grid-toggle"
		aria-pressed={grid}
		onclick={() => {
			dismissHover();
			grid = !grid;
			writePanelPersistedState(props.panelApi, { grid });
		}} />
	{#if grid}
		<MediaGrid
			{manager}
			folder={gridFolder}
			bind:query
			{createDisabled}
			images={thumbnails.images}
			queued={thumbnails.queued}
			{automatic}
			thumbnailControls={ready}
			hasMedia={thumbnailRevisions.size > 0}
			ontoggleautomatic={toggleAutomatic}
			onrefresh={(id) => thumbnails.refresh(id ? [id] : thumbnailRevisions.keys())}
			onfolder={setFolder}
			onvisibility={(id, shown) => (shown ? visibleTiles.add(id) : visibleTiles.delete(id))} />
	{:else}
		<ManagerListPanel
			managerNodeType="mapgyver.media.manager"
			addTargetNode={selectedFolder}
			searchPlaceholder="Search media…"
			emptyMessage="No media"
			addButtonTitle="Create media or folder"
			{createDisabled}
			bind:query
			isTreeNode={isMediaTreeNode}
			nodeSourceDraggable={isMediaSource}
			canRenderNodeChildren={canRenderChildren}
			canCreateNodeChildren={(node) => node.node_type === 'mapgyver.media.folder'}
			rowSupplementComponent={MediaTreeActions} />
	{/if}
	<FileDropFeedback {area} resolve={fileDestination} custom={shaderDrop} />
	{#if hover && showHover && canPreview && (automatic || thumbnails.images.get(hover.node.uuid))}
		<MediaHoverPreview
			label={graph?.nodesById.get(hover.node.node_id)?.meta.label ?? hover.node.meta.label}
			image={thumbnails.images.get(hover.node.uuid)}
			x={hover.x}
			y={hover.y} />
	{/if}
</section>

<style>
	.manager {
		position: relative;
		height: 100%;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.manager :global(.manager-list-panel) {
		flex: 1;
		min-height: 0;
	}
	.manager :global(.manager-list-header) {
		padding-inline-end: 2rem;
	}
	.manager :global(.media-grid-toggle) {
		position: absolute;
		inset: 0 0.1rem auto auto;
		z-index: 1;
	}
	.manager :global(.media-grid-toggle[aria-pressed='true']) {
		background: var(--gc-control-hover-background, #ffffff18);
		box-shadow: inset 0 -2px var(--gc-color-selection);
	}
</style>
