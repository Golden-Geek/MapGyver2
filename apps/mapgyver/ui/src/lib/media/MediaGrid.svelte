<script lang="ts">
	import { appState, IconButton, NodeAddButton, OutlinerItem, type UiNodeDto } from 'golden_ui';
	import { getIconURLForNode } from 'golden_ui/store/node-types';
	import { canDragOutlinerNode } from 'golden_ui/components/panels/outliner/drag-drop.ts';
	import { createOutlinerHierarchyDrag } from 'golden_ui/components/panels/outliner/hierarchy-drag.svelte.ts';
	import upIcon from '../icons/arrow-up-filled.svg';
	import refreshIcon from '../icons/refresh-filled.svg';
	import refreshAllIcon from '../icons/refresh-all-filled.svg';
	import automaticIcon from '../icons/bolt-filled.svg';
	import MediaTreeActions from './MediaTreeActions.svelte';
	import ThumbnailSizeSlider from './ThumbnailSizeSlider.svelte';
	import { useThumbnailSize } from './thumbnail-size.svelte';
	import { isMediaSource, isMediaTreeNode } from './tree';

	let {
		manager,
		folder,
		query = $bindable(''),
		createDisabled,
		images,
		queued,
		automatic,
		thumbnailControls,
		hasMedia,
		ontoggleautomatic,
		onrefresh,
		onfolder,
		onvisibility
	}: {
		manager: UiNodeDto | null;
		folder: UiNodeDto | null;
		query?: string;
		createDisabled: boolean;
		images: ReadonlyMap<string, string | null>;
		queued: ReadonlySet<string>;
		automatic: boolean;
		thumbnailControls: boolean;
		hasMedia: boolean;
		ontoggleautomatic: () => void;
		onrefresh: (media?: string) => void;
		onfolder: (folder: UiNodeDto | null) => void;
		onvisibility: (media: string, visible: boolean) => void;
	} = $props();

	const session = $derived(appState.session);
	const thumbnailSize = useThumbnailSize();
	const graph = $derived(session?.graph.state ?? null);
	const parent = $derived(folder ?? manager);
	const normalizedQuery = $derived(query.trim().toLowerCase());
	const isFolder = (node: UiNodeDto) => node.node_type === 'mapgyver.media.folder';
	const items = $derived.by(() => {
		if (!parent || !graph) return [];
		const result: UiNodeDto[] = [];
		const pending = [...parent.children].reverse();
		while (pending.length) {
			const node = graph.nodesById.get(pending.pop()!) ?? null;
			if (!isMediaTreeNode(node)) continue;
			const searchText = `${node.meta.label} ${node.meta.short_name} ${node.node_type} ${node.user_item_kind}`;
			if (searchText.toLowerCase().includes(normalizedQuery)) result.push(node);
			if (normalizedQuery && isFolder(node)) pending.push(...[...node.children].reverse());
		}
		return result;
	});

	const canDrag = (node: UiNodeDto) => canDragOutlinerNode(graph, node);
	const drag = createOutlinerHierarchyDrag({
		session: () => session,
		root: () => parent?.node_id ?? null,
		rows: () =>
			items.map((node) => ({
				nodeId: node.node_id,
				parentId: graph?.parentById.get(node.node_id) ?? null,
				level: 0,
				indent: 0
			})),
		canDrag
	});

	function goUp() {
		const id = folder && graph?.parentById.get(folder.node_id);
		const node = id == null ? null : graph?.nodesById.get(id);
		onfolder(node && isFolder(node) ? node : null);
	}

	let observer: IntersectionObserver | undefined;
	const observed = new Map<Element, string>();
	function observe(element: HTMLElement, media: string) {
		observer ??= new IntersectionObserver((entries) => {
			for (const entry of entries) {
				const id = observed.get(entry.target);
				if (id) onvisibility(id, entry.isIntersecting);
			}
		});
		observed.set(element, media);
		observer.observe(element);
		return {
			destroy() {
				observer?.unobserve(element);
				observed.delete(element);
				onvisibility(media, false);
				if (!observed.size) {
					observer?.disconnect();
					observer = undefined;
				}
			}
		};
	}

	function cardDropZone(node: UiNodeDto, event: DragEvent) {
		if (isFolder(node)) return 'inside';
		const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
		return event.clientX < bounds.left + bounds.width / 2 ? 'before' : 'after';
	}

	const fromCard = (event: Event) =>
		event.target instanceof Element && event.target.closest('.media-grid-card');
</script>

