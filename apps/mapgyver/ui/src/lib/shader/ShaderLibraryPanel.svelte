<script lang="ts">
	import {
		IconButton,
		readPanelPersistedState,
		writePanelPersistedState,
		type PanelProps,
		type PanelState
	} from 'golden_ui';
	import { untrack } from 'svelte';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import AddToMediasButton from '../media/AddToMediasButton.svelte';
	import gridIcon from 'golden_ui/style/icons/grid.svg';
	import shaderIcon from '../icons/nodes/shader.svg';
	import refreshIcon from '../icons/refresh-filled.svg';
	import type { ShaderLibraryEntry } from '../media/generated/ShaderLibraryEntry';
	import { CatalogThumbnails, thumbnailKey } from './thumbnails.svelte';
	import {
		beginShaderDrag,
		browseFragCoord,
		browseIsf,
		browseIsfVideo,
		browseMapGyver,
		browseShaderToy,
		endShaderDrag,
		type OnlineShaderSource
	} from './library';

	let props: PanelProps = $props();
	const gridMode = (params: PanelState['params']) =>
		readPanelPersistedState<{ catalogGrid?: boolean }>(params)?.catalogGrid !== false;
	let grid = $state(untrack(() => gridMode(props.params)));
	export const setPanelState = (state: PanelState) => {
		grid = gridMode(state.params);
	};
	const desktop = hasDesktopHost();
	let source = $state<OnlineShaderSource>('mapgyver');
	let query = $state('');
	let entryList = $state<HTMLUListElement>();
	const thumbnails = new CatalogThumbnails();
	const catalogBrowsers = { mapgyver: browseMapGyver, isf: browseIsf };
	const pagedBrowsers = {
		isf_video: browseIsfVideo,
		fragcoord: browseFragCoord,
		shadertoy: browseShaderToy
	};
	type SnapshotSource = keyof typeof catalogBrowsers;
	const snapshots = $state<
		Record<
			SnapshotSource,
			{
				entries: ShaderLibraryEntry[];
				requested: boolean;
				pending: boolean;
				error: string;
			}
		>
	>({
		mapgyver: { entries: [], requested: false, pending: false, error: '' },
		isf: { entries: [], requested: false, pending: false, error: '' }
	});
	let remoteEntries = $state.raw<ShaderLibraryEntry[]>([]);
	let remotePending = $state(false);
	let remoteError = $state('');
	let offset = $state(0);
	let nextOffset = $state<number | null>(null);
	let revision = $state(0);
	const remoteSource = $derived(source === 'mapgyver' || source === 'isf' ? null : source);
	const paged = $derived(remoteSource !== null);
	const snapshotSource = $derived(source === 'mapgyver' || source === 'isf' ? source : null);
	const snapshot = $derived(snapshotSource && snapshots[snapshotSource]);
	const catalogName = $derived(
		{
			mapgyver: 'Official',
			isf: 'ISF',
			isf_video: 'ISF.video',
			fragcoord: 'FragCoord',
			shadertoy: 'ShaderToy'
		}[source]
	);
	const pending = $derived(paged ? remotePending : snapshot?.pending);
	const error = $derived(paged ? remoteError : snapshot?.error);
	const searchTerm = $derived(query.trim().toLowerCase());
	const matches = $derived(
		paged
			? remoteEntries
			: (snapshot?.entries.filter(({ label, description }) =>
					`${label} ${description ?? ''}`.toLowerCase().includes(searchTerm)
				) ?? [])
	);

	async function loadSnapshot(provider: SnapshotSource, refresh: boolean) {
		const catalog = snapshots[provider];
		catalog.requested = true;
		catalog.pending = true;
		catalog.error = '';
		try {
			catalog.entries = await catalogBrowsers[provider](refresh);
		} catch (cause) {
			catalog.error = cause instanceof Error ? cause.message : String(cause);
		} finally {
			catalog.pending = false;
		}
	}

	function observeThumbnail(
		element: HTMLElement,
		[provider, entry]: [OnlineShaderSource, ShaderLibraryEntry]
	) {
		return thumbnails.observe(element, provider, entry);
	}

	$effect(() => {
		if (desktop && snapshotSource && !snapshot?.requested) void loadSnapshot(snapshotSource, false);
	});

	$effect(() => {
		if (!desktop || !remoteSource) return;
		const browse = pagedBrowsers[remoteSource];
		const search = query.trim();
		const start = offset;
		const request = revision;
		let current = true;
		if (start === 0) remoteEntries = [];
		remotePending = true;
		remoteError = '';
		nextOffset = null;
		const timer = setTimeout(
			async () => {
				try {
					const page = await browse(search, start);
					if (!current || revision !== request) return;
					const seen = new Set(remoteEntries.map(({ id }) => id));
					remoteEntries = [...remoteEntries, ...page.entries.filter(({ id }) => !seen.has(id))];
					nextOffset = page.next_offset;
				} catch (cause) {
					if (current) remoteError = cause instanceof Error ? cause.message : String(cause);
				} finally {
					if (current) remotePending = false;
				}
			},
			start === 0 ? 220 : 0
		);
		return () => {
			current = false;
			clearTimeout(timer);
		};
	});

	function selectSource(event: Event & { currentTarget: HTMLSelectElement }) {
		source = event.currentTarget.value as typeof source;
		query = '';
		resetViewport();
		remoteEntries = [];
	}

	function resetViewport() {
		offset = 0;
		if (entryList) entryList.scrollTop = 0;
	}

	function refresh() {
		thumbnails.retryMissing(source);
		revision += 1;
		if (paged) {
			resetViewport();
		} else if (snapshotSource) void loadSnapshot(snapshotSource, true);
	}
