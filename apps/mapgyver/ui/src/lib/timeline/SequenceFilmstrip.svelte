<script lang="ts">
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
	import type { WorkbenchSession } from 'golden_ui';
	import type { BlockTiming, TimeView } from 'golden_timeline_ui';
	import type { MediaKind } from '../media/generated/MediaKind';
	import type { MediaEditResult } from '../media/generated/MediaEditResult';
	import { invokeMediaEdit } from '../media/operations';
	import type { FilmstripCache } from './filmstrip-cache.svelte';
	import { filmFrame, filmTiles, type FilmMode } from './filmstrip-grid';

	let {
		block,
		timing,
		view,
		width,
		session,
		playing,
		editing,
		audio = false,
		cache,
		onmetadata
	}: {
		block: string;
		timing: BlockTiming;
		view: TimeView;
		width: number;
		session: WorkbenchSession;
		playing: boolean;
		editing: boolean;
		audio?: boolean;
		cache: FilmstripCache;
		onmetadata: (duration: number | undefined, kind: MediaKind | null) => void;
	} = $props();
	const panel = usePanelVisibility();
	let visible = $state(false);
	let observation = $state<{
		project: number | null;
		result: Extract<MediaEditResult, { kind: 'SequenceBlock' }>;
	}>();
	const history = $derived(session.currentHistoryStateId);
	const generation = $derived(session.projectGeneration);
	const metadata = $derived(observation?.project === generation ? observation?.result : undefined);
	const mode = $derived<FilmMode>(
		metadata?.preview_kind === 'Video'
			? 'video'
			: metadata?.preview_kind === 'Shader'
				? 'shader'
				: 'still'
	);

	function observe(element: HTMLElement) {
		const observer = new IntersectionObserver(([entry]) => (visible = entry.isIntersecting));
		observer.observe(element);
		return { destroy: () => observer.disconnect() };
	}

	$effect(() => {
		const revision = history;
		const project = generation;
		if (!panel.visible || !visible || editing || session.status !== 'connected') return;
		if (!audio && playing && observation?.project === project) return;
		let disposed = false;
		let timer: ReturnType<typeof setTimeout>;
		async function inspect() {
			try {
				const result = await invokeMediaEdit(session, { kind: 'InspectSequenceBlock', block });
				if (
					disposed ||
					project !== session.projectGeneration ||
					revision !== session.currentHistoryStateId ||
					result.kind !== 'SequenceBlock'
				)
					return;
				observation = { project, result };
				onmetadata(result.duration_ms ?? undefined, result.preview_kind);
				if (result.video && result.thumbnail_revision && result.duration_ms == null)
					timer = setTimeout(inspect, 600);
			} catch {
				// The next visible authoring state can refresh source metadata.
			}
		}
		// Metadata reads verify a binding, but do not invalidate cached pictures on each edit.
		timer = setTimeout(inspect, 180);
		return () => {
			disposed = true;
			clearTimeout(timer);
		};
	});

	const revision = $derived(
		metadata?.thumbnail_revision ? generation + '.' + metadata.thumbnail_revision : ''
	);
	const reference = $derived(
		metadata?.preview ? JSON.stringify({ kind: 'Channel', reference: metadata.preview }) : ''
	);
	const cacheSource = $derived(revision && reference ? revision + ':' + reference : '');
	const tiles = $derived(cacheSource && visible ? filmTiles(timing, view, width, mode) : []);
	const frames = $derived(cache.frames(cacheSource));
	const draw = $derived.by(() => {
		const items: { key: number; left: number; width: number; url: string }[] = [];
		const start = mode === 'video' ? timing.offset : timing.start;
		for (const tile of tiles) {
			const frame = filmFrame(tile, frames, start, mode === 'still');
			if (!frame) continue;
			const previous = items.at(-1);
			if (
				mode !== 'still' &&
				previous?.url === frame.url &&
				Math.abs(previous.left + previous.width - tile.left) < 1e-7
			)
				previous.width += tile.width;
			else items.push({ key: tile.from, left: tile.left, width: tile.width, url: frame.url });
		}
		return items;
	});
	const schedule = $derived(
		JSON.stringify(Array.from(new Map(tiles.map(({ sample, to }) => [sample, to]))))
	);
	$effect(() => {
		const request = session.client.browserPreview;
		const version = revision;
		const channel = reference;
		const group = cacheSource;
		const currentMode = mode;
		const samples = JSON.parse(schedule) as [number, number][];
		if (playing || editing || !request || !group || !panel.visible || !samples.length) return;
		const abort = new AbortController();
		const timer = setTimeout(async () => {
			for (const [sample, to] of samples) {
				if (abort.signal.aborted) break;
				const key =
					currentMode === 'still'
						? 'sequence-still:' + group
						: 'sequence-thumbnail:' + version + ':' + Math.round(sample * 1e6) + ':' + channel;
				await cache.load(group, sample, to, key, request, abort.signal);
			}
		}, 170);
		return () => {
			clearTimeout(timer);
			abort.abort();
		};
	});
</script>

<div class="filmstrip" class:movie={mode === 'video'} use:observe aria-hidden="true">
	<div class="frames">
		{#each draw as frame (frame.key)}
			<img
				src={frame.url}
				alt=""
				draggable="false"
				style:left={frame.left + '%'}
				style:width={frame.width + '%'} />
		{/each}
	</div>
</div>

<style>
	.filmstrip {
		position: absolute;
		inset: 0;
		pointer-events: none;
		overflow: hidden;
	}
	.frames {
		position: absolute;
		inset: 0;
	}
	.movie {
		background: #272a2c;
	}
	.movie .frames {
		inset-block: 5px;
		background: #16191b;
	}
	.movie::before,
	.movie::after {
		content: '';
		position: absolute;
		inset-inline: 2px;
		height: 3px;
		background: repeating-linear-gradient(90deg, #989ea0 0 4px, transparent 4px 9px);
	}
	.movie::before {
		top: 1px;
	}
	.movie::after {
		bottom: 1px;
	}
	img {
		position: absolute;
		inset-block: 0;
		height: 100%;
		object-fit: contain;
		border-right: 1px solid #2227;
	}
</style>
