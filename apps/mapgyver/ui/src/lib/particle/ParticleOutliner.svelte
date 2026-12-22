<script lang="ts">
	import {
		ManagerListPanel,
		OutlinerItem,
		NodeAddButton,
		type UiNodeDto,
		type WorkbenchSession
	} from 'golden_ui';
	import { createUserItemAndSelect } from 'golden_ui/store/ui-intents';
	import type { UiCreatableUserItem } from 'golden_ui';
	import type { SpatialObject } from './scene';
	import { forceIcon } from '../icons/particle';
	import emitterIcon from '../icons/nodes/particle-emitter.svg';
	import forceCategoryIcon from '../icons/nodes/particle-force.svg';
	import lightIcon from '../icons/nodes/particle-light.svg';
	import lightGroupIcon from '../icons/nodes/particle-light-group.svg';
	import GizmoVisibilityButton, { setGizmoRowVisibility } from './GizmoVisibilityButton.svelte';
	import {
		children,
		emitterGroupType,
		fieldForceType,
		forceGroupType,
		lightGroupType,
		particleFolderType,
		particleLightType
	} from './scene';

	let {
		session,
		media,
		scene,
		menus = [],
		behavior = null,
		objects,
		external = false,
		linkedObject,
		gizmoNodes,
		hiddenGizmos,
		overriddenGizmos,
		filters = $bindable()
	}: {
		session: WorkbenchSession;
		media: UiNodeDto;
		scene: UiNodeDto;
		external?: boolean;
		linkedObject?: number;
		menus?: { parent: number; item: UiCreatableUserItem }[];
		behavior?: UiNodeDto | null;
		objects: SpatialObject[];
		gizmoNodes: ReadonlySet<string>;
		hiddenGizmos: Set<string>;
		overriddenGizmos: ReadonlySet<string>;
		filters: { forces: boolean; emitters: boolean; onlySelected: boolean };
	} = $props();
	// Keep package settings in the Inspector. Only objects with spatial
	// bindings participate in the outliner, selection and gizmo filters.
	let query = $state('');
	const fixedObjects = $derived(external ? objects : []);
	const matching = $derived(
		fixedObjects.filter((o) => o.node.meta.label.toLowerCase().includes(query.trim().toLowerCase()))
	);
	const isTreeNode = (node: UiNodeDto | null): node is UiNodeDto =>
		!!node && node.node_type.startsWith('mapgyver.particle.');
	const isGroup = (node: UiNodeDto) =>
		[emitterGroupType, forceGroupType, lightGroupType].includes(node.node_type);
	const isFolder = (node: UiNodeDto) => node.node_type === particleFolderType;
	const canAddChildren = (node: UiNodeDto) => isFolder(node) || isGroup(node);
	const addTarget = $derived.by(() => {
		if (external) return scene;
		let id = session.selectedNodeId;
		let target: UiNodeDto | null = null;
		while (id != null && id !== scene.node_id) {
			const node = session.getNodeData(id);
			if (node && canAddChildren(node)) target ??= node;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return id === scene.node_id ? (target ?? scene) : scene;
	});
	const menuItems = $derived(
		menus.map(({ item, parent }) => ({
			...item,
			item_kind: String(parent),
			icon: forceCategoryIcon
		}))
	);
	const createModifier = async (choice: UiCreatableUserItem) => {
		const entry = menus.find(({ parent }) => String(parent) === choice.item_kind);
		if (entry) await createUserItemAndSelect(entry.parent, entry.item);
	};
	const blocked = $derived(
		session.status !== 'connected' || session.loading.visible || session.hasActiveEditSession
	);
	const items = $derived(
		addTarget.creatable_user_items?.map((item) =>
			item.node_type === fieldForceType
				? { ...item, icon: forceIcon(item.item_kind) }
				: item.node_type === particleLightType
					? { ...item, icon: lightIcon }
					: item.node_type === lightGroupType
						? { ...item, icon: lightGroupIcon }
						: item
		)
	);
	const slotWarnings = $derived(
		scene.meta.presentation?.warnings?.filter(
			(warning) => warning.id === 'particle-force-slots' || warning.id === 'particle-light-slots'
		) ?? []
	);
	let outliner: HTMLElement = $state()!;
	function selectMediaFromBackground(event: PointerEvent) {
		if (event.button !== 0 && event.button !== 2) return;
		const target = event.target;
		if (!(target instanceof Element) || !target.closest('[role="tree"]')) return;
		if (target.closest('[role="treeitem"]')) return;
		// Keep the scene as the tree root, but replace Golden's default background selection.
		event.stopPropagation();
		session.selectNode(media.node_id, 'REPLACE');
	}
	let paint: { pointerId: number; shown: boolean } | null = null;
	function setShown(uuid: string, shown: boolean) {
		if (overriddenGizmos.has(uuid)) return;
		if (shown) hiddenGizmos.delete(uuid);
		else hiddenGizmos.add(uuid);
	}
	function beginPaint(event: PointerEvent, uuid: string) {
		event.stopPropagation();
		if (event.button !== 0 || !event.isPrimary || paint || overriddenGizmos.has(uuid)) return;
		event.preventDefault();
		// Capture on the stable panel rather than a row, which can be recycled while scrolling.
		outliner.setPointerCapture(event.pointerId);
		paint = { pointerId: event.pointerId, shown: hiddenGizmos.has(uuid) };
		setShown(uuid, paint.shown);
	}
	function paintAtPointer(event: PointerEvent) {
		if (paint?.pointerId !== event.pointerId) return;
		const button = outliner.ownerDocument
			.elementFromPoint(event.clientX, event.clientY)
			?.closest<HTMLButtonElement>('[data-particle-gizmo-visibility]');
		if (button && outliner.contains(button))
			setShown(button.dataset.particleGizmoVisibility!, paint.shown);
	}
	function clearPaint(pointerId = paint?.pointerId) {
		if (paint === null || paint.pointerId !== pointerId) return;
		paint = null;
		if (outliner.hasPointerCapture(pointerId)) outliner.releasePointerCapture(pointerId);
	}
	setGizmoRowVisibility({
		behavior: (node) =>
			behavior && fixedObjects.some((o) => o.node.node_id === node.node_id && o.kind === 'spatial')
				? () => {
						if (behavior) session.selectNode(behavior.node_id, 'REPLACE');
					}
				: null,
		hasControl: (node) => isFolder(node) || gizmoNodes.has(node.uuid),
		isInactive: (node) => {
			const status = children(session, node).find((child) =>
				(external ? ['active'] : ['force_active', 'light_active']).includes(child.decl_id)
			);
			const value = status?.data.kind === 'parameter' ? status.data.param.value : undefined;
			return (
				value?.kind === 'bool' && !value.value && session.isNodeEnabledInHierarchy(node.node_id)
			);
		},
		isShown: (uuid) => !hiddenGizmos.has(uuid),
		isOverridden: (uuid) => overriddenGizmos.has(uuid),
		toggle: (uuid) => setShown(uuid, hiddenGizmos.has(uuid)),
		beginPaint
	});

	const categories = $derived([
		{ id: 'forces', label: external ? 'Modifier gizmos' : 'Force gizmos', icon: forceCategoryIcon },
		{ id: 'emitters', label: external ? 'Object gizmos' : 'Emitter gizmos', icon: emitterIcon }
	] as const);
</script>

<svelte:window onblur={() => clearPaint()} />

<aside
	class="outliner"
	aria-label={external ? 'Scene outliner' : 'Particle outliner'}
	style:reading-flow="grid-rows"
	bind:this={outliner}
	onpointerdowncapture={selectMediaFromBackground}
	onpointermove={(event) => {
		if (event.buttons & 1) paintAtPointer(event);
		else clearPaint(event.pointerId);
	}}
	onpointerup={(event) => {
		paintAtPointer(event);
		clearPaint(event.pointerId);
	}}
	onpointercancel={(event) => clearPaint(event.pointerId)}
	onlostpointercapture={(event) => clearPaint(event.pointerId)}>
	<div class="gizmo-filters" role="group" aria-label="Gizmo visibility">
		{#each categories as { id, label, icon } (id)}
			<button
				type="button"
				aria-label={label}
				aria-pressed={filters[id]}
				title={`${filters[id] ? 'Hide' : 'Show'} all ${label.toLowerCase()}`}
				onclick={() => (filters = { ...filters, [id]: !filters[id] })}>
				<img src={icon} alt="" draggable="false" />
			</button>
		{/each}
		<button
			type="button"
			aria-label="Show only selected gizmos"
			aria-pressed={filters.onlySelected}
			title="Show only selected gizmos"
			onclick={() => (filters = { ...filters, onlySelected: !filters.onlySelected })}>
			<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor">
				<path
					d="M1 1h4v1.5H2.5V5H1zm10 0h4v4h-1.5V2.5H11zM1 11h1.5v2.5H5V15H1zm12.5 0H15v4h-4v-1.5h2.5zM8 5c2.8 0 4.8 3 4.8 3S10.8 11 8 11s-4.8-3-4.8-3S5.2 5 8 5zm0 1.5A1.5 1.5 0 1 0 8 9.5a1.5 1.5 0 0 0 0-3z" />
			</svg>
		</button>
	</div>
	{#if slotWarnings.length}
		<div class="slot-warning">
			{#each slotWarnings as warning (warning.id)}
				<p role="status" title={warning.detail ?? undefined}>{warning.message}</p>
			{/each}
		</div>
	{/if}
	{#if external}
		<div class="scene-search">
			<input
				class="manager-list-search"
				type="search"
				placeholder="Search scene..."
				aria-label="Search scene"
				bind:value={query} />
			{#if menus.length}
				<div title="Add modifier">
					<NodeAddButton
						node={scene}
						items={menuItems}
						disabled={blocked || objects.filter((o) => o.kind === 'field').length >= 16}
						onCreateItem={createModifier} />
				</div>
			{/if}
		</div>
		<div class="fixed-objects" role="tree" aria-label="Scene objects">
			{#each matching as { node, kind } (node.uuid)}
				<div
					role="treeitem"
					aria-selected={linkedObject === node.node_id ||
						session.selectedNodesIds.includes(node.node_id)}
					class:linked={linkedObject === node.node_id &&
						!session.selectedNodesIds.includes(node.node_id)}
					data-tree-node-id={node.node_id}
					data-scene-kind={kind}>
					<OutlinerItem
						{node}
						mode="tree"
						siblingNodeIds={fixedObjects.map((o) => o.node.node_id)}
						projectedVisible={true}
						renderNodeChildren={false}
						canRenderNodeChildren={() => false}
						rowSupplementComponent={GizmoVisibilityButton} />
				</div>
			{/each}
		</div>
	{:else}
		<ManagerListPanel
			bind:query
			managerNode={scene}
			addTargetNode={addTarget}
			addItems={items}
			searchPlaceholder="Search scene…"
			addButtonTitle={isGroup(addTarget) ? 'Add to this group' : 'Add a particle scene object'}
			createDisabled={blocked}
			{isTreeNode}
			rowSupplementComponent={GizmoVisibilityButton}
			canRenderNodeChildren={(node) => isGroup(node) || isFolder(node)}
			canCreateNodeChildren={canAddChildren}
			nodeDraggable={(node) => node.meta.user_permissions.can_remove_and_duplicate} />
	{/if}
</aside>

<style>
	.outliner {
		display: grid;
		grid-template-areas: 'search' 'filters' 'warning' 'items';
		grid-template-rows: auto auto auto minmax(0, 1fr);
		grid-template-columns: minmax(0, 1fr);
		gap: 0.3rem;
		width: clamp(10rem, 24%, 16rem);
		flex: none;
		min-height: 0;
		padding: 0.3rem;
		background: var(--gc-color-panel);
		border-right: 1px solid #8da6c326;
	}
	.outliner:not(:has(.slot-warning)) {
		grid-template-areas: 'search' 'filters' 'items';
		grid-template-rows: auto auto minmax(0, 1fr);
	}
	.scene-search {
		grid-area: search;
		display: flex;
		align-items: center;
		gap: 0.35rem;
	}
	.scene-search input {
		flex: 1;
		padding: 0.25rem;
		box-sizing: border-box;
	}
	.fixed-objects {
		grid-area: items;
		min-width: 0;
		min-height: 0;
		overflow: auto;
	}
	.fixed-objects > div {
		padding: 0.18rem 0;
	}
	.fixed-objects .linked {
		border-radius: 0.35rem;
		background: color-mix(in srgb, var(--gc-color-selection) 18%, transparent);
		box-shadow: inset 2px 0 var(--gc-color-selection);
	}
	.fixed-objects [data-scene-kind='camera'] :global(.outliner-item-icon) {
		content: url('../icons/nodes/particle-camera.svg');
	}
	.fixed-objects [data-scene-kind='spatial'] :global(.outliner-item-icon) {
		content: url('../icons/nodes/particle.svg');
	}
	.fixed-objects [data-scene-kind='field'] :global(.outliner-item-icon) {
		content: url('../icons/nodes/particle-force.svg');
	}

	.slot-warning {
		grid-area: warning;
	}
	.slot-warning p {
		margin: 0;
		padding: 0.25rem;
		font-size: 0.75rem;
	}
	.gizmo-filters {
		grid-area: filters;
		display: flex;
		gap: 0.25rem;
	}
	.gizmo-filters button {
		display: grid;
		place-items: center;
		width: 1.65rem;
		height: 1.6rem;
		padding: 0;
		border: 1px solid transparent;
		border-radius: 0.3rem;
		background: transparent;
		color: var(--gc-color-text);
		cursor: pointer;
	}
	.gizmo-filters button[aria-pressed='true'] {
		border-color: color-mix(in srgb, var(--gc-color-selection) 56%, transparent);
		background: color-mix(in srgb, var(--gc-color-selection) 18%, transparent);
	}
	.gizmo-filters button[aria-pressed='false'] > * {
		opacity: 0.55;
	}
	.gizmo-filters button:hover {
		background: color-mix(in srgb, var(--gc-color-text) 12%, transparent);
	}
	.gizmo-filters button:hover > * {
		opacity: 1;
	}
	.gizmo-filters img,
	.gizmo-filters svg {
		width: 1rem;
		height: 1rem;
	}
	/* Keep Golden's search, add menu and tree while placing our controls between them. */
	.outliner :global(.manager-list-panel) {
		display: contents;
	}
	.outliner :global(.manager-list-header) {
		grid-area: search;
	}
	.outliner :global(.manager-list-content) {
		grid-area: items;
	}
	.outliner :global(.manager-list-search) {
		min-width: 0;
	}
</style>
