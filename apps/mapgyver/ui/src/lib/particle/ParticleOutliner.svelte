<script lang="ts">
	import {
		ManagerListPanel,
		OutlinerItem,
		NodeAddButton,
		type UiNodeDto,
		type WorkbenchSession
	} from 'golden_ui';
	import { authoredRowLabel, authoredRows } from '../media/authored-rows.ts';
	import { createUserItemAndSelect } from 'golden_ui/store/ui-intents';
	import type { UiCreatableUserItem } from 'golden_ui';
	import type { SpatialObject } from './scene';
	import { assemblyRows, type Assembly } from './attachment-graph';
	import AssemblyActions from './AssemblyActions.svelte';
	import type { SceneItems } from './spatial-bindings';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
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
		catalog,
		assembly,
		collection,
		refresh,
		animated,
		playing,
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
		catalog?: SceneItems;
		assembly?: Assembly;
		collection?: UiNodeDto;
		refresh?: () => Promise<void> | undefined;
		animated?: boolean;
		playing?: boolean;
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
	let organization = $state('attachments');
	const nativeHierarchy = $derived(assembly?.nodeHierarchy === true);
	const attached = $derived(!!assembly && (nativeHierarchy || organization === 'attachments'));
	const parentCollection = $derived(catalog?.parent ?? collection);
	const paths = $derived(
		new Map(
			parentCollection
				? authoredRows(parentCollection, (n) => children(session, n), nativeHierarchy).map(
						({ node, folders }) => [node.node_id, folders] as const
					)
				: []
		)
	);
	const isItem = (node: UiNodeDto) => paths.has(node.node_id);
	let openness = $state<Record<string, boolean>>({});
	function setOpen(id: number, open: boolean) {
		openness[id] = open;
	}
	function field(node: UiNodeDto, id?: string | null) {
		if (!id) return;
		const child = children(session, node).find(
			(c) => c.decl_id === id && c.data.kind === 'parameter'
		);
		return child?.data.kind === 'parameter' ? child.data.param.value : undefined;
	}
	function key(node: UiNodeDto) {
		const id = isItem(node) && field(node, catalog?.key);
		return id && id.kind === 'str' ? id.value.trim() : '';
	}
	function display(node: UiNodeDto) {
		return authoredRowLabel(node.meta.label, key(node));
	}
	const presets = $derived.by(() => {
		const base = catalog?.parent.creatable_user_items?.[0];
		return base && catalog
			? catalog.presets.map((p) => ({ ...base, item_kind: p.id, label: p.label }))
			: [];
	});
	let busy = $state(false);
	let message = $state('');
	const selected = $derived(assembly?.graph.find((row) => row.node === linkedObject));
	const assemblySelection = $derived(
		assembly?.graph.filter((row) => session.selectedNodesIds.includes(row.node)) ?? []
	);
	const canGroup = $derived(
		assemblySelection.length > 1 &&
			assemblySelection.length === session.selectedNodesIds.length &&
			assemblySelection.every(
				(row) =>
					!!row.fields &&
					(nativeHierarchy || row.fields.parent != null) &&
					row.parent === assemblySelection[0].parent
			)
	);
	const parentOptions = $derived.by(() => {
		if (!selected || !assembly) return [];
		const parents = new Map(assembly.graph.map((row) => [row.id, row.parent]));
		return objects.filter((object) => {
			if (!object.attachment) return false;
			for (let id: string | null | undefined = object.node.uuid; id; id = parents.get(id)) {
				if (id === selected.id) return false;
			}
			return true;
		});
	});
	let nextParent = $derived(selected?.parent ?? '');
	async function groupSelection() {
		if (!assembly || !canGroup || busy || playing || blocked) return;
		busy = true;
		message = '';
		try {
			const rig = (await session.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace: MEDIA_NAMESPACE,
				operation: 'editSpatialStructure',
				payload: {
					media: media.uuid,
					guard: assembly.guard,
					mode: 'group',
					rows: assemblySelection.map((row) => row.id)
				}
			})) as { row: string };
			await refresh?.();
			const node = session.graph.state.nodesById.getByUuid(rig.row);
			if (node) session.selectNode(node.node_id, 'REPLACE');
		} catch (e) {
			message = String(e);
		} finally {
			busy = false;
		}
	}
	async function reparent(mode: 'local' | 'world') {
		if (!assembly || !selected || busy || playing || blocked) return;
		busy = true;
		message = '';
		try {
			await session.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace: MEDIA_NAMESPACE,
				operation: 'editSpatialGraph',
				payload: {
					media: media.uuid,
					guard: assembly.guard,
					at: assembly.at,
					action: {
						kind: 'reparent',
						row: selected.id,
						parent: nextParent || null,
						mode,
						confirmPathChange: !!animated
					}
				}
			});
			await refresh?.();
		} catch (e) {
			message = String(e);
		} finally {
			busy = false;
		}
	}
	type Data = Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload'];
	let adding = $state.raw<{ media: string; known: Set<string> } | null>(null);
	$effect(() => {
		if (!adding) return;
		const row = fixedObjects.find((o) => isItem(o.node) && !adding?.known.has(o.node.uuid));
		if (adding.media !== media.uuid) adding = null;
		else if (row) {
			adding = null;
			query = '';
			for (const folder of paths.get(row.node.node_id) ?? []) setOpen(folder.node_id, true);
			session.selectNode(row.node.node_id, 'REPLACE');
		}
	});
	async function editItem(
		item: { add: string } | { remove: string } | { visibility: { row: string; visible: boolean } }
	) {
		if (blocked || busy || !catalog) return;
		const id = media.uuid;
		const invoke = (operation: string, payload: Data) =>
			session.invokeAppOperation(
				{ kind: 'invokeAppOperation', namespace: MEDIA_NAMESPACE, operation, payload },
				undefined,
				{ activity: operation === 'applyExtensionPatch' ? 'user' : 'background' }
			);
		busy = true;
		message = '';
		try {
			const { guard } = (await invoke('extensionInputs', { media: id })) as { guard: Data };
			if (media.uuid !== id) return;
			if ('add' in item)
				adding = {
					media: id,
					known: new Set(fixedObjects.map((o) => o.node.uuid))
				};
			await invoke('applyExtensionPatch', { media: id, guard, settings: {}, item });
		} catch (e) {
			adding = null;
			message = String(e);
		} finally {
			busy = false;
		}
	}
	const matching = $derived.by(() => {
		const term = query.trim().toLowerCase();
		if (nativeHierarchy) {
			const byId = new Map(fixedObjects.map((object) => [object.node.node_id, object]));
			const branches = new Set<number>();
			const matches = new Set<number>();
			const visible: { node: UiNodeDto; kind: string; level: number; expanded?: boolean }[] = [];
			const matchesTerm = (node: UiNodeDto) =>
				[display(node), key(node)].some((value) => value.toLowerCase().includes(term));
			for (const [id, parents] of paths) {
				const parent = parents.at(-1);
				if (parent) branches.add(parent.node_id);
				const node = byId.get(id)?.node;
				if (term && node && matchesTerm(node)) {
					matches.add(id);
					for (const ancestor of parents) matches.add(ancestor.node_id);
				}
			}
			for (const [id, parents] of paths) {
				const object = byId.get(id);
				if (!object || (term && !matches.has(id))) continue;
				if (!term && parents.some((parent) => openness[parent.node_id] === false)) continue;
				visible.push({
					node: object.node,
					kind: object.kind,
					level: parents.length,
					expanded: branches.has(id) ? !!term || (openness[id] ?? true) : undefined
				});
			}
			for (const { node, kind, attachment } of fixedObjects) {
				if (!attachment && !paths.has(node.node_id) && matchesTerm(node))
					visible.push({ node, kind, level: 0 });
			}
			return visible;
		}
		if (attached) return assemblyRows(fixedObjects, term, openness);
		const seen = new Set<number>();
		const visible: { node: UiNodeDto; kind: string; level: number; expanded?: boolean }[] = [];
		for (const { node, kind } of fixedObjects) {
			const folders = paths.get(node.node_id) ?? [];
			if (
				term &&
				![display(node), key(node), ...folders.map((f) => f.meta.label)].some((v) =>
					v.toLowerCase().includes(term)
				)
			)
				continue;
			let show = true;
			for (const [level, folder] of folders.entries()) {
				const expanded = !!term || (openness[folder.node_id] ?? true);
				if (!seen.has(folder.node_id)) {
					seen.add(folder.node_id);
					visible.push({ node: folder, kind: 'folder', level, expanded });
				}
				if (!expanded) {
					show = false;
					break;
				}
			}
			if (show) visible.push({ node, kind, level: folders.length });
		}
		return visible;
	});
	const visibleIds = $derived(matching.map((o) => o.node.node_id));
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
	// Undo can publish the collection before the corresponding pose arrives.
	// Wait for matching membership before sending another guarded action.
	const awaitingPose = $derived(
		assembly &&
			collection &&
			(assembly.graph.length !== paths.size ||
				assembly.graph.some(
					(row) =>
						!paths.has(row.node) ||
						session.getNodeData(row.node)?.uuid !== row.id ||
						(nativeHierarchy && (paths.get(row.node)?.at(-1)?.uuid ?? null) !== row.parent)
				))
	);
	const blocked = $derived(
		session.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession ||
			!!awaitingPose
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
		item: (node) => {
			if (!catalog || !isItem(node)) return null;
			const value = field(node, catalog.visibility);
			return {
				name: display(node),
				visible: value?.kind === 'bool' ? value.value : null,
				disabled: blocked || busy,
				atMinimum: paths.size <= catalog.minimum,
				show: (visible: boolean) => editItem({ visibility: { row: node.uuid, visible } }),
				remove: () => editItem({ remove: node.uuid })
			};
		},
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
	class:editable={!!catalog || !!assembly}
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
		{#if assembly && collection && !nativeHierarchy}
			<select aria-label="Scene hierarchy" bind:value={organization}>
				<option value="attachments">Attachments</option>
				<option value="folders">Folders</option>
			</select>
		{/if}
		{#each categories as { id, label, icon } (id)}
			{#if !assembly || id !== 'forces'}
				<button
					type="button"
					aria-label={label}
					aria-pressed={filters[id]}
					title={`${filters[id] ? 'Hide' : 'Show'} all ${label.toLowerCase()}`}
					onclick={() => (filters = { ...filters, [id]: !filters[id] })}>
					<img src={icon} alt="" draggable="false" />
				</button>
			{/if}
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
	{#if slotWarnings.length || message}
		<div class="slot-warning">
			{#if message}<p role="alert">{message}</p>{/if}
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
			{#if catalog}
				<div title="Add scene object">
					<NodeAddButton
						node={catalog.parent}
						items={presets}
						disabled={blocked || busy}
						onCreateItem={(choice) => editItem({ add: choice.item_kind })} />
				</div>
			{/if}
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
			{#each matching as { node, kind, level, expanded } (node.uuid)}
				<div
					role="treeitem"
					aria-level={level + 1}
					aria-expanded={expanded}
					style:padding-inline-start={level * 0.78 + (kind === 'folder' ? 0.5 : 0) + 'rem'}
					aria-selected={linkedObject === node.node_id ||
						session.selectedNodesIds.includes(node.node_id)}
					class:linked={linkedObject === node.node_id &&
						!session.selectedNodesIds.includes(node.node_id)}
					data-tree-node-id={node.node_id}
					data-scene-kind={kind}>
					<OutlinerItem
						{node}
						labelOverride={display(node)}
						mode="tree"
						siblingNodeIds={visibleIds}
						projectedExpansion={expanded}
						opennessByNodeId={expanded === undefined ? null : { [node.node_id]: expanded }}
						onNodeOpennessChange={setOpen}
						projectedVisible={true}
						renderNodeChildren={false}
						canRenderNodeChildren={() => false}
						rowSupplementComponent={GizmoVisibilityButton} />
				</div>
			{/each}
		</div>
		{#if assembly && session.selectedNodesIds.length > 1}
			<div class="assembly-tools">
				<button
					disabled={!canGroup || playing || blocked || busy}
					title={canGroup
						? 'Group these transforms while preserving their motion'
						: 'Select sibling transforms'}
					onclick={groupSelection}>Group into rig</button>
			</div>
		{:else if assembly && selected}
			<div class="assembly-tools">
				{#if attached && selected.fields && (nativeHierarchy || selected.fields.parent != null)}
					<fieldset class="attachment" disabled={playing || blocked || busy}>
						<legend>Parent</legend>
						<select aria-label="Attachment parent" bind:value={nextParent}>
							<option value="">Scene root</option>
							{#each parentOptions as { node } (node.uuid)}
								<option value={node.uuid}>{display(node)}</option>
							{/each}
						</select>
						{#if nextParent !== (selected.parent ?? '')}
							{#if animated}<p>
									Reparenting can change the animated path. A world pose holds only at this frame.
								</p>{/if}
							<button onclick={() => reparent('world')}>Keep world pose here</button>
							<button onclick={() => reparent('local')}>Keep local transform</button>
						{/if}
					</fieldset>
				{/if}
				{#key selected.id}
					<AssemblyActions
						{session}
						media={media.uuid}
						{assembly}
						{selected}
						{refresh}
						animated={!!animated}
						disabled={!!playing || blocked || busy} />
				{/key}
			</div>
		{/if}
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
	.outliner.editable {
		width: clamp(13rem, 29%, 20rem);
	}
	.attachment {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
		padding: 0.45rem;
		border: 1px solid #8da6c340;
	}
	.assembly-tools {
		display: grid;
		gap: 0.4rem;
		min-width: 0;
	}
	.attachment p {
		margin: 0;
		line-height: 1.35;
	}
	.attachment button,
	select {
		min-width: 0;
		padding: 0.3rem;
		color: inherit;
		font: inherit;
		font-size: 0.75rem;
		background: var(--gc-color-panel);
		border: 1px solid #8da6c34d;
		border-radius: 0.25rem;
	}
	.attachment button:hover {
		border-color: var(--gc-color-selection);
	}
	.gizmo-filters select {
		margin-right: auto;
		flex: 1;
	}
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