<svelte:window ondragend={drag.end} />

<div class="gc-panel-toolbar media-grid-header">
	<input type="search" aria-label="Search media" placeholder="Search media…" bind:value={query} />
	{#if parent}<NodeAddButton node={parent} disabled={createDisabled} />{/if}
</div>
<div class="thumbnail-toolbar">
	<ThumbnailSizeSlider />
	<div class="thumbnail-actions" role="group" aria-label="Thumbnail generation">
		<IconButton
			icon={automaticIcon}
			label="Automatically generate thumbnails"
			title={automatic
				? 'Automatic thumbnails · switch to manual'
				: 'Manual thumbnails · switch to automatic'}
			aria-pressed={automatic}
			onclick={ontoggleautomatic} />
		<IconButton
			icon={refreshAllIcon}
			label="Generate all thumbnails"
			disabled={!thumbnailControls || !hasMedia}
			onclick={() => onrefresh()} />
	</div>
</div>
{#if folder}
	<div class="folder-bar">
		<IconButton icon={upIcon} label="Parent folder" onclick={goUp} />
		<span>{folder.meta.label}</span>
	</div>
{/if}
<div
	class="media-grid-scroll"
	class:drop-active={parent && drag.target?.hoverNodeId === parent.node_id}
	role="region"
	aria-label="Media grid"
	data-node-id={parent?.node_id}
	ondragover={(event) => {
		if (parent && !fromCard(event)) drag.over(parent, event, 'inside');
	}}
	ondragleave={(event) => {
		if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))
			return;
		drag.clearTarget();
	}}
	ondrop={(event) => {
		if (parent && !fromCard(event)) void drag.drop(parent, event, 'inside');
	}}>
	{#if items.length}
		<ul class="media-grid" style:--thumbnail-size={`${thumbnailSize.size}px`}>
			{#each items as node (node.uuid)}
				<li
					class="media-grid-card"
					class:select-cover={!isFolder(node)}
					class:selected={session?.isNodeSelected(node.node_id)}
					title={node.meta.label}
					data-node-id={node.node_id}
					data-node-context-child-creation={isFolder(node) ? undefined : 'false'}
					ondragover={(event) => drag.over(node, event, cardDropZone(node, event))}
					ondrop={(event) => void drag.drop(node, event, cardDropZone(node, event))}>
					{#if isFolder(node)}
						<button
							type="button"
							class="cover open-folder"
							aria-label={`Open folder ${node.meta.label}`}
							onclick={() => onfolder(node)}>
							<img src={getIconURLForNode(node)} alt="" />
						</button>
					{:else if isMediaSource(node)}
						<div class="cover" use:observe={node.uuid} aria-hidden="true">
							{#if images.get(node.uuid)}
								<img class="media-thumbnail" src={images.get(node.uuid)} alt="" draggable="false" />
							{:else}
								<img src={getIconURLForNode(node)} alt="" />
							{/if}
						</div>
						<IconButton
							class="media-card-refresh"
							icon={refreshIcon}
							label={queued.has(node.uuid)
								? `Generating thumbnail for ${node.meta.label}`
								: `Regenerate thumbnail for ${node.meta.label}`}
							disabled={!thumbnailControls || queued.has(node.uuid)}
							onclick={(event) => {
								event.stopPropagation();
								onrefresh(node.uuid);
							}} />
					{:else}
						<div class="cover" aria-hidden="true">
							<img src={getIconURLForNode(node)} alt="" />
						</div>
					{/if}
					<OutlinerItem
						nodeId={node.node_id}
						siblingParentId={graph?.parentById.get(node.node_id) ?? null}
						mode="tree"
						renderNodeChildren={false}
						canRenderNodeChildren={() => false}
						nodeFilter={(sibling) => items.includes(sibling)}
						rowSupplementComponent={isFolder(node) ? null : MediaTreeActions}
						nodeDraggable={canDrag}
						nodeSourceDraggable={isMediaSource}
						activeDragNodeIds={drag.sourceIds}
						dropTarget={drag.target}
						onNodeDragStart={drag.start}
						onNodeDragEnd={drag.end} />
				</li>
			{/each}
		</ul>
	{:else}
		<p class="empty">{normalizedQuery ? 'No matching items.' : 'No media'}</p>
	{/if}
</div>

<style>
	.thumbnail-toolbar,
	.folder-bar {
		display: flex;
		align-items: center;
		gap: 0.35rem;
	}
	.media-grid-header {
		padding-inline-end: 2rem;
	}
	.thumbnail-toolbar {
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 0 0.25rem;
		padding-inline-end: 0.35rem;
	}
	.thumbnail-actions {
		display: flex;
		gap: 0.15rem;
		margin-inline-start: auto;
	}
	.thumbnail-actions :global([aria-pressed='true']) {
		background: var(--gc-control-hover-background, #ffffff18);
		box-shadow: inset 0 -2px var(--gc-color-selection);
	}
	.folder-bar {
		padding: 0.2rem 0.4rem 0;
		font-size: 0.8rem;
	}
	.media-grid-scroll {
		flex: 1;
		min-height: 0;
		overflow: auto;
		scrollbar-gutter: stable;
		padding: 0.5rem;
	}
	.media-grid-scroll.drop-active {
		box-shadow: inset 0 0 0 1px var(--gc-color-selection);
	}
	.media-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, min(100%, var(--thumbnail-size)));
		gap: 0.5rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.media-grid-card {
		position: relative;
		container: media-card / inline-size;
		min-width: 0;
		border: 1px solid var(--gc-border-color, #555);
		border-radius: 0.35rem;
		background: var(--gc-color-bg-elevated, #ffffff08);
	}
	.media-grid-card:is(.selected, :focus-within) {
		border-color: var(--gc-color-selection);
	}
	.cover {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 16 / 9;
		grid-template: minmax(0, 1fr) / minmax(0, 1fr);
		overflow: hidden;
		border-radius: 0.3rem 0.3rem 0 0;
		background: var(--gc-color-background, #161616);
	}
	.cover > img {
		width: 2rem;
		height: 2rem;
		object-fit: contain;
	}
	.cover > .media-thumbnail {
		width: 100%;
		height: 100%;
	}
	.open-folder {
		border: 0;
		padding: 0;
		cursor: pointer;
	}
	.open-folder:hover {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	.media-grid-card :global(.outliner-item-content) {
		position: static;
		flex-wrap: nowrap;
		gap: 0 0.15rem;
		padding: 0.15rem 0.2rem;
	}
	.media-grid-card :global(.outliner-item-icon) {
		display: none;
	}
	.media-grid-card :global(.outliner-item-label),
	.media-grid-card :global(.outliner-item-rename-input) {
		flex: 1 1 0;
		min-width: 0;
	}
	.media-grid-card :global(.outliner-item-label) {
		display: block;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.media-grid-card :global(.outliner-item-trailing) {
		flex: 0 0 auto;
		justify-content: flex-end;
	}
	.media-grid-card :global(.outliner-item-trailing:not(:has(button, img, [role='img']))) {
		display: none;
	}
	.media-grid-card :global(.outliner-item-supplement) {
		min-width: 0;
	}
	.media-grid-card :global(.media-tree-actions),
	.media-grid-card :global(.media-tree-actions .action-slot) {
		display: flex;
		gap: 0.1rem;
	}
	.media-grid-card :global(.media-tree-actions > :empty) {
		display: none;
	}
	@container media-card (max-width: 9rem) {
		.media-grid-card :global(.outliner-item-content) {
			padding: 0.05rem 0.12rem;
		}
		.media-grid-card :global(.media-tree-actions .action-slot) {
			display: none;
		}
		.media-grid-card :global(.outliner-item-supplement:not(:has(.live-slot > *, .fx-slot > *))) {
			display: none;
		}
	}
	.media-grid-card :global(.media-card-refresh) {
		position: absolute;
		inset: 0.22rem 0.22rem auto auto;
		z-index: 1;
		opacity: 0;
		pointer-events: none;
		background: color-mix(in srgb, var(--gc-color-background, #161616) 85%, transparent);
	}
	.media-grid-card:is(:hover, :focus-within) :global(.media-card-refresh),
	.media-grid-card :global(.media-card-refresh:focus-visible) {
		opacity: 1;
		pointer-events: auto;
	}
	.media-grid-card:hover :global(.media-card-refresh:disabled) {
		opacity: 0.5;
	}
	@media (hover: none) {
		.media-grid-card :global(.media-card-refresh) {
			opacity: 1;
			pointer-events: auto;
		}
	}
	/* Keep the standard row button as the hit target for the image, including source drags. */
	.select-cover :global(.outliner-item-label)::before {
		content: '';
		position: absolute;
		inset: 0 0 auto;
		aspect-ratio: 16 / 9;
	}
	.empty {
		margin: 0.35rem 0.25rem;
		font-size: 0.8rem;
	}
</style>
