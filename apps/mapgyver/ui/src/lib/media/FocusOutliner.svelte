<script lang="ts">
	import { OutlinerItem, type NodeId, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import TreeRows from 'golden_ui/components/panels/outliner/TreeRows.svelte';
	import { collectVisibleOutlinerRows } from 'golden_ui/components/panels/outliner/visible-rows.ts';
	import { untrack } from 'svelte';
	import { displayRow, focusHierarchy, type FocusRow } from './focus';

	let {
		session,
		media,
		targets,
		references,
		picked = $bindable(),
		query = $bindable()
	}: {
		session: WorkbenchSession;
		media: string;
		targets: FocusRow[];
		references: ReadonlySet<string>;
		picked: string[];
		query: string;
	} = $props();

	const hierarchy = $derived(
		focusHierarchy(
			untrack(() => session.graph.state),
			media,
			targets
		)
	);
	const graph = $derived(session.graph.state);
	const selected = $derived(new Set([...picked, ...references]));
	const term = $derived(query.trim().toLowerCase());
	let openness = $state<Record<string, boolean>>({});
	let searchOpenness = $state<Record<string, boolean>>({});
	let scroller = $state<HTMLDivElement | null>(null);
	let tree = $state<ReturnType<typeof TreeRows>>();
	const defaults = $derived.by(() => {
		const expanded = new Set<NodeId>();
		for (const [id, branch] of hierarchy.branches) {
			if (term || (!branch.target && branch.targets.some((target) => selected.has(target))))
				expanded.add(id);
		}
		return expanded;
	});
	const roots = $derived.by(() => {
		const mediaNode = hierarchy.root === null ? undefined : graph.nodesById.get(hierarchy.root);
		const children = mediaNode?.children.filter((id) => hierarchy.paths.has(id)) ?? [];
		const timeline = children.find(
			(id) => graph.nodesById.get(id)?.node_type === 'golden.timeline.sequence'
		);
		return { children, timeline };
	});
	const expansion = $derived(
		term
			? searchOpenness
			: roots.timeline === undefined || defaults.has(roots.timeline)
				? openness
				: { [roots.timeline]: false, ...openness }
	);
	const rows = $derived(
		collectVisibleOutlinerRows({
			graph,
			roots: [
				...roots.children.filter((id) => id !== roots.timeline),
				...(roots.timeline === undefined ? [] : [roots.timeline])
			].map((nodeId) => ({ nodeId, parentId: null, level: 0, indent: 0 })),
			opennessByNodeId: expansion,
			autoExpandAncestorNodeIds: defaults,
			initiallyExpandedDepth: 5,
			rowVisible: (node) => hierarchy.branches.has(node.node_id),
			canRenderChildren: (node) => hierarchy.paths.has(node.node_id),
			matchesQuery: term
				? (node) => hierarchy.branches.get(node.node_id)?.search.includes(term) ?? false
				: undefined
		})
	);

	function expand(id: NodeId, expanded: boolean) {
		if (term) searchOpenness[id] = expanded;
		else openness[id] = expanded;
	}

	function toggle(node: UiNodeDto) {
		const branch = hierarchy.branches.get(node.node_id);
		if (!branch) return;
		if (!branch.selectable) {
			const row = rows.find((row) => row.nodeId === node.node_id);
			if (row?.expanded !== undefined) expand(node.node_id, !row.expanded);
			return;
		}
		const available = branch.targets.filter((id) => !references.has(id));
		const next = new Set(picked);
		const remove = available.every((id) => next.has(id));
		for (const id of available) {
			if (remove) next.delete(id);
			else next.add(id);
		}
		picked = [...next];
	}
</script>

<div class="outliner-header">
	<input
		type="search"
		class="outliner-search"
		aria-label="Search objects and tracks"
		placeholder="Search objects and tracks…"
		bind:value={query}
		oninput={() => (searchOpenness = {})}
		onkeydown={(event) => {
			if (event.key === 'ArrowDown') {
				event.preventDefault();
				void tree?.enter();
			}
		}} />
	<strong>{selected.size} selected</strong>
	{#if picked.length}
		<button type="button" class="clear-targets" onclick={() => (picked = [])}
			>Clear selection</button>
	{/if}
</div>
<div
	class="outliner-content"
	role="tree"
	aria-label="Edit targets"
	aria-multiselectable="true"
	tabindex="-1"
	bind:this={scroller}
	oncontextmenucapture={(event) => {
		event.preventDefault();
		event.stopPropagation();
	}}
	ondropcapture={(event) => {
		event.preventDefault();
		event.stopPropagation();
	}}>
	{#if !rows.length}
		<p class="empty">
			{term ? 'No matching objects or tracks.' : 'No objects or tracks available.'}
		</p>
	{/if}
	<TreeRows bind:this={tree} {rows} {scroller} onExpand={expand} onActivate={toggle}>
		{#snippet item(row)}
			{@const node = graph.nodesById.get(row.nodeId)}
			{@const branch = hierarchy.branches.get(row.nodeId)}
			{#if node && branch}
				{@const target = branch.target}
				{@const label = target ? displayRow(target) : node.meta.label}
				{@const checked = branch.targets.every((id) => selected.has(id))}
				<div
					class="outliner-row"
					class:scene-object={target && !target.clip && node.node_type === 'folder'}
					class:animation-track={target?.clip}
					style:padding-inline-start={`${row.indent * 0.7}rem`}>
					<OutlinerItem
						node={{
							...node,
							meta: {
								...node.meta,
								can_be_disabled: false,
								user_permissions: { ...node.meta.user_permissions, can_edit_name: false }
							}
						}}
						mode="tree"
						labelOverride={label}
						renderNodeChildren={false}
						projectedVisible
						projectedExpansion={row.expanded}
						opennessByNodeId={row.expanded === undefined ? {} : { [row.nodeId]: row.expanded }}
						onNodeOpennessChange={expand}
						onSelectNode={toggle} />
					{#if branch.selectable}
						<input
							type="checkbox"
							aria-label={`Select ${label}`}
							tabindex="-1"
							{checked}
							indeterminate={!checked && branch.targets.some((id) => selected.has(id))}
							disabled={branch.targets.every((id) => references.has(id))}
							onchange={() => toggle(node)} />
					{/if}
				</div>
			{/if}
		{/snippet}
	</TreeRows>
</div>

<style>
	.outliner-header,
	.outliner-row {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.outliner-search,
	.outliner-row > :global(.outliner-item) {
		flex: 1;
		min-inline-size: 0;
	}
	.outliner-search {
		padding: 0.4rem 0.5rem;
	}
	.clear-targets {
		padding: 0;
		border: 0;
		background: transparent;
		color: inherit;
		cursor: pointer;
		text-decoration: underline;
	}
	.outliner-content {
		block-size: clamp(8rem, 27vh, 18rem);
		overflow: auto;
		scrollbar-gutter: stable;
		padding: 0.5rem;
		border-radius: 0.4rem;
		background: rgb(0 0 0 / 15%);
	}
	.outliner-row:has(:checked) {
		background: rgb(from var(--gc-color-selection) r g b / 0.2);
	}
	.scene-object :global(.outliner-item-icon) {
		content: url('../icons/nodes/particle.svg');
	}
	.animation-track :global(.outliner-item-icon) {
		content: url('../icons/animation-key.svg');
	}
	.outliner-row input:indeterminate::after {
		inset: 50% 20% auto;
		inline-size: auto;
		block-size: 0.12rem;
		transform: translateY(-50%);
		border: none;
		background: var(--gc-color-checkbox-fg);
		opacity: 1;
	}
	.empty {
		padding-inline: 0.4rem;
	}
</style>
