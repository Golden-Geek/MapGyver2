<script lang="ts">
	import { appState } from 'golden_ui';
	let { media, active }: { media: string; active: boolean } = $props();
	const graph = $derived(
		appState.session?.status === 'connected' && !appState.session.loading.visible
			? appState.session.graph.state
			: undefined
	);
	const owner = $derived(graph?.nodesById.getByUuid(media));
	const parameters = $derived(
		owner &&
			graph?.structuralChildrenById
				.get(owner.node_id)
				?.find((id) => graph?.nodesById.get(id)?.decl_id === 'parameters')
	);
	function read(field: string) {
		if (parameters == null || !graph) return;
		const id = graph.structuralChildrenById
			.get(parameters)
			?.find((id) => graph?.nodesById.get(id)?.decl_id === `parameters/${field}`);
		return id == null ? undefined : graph.paramsById.get(id)?.value;
	}
	function time(field: string) {
		const value = read(field);
		return value?.kind === 'float' ? value.value : 0;
	}
	const loop = $derived(read('video_looping'));
	const looping = $derived(loop?.kind === 'bool' && loop.value);
	const length = $derived(active ? time('video_length_ms') : 0);
	const position = $derived(length > 0 ? Math.min(length, time('video_current_position_ms')) : 0);
	const loopProgress = $derived(length > 0 && looping ? time('video_loop_progress') : 0);
</script>

{#if looping}
	<span class="loop-icon" role="img" aria-label="Loop enabled" title="Loop enabled">
		<svg
			viewBox="0 0 16 16"
			aria-hidden="true"
			fill="none"
			stroke="currentColor"
			stroke-width="1.5"
			stroke-linecap="round"
			stroke-linejoin="round">
			<path d="M2 7V5a1 1 0 0 1 1-1h10m-3-2 3 2-3 2M14 9v2a1 1 0 0 1-1 1H3m3-2-3 2 3 2" />
		</svg>
	</span>
{/if}
{#if length > 0}
	<span class="progress">
		<progress
			aria-label="Video position"
			title={`Position ${(position / 1000).toFixed(1)} / ${(length / 1000).toFixed(1)} s`}
			max={length}
			value={position}></progress>
		{#if looping}
			<progress
				class="loop"
				aria-label="Loop position"
				title={`Loop ${Math.round(loopProgress * 100)}%`}
				max="1"
				value={loopProgress}></progress>
		{/if}
	</span>
{/if}

<style>
	.loop-icon {
		position: absolute;
		inset-inline-start: 0.25rem;
		inset-block-end: calc(var(--preview-label-height) + 0.55rem);
		color: var(--gc-color-focus);
		background: var(--gc-color-panel);
		border-radius: 0.2rem;
		padding: 0.12rem;
	}
	.loop-icon:has(+ .progress) {
		inset-block-end: calc(var(--preview-label-height) + 0.9rem);
	}
	svg {
		display: block;
		width: 0.9rem;
		height: 0.9rem;
	}
	.progress {
		position: absolute;
		inset-inline: 0.25rem;
		inset-block-end: calc(var(--preview-label-height) + 0.25rem);
		display: grid;
		gap: 0.1rem;
	}
	progress {
		--progress-fill: var(--gc-color-node-enabled);
		--progress-track: var(--gc-color-panel);
		appearance: none;
		display: block;
		width: 100%;
		height: max(3px, 0.2rem);
		border: 0;
		border-radius: 0.1rem;
		background: var(--progress-track);
		overflow: hidden;
	}
	progress.loop {
		--progress-fill: var(--gc-color-focus);
	}
	progress::-webkit-progress-bar {
		background: var(--progress-track);
	}
	progress::-webkit-progress-value {
		background: var(--progress-fill);
	}
	progress::-moz-progress-bar {
		background: var(--progress-fill);
	}
</style>
