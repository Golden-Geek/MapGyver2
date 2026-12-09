<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import { appState, type UiBrowserPreview } from 'golden_ui';
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
	import { hasNativePresentation } from 'golden_ui/host/desktop';
	import { NativePreview } from 'golden_video_ui';
	import { usePreview } from '../preview/context.svelte';
	import type { MatrixViewportSnapshot } from '../media/generated/MatrixViewportSnapshot';
	import { cellPreviewGroups } from './cell-previews';
	import { gridSize, groupHeaderHeight, type Metrics } from './viewport';
	let { snapshot, metrics }: { snapshot: MatrixViewportSnapshot; metrics: Metrics } = $props();
	const owner = usePreview();
	const panel = usePanelVisibility();
	const groups = $derived(cellPreviewGroups(snapshot, metrics));
	const sourceKeys = $derived(JSON.stringify(groups.map((group) => group.source)));
	const source = $derived(
		JSON.stringify({ kind: 'MatrixPlayback', reference: snapshot.final_output.reference })
	);
	const images = new SvelteMap<string, { url: string; history: number }>();
	const unavailable = new Set<string>();
	let boundProject: string | undefined;
	let boundRequest: UiBrowserPreview | undefined;
	let boundHistory: number | undefined;
	let nextSourceAt = 0;

	function clear() {
		for (const image of images.values()) URL.revokeObjectURL(image.url);
		images.clear();
		unavailable.clear();
	}

	const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

	async function load(
		request: UiBrowserPreview,
		keys: string[],
		history: number,
		signal: AbortSignal
	) {
		for (const key of keys) {
			if (signal.aborted) return;
			if (images.get(key)?.history === history || unavailable.has(key)) continue;
			await wait(Math.max(0, nextSourceAt - performance.now()));
			if (signal.aborted) return;
			// The transport expires old requests on a short lease. Pace distinct sources so
			// large grids leave room for ordinary previews sharing that transport.
			nextSourceAt = performance.now() + 360;
			const source = `matrix-thumbnail:${history}:${key}`;
			const deadline = performance.now() + 5500;
			while (!signal.aborted && performance.now() < deadline) {
				try {
					const frame = await request(
						{ source, quality: 'low', after: null, refresh: false },
						signal
					);
					if (signal.aborted) return;
					if (frame) {
						const old = images.get(key);
						if (old) URL.revokeObjectURL(old.url);
						images.set(key, { url: URL.createObjectURL(frame.image), history });
						break;
					}
				} catch {
					if (signal.aborted) return;
				}
				await wait(125);
			}
			if (signal.aborted) return;
			if (images.get(key)?.history !== history) unavailable.add(key);
		}
	}

	$effect(() => {
		const project = snapshot.project;
		const session = appState.session;
		const request = session?.client.browserPreview;
		const history = session?.currentHistoryStateId;
		const visible = panel.visible && owner.thumbnailsEnabled();
		const keys = JSON.parse(sourceKeys) as string[];
		const abort = new AbortController();
		untrack(() => {
			if (boundProject !== project || boundRequest !== request) {
				clear();
				boundProject = project;
				boundRequest = request;
			}
			if (boundHistory !== history || !visible) unavailable.clear();
			boundHistory = history;
			const wanted = new Set(keys);
			for (const key of unavailable) if (!wanted.has(key)) unavailable.delete(key);
			for (const [key, image] of images) {
				if (images.size <= 128) break;
				if (wanted.has(key)) continue;
				URL.revokeObjectURL(image.url);
				images.delete(key);
			}
			if (request && history !== undefined && visible)
				void load(request, keys, history, abort.signal);
		});
		return () => abort.abort();
	});
	onDestroy(clear);
</script>

<div
	class="cell-previews"
	data-matrix-preview-source-count={groups.length}
	aria-hidden="true"
	style:width={`${metrics.width}px`}
	style:height={`${metrics.height}px`}>
	<div
		class="data-area"
		style:inset={`${gridSize.header + groupHeaderHeight(metrics, snapshot.axis_depth)}rem 0 0 ${gridSize.label}rem`}>
		{#if hasNativePresentation()}
			<NativePreview
				session={owner.session}
				{source}
				tileGroups={[]}
				visible={panel.visible && groups.length > 0}
				lifetime={snapshot.project}
				label="Matrix playback" />
		{/if}
		{#if panel.visible && owner.thumbnailsEnabled()}
			{#each groups as group (group.source)}
				{#each group.tiles as tile}
					{@const image = images.get(group.source)}
					<div
						class="thumbnail"
						style:left={`${tile.x}px`}
						style:top={`${tile.y}px`}
						style:width={`${tile.width}px`}
						style:height={`${tile.height}px`}>
						{#if image}<img src={image.url} alt="" draggable="false" />{/if}
					</div>
				{/each}
			{/each}
		{/if}
	</div>
</div>

<style>
	.cell-previews {
		/* The measured overlay must not contribute to the scroll extent it measures. */
		position: absolute;
		top: 0;
		left: 0;
		pointer-events: none;
	}
	.data-area {
		position: absolute;
		overflow: hidden;
	}
	.thumbnail {
		position: absolute;
		background: #000;
		overflow: hidden;
	}
	.thumbnail img {
		display: block;
		width: 100%;
		height: 100%;
		object-fit: contain;
	}
</style>