</script>

<section class="shader-library" aria-label="Shader Library">
	{#if desktop}
		<div class="gc-panel-toolbar catalog-toolbar">
			<select aria-label="Shader library source" value={source} onchange={selectSource}>
				<option value="mapgyver">Official</option>
				<option value="isf">ISF (VIDVOX)</option>
				<option value="isf_video">ISF.video</option>
				<option value="fragcoord">FragCoord.XYZ</option>
				<option value="shadertoy">ShaderToy</option>
			</select>
			<input
				type="search"
				aria-label="Search {catalogName} shaders"
				placeholder="Search shaders…"
				maxlength="100"
				oninput={resetViewport}
				bind:value={query} />
			<IconButton
				icon={refreshIcon}
				label="Refresh {catalogName} catalog"
				onclick={refresh}
				disabled={pending} />
			<IconButton
				icon={gridIcon}
				class="catalog-grid-toggle"
				label="Shader catalog grid view"
				title={grid ? 'Switch to list view' : 'Switch to thumbnail grid'}
				aria-pressed={grid}
				onclick={() => {
					grid = !grid;
					writePanelPersistedState(props.panelApi, { catalogGrid: grid });
				}} />
		</div>
		{#if pending && !matches.length}<div class="status" role="status">
				Loading {catalogName} catalog…
			</div>{/if}
		{#if error}<div class="status" role="status">{error}</div>{/if}
		{#if !pending && !error && !matches.length}<div class="status">No shaders found</div>{/if}
		<ul class="entries" class:grid aria-label="{catalogName} catalog" bind:this={entryList}>
			{#each matches as entry (`${source}:${entry.id}`)}
				{@const key = thumbnailKey(source, entry)}
				{@const thumbnail = thumbnails.images.get(key)}
				<li
					draggable="true"
					ondragstart={(event) => beginShaderDrag(event, { source, id: entry.id })}
					ondragend={endShaderDrag}
					title={grid && entry.description ? `${entry.label} · ${entry.description}` : entry.label}>
					<span class="cover" class:has-thumbnail={entry.thumbnail !== undefined}>
						<img class="shader-icon" src={shaderIcon} alt="" draggable="false" />
						{#if entry.thumbnail}
							{#key key}
								<span class="thumbnail-slot" use:observeThumbnail={[source, entry]}>
									{#if thumbnail?.image}
										<img
											class="catalog-thumbnail"
											src={thumbnail.image}
											alt=""
											draggable="false"
											decoding="async"
											onerror={(event) => event.currentTarget.setAttribute('hidden', '')} />
									{/if}
								</span>
							{/key}
						{/if}
					</span>
					<div class="entry-text">
						<div class="entry-label">{entry.label}</div>
						{#if !grid && entry.description}<div class="description">{entry.description}</div>{/if}
					</div>
					{#if entry.has_texture_input || thumbnail?.has_texture_input}
						<span class="fx-chip" title="Uses a texture input">fx</span>
					{/if}
					<div class="entry-actions">
						<AddToMediasButton name={entry.label} source={{ source, id: entry.id }} />
					</div>
				</li>
			{/each}
			{#if paged && nextOffset !== null}
				<li class="more-row">
					<button type="button" class="more" onclick={() => (offset = nextOffset ?? offset)}
						>Load more</button>
				</li>
			{/if}
		</ul>
	{:else}
		<div class="status">Open the desktop app to browse online shaders.</div>
	{/if}
</section>

<style>
	.shader-library {
		display: flex;
		flex-direction: column;
		block-size: 100%;
		min-block-size: 0;
		min-inline-size: 0;
		container-type: inline-size;
	}
	.catalog-toolbar select {
		flex: none;
		field-sizing: content;
		max-inline-size: 45%;
	}
	@container (max-width: 18rem) {
		.catalog-toolbar {
			flex-wrap: wrap;
		}
		.catalog-toolbar select {
			flex-basis: 100%;
			max-inline-size: none;
		}
		.catalog-toolbar input {
			flex-basis: 0;
		}
	}
	.entries {
		flex: 1;
		min-block-size: 0;
		overflow: auto;
		scrollbar-gutter: stable;
		list-style: none;
		margin: 0;
		padding: 0.2rem 0.4rem;
	}
	.entries li {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		padding: 0.22rem 0.35rem;
		border-radius: 0.25rem;
		cursor: grab;
		user-select: none;
	}
	.entries:not(.grid) li[draggable]:hover {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	.entries .more-row {
		cursor: default;
		background: transparent;
	}
	.entries.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 7.25rem), 1fr));
		grid-auto-rows: max-content;
		align-content: start;
		gap: 0.4rem;
	}
	.entries.grid li[draggable] {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: stretch;
		gap: 0;
		min-inline-size: 0;
		inline-size: 100%;
		max-inline-size: 10rem;
		box-sizing: border-box;
		justify-self: start;
		padding: 0;
		border: 1px solid color-mix(in srgb, var(--gc-color-text, #bababa) 16%, transparent);
		border-radius: 0.35rem;
		background: color-mix(
			in srgb,
			var(--gc-color-panel, #1f2021) 93%,
			var(--gc-color-text, #bababa)
		);
		box-shadow: 0 1px 2px rgb(0 0 0 / 25%);
		transition:
			transform 150ms ease-out,
			box-shadow 150ms ease-out,
			background-color 150ms ease-out,
			border-color 150ms ease-out;
	}
	@media (hover: hover) {
		.entries.grid li[draggable]:hover {
			z-index: 1;
			transform: translateY(-2px);
			border-color: color-mix(in srgb, var(--gc-color-text, #bababa) 25%, transparent);
			background: color-mix(
				in srgb,
				var(--gc-color-panel, #1f2021) 87%,
				var(--gc-color-text, #bababa)
			);
			box-shadow: 0 4px 8px rgb(0 0 0 / 35%);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.entries.grid li[draggable] {
			transition: none;
		}
		.entries.grid li[draggable]:hover {
			transform: none;
		}
	}
	.entries.grid .more-row {
		grid-column: 1 / -1;
	}
	.cover {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
	}
	.entries:not(.grid) .cover.has-thumbnail {
		inline-size: 2.6rem;
		aspect-ratio: 16 / 9;
		overflow: hidden;
		border-radius: 0.18rem;
	}
	.entries.grid .cover {
		inline-size: 100%;
		aspect-ratio: 16 / 9;
		overflow: hidden;
		border-radius: 0.3rem 0.3rem 0 0;
		background: var(--gc-color-background, #161616);
	}
	.entries.grid .shader-icon {
		inline-size: 1.65rem;
		block-size: 1.65rem;
	}
	.thumbnail-slot {
		position: absolute;
		inset: 0;
	}
	.catalog-thumbnail:not([hidden]) {
		display: block;
		inline-size: 100%;
		block-size: 100%;
		object-fit: cover;
	}
	.entries.grid .entry-label {
		padding: 0.15rem 0.3rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.entry-label {
		font-size: 0.75rem;
		line-height: 1rem;
	}
	.entry-text {
		flex: 1;
		min-inline-size: 0;
		overflow-wrap: anywhere;
	}
	.entry-actions {
		flex: none;
	}
	li:not(:hover) > .entry-actions:not(:has(:global(:focus-visible))) {
		opacity: 0;
		pointer-events: none;
	}
	.entries.grid .entry-actions {
		position: absolute;
		inset-block-start: 0.2rem;
		inset-inline-end: 0.2rem;
		border-radius: 0.25rem;
		background: var(--gc-color-background, #161616);
	}
	.fx-chip {
		flex: none;
		margin-inline-start: auto;
		padding-inline: 0.23rem;
		border: 1px solid var(--gc-color-border, #ffffff28);
		border-radius: 0.2rem;
		background: var(--gc-color-background, #161616);
		color: var(--gc-color-text, #fff);
		font-size: 0.625rem;
		line-height: 0.8rem;
	}
	.entries.grid .fx-chip {
		position: absolute;
		inset-block-start: 0.2rem;
		inset-inline-start: 0.2rem;
	}
	.catalog-toolbar :global(.catalog-grid-toggle[aria-pressed='true']) {
		background: var(--gc-control-hover-background, #ffffff18);
		box-shadow: inset 0 -2px var(--gc-color-selection);
	}
	.more {
		padding: 0.2rem 0.35rem;
		border: 0;
		border-radius: 0.25rem;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.more:hover {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	.entries .shader-icon {
		display: block;
		inline-size: 0.9rem;
		block-size: 0.9rem;
		flex: none;
	}
	.description {
		font-size: 0.7rem;
		opacity: 0.78;
	}
	.status {
		padding: 0.35rem 0.55rem;
	}
</style>
