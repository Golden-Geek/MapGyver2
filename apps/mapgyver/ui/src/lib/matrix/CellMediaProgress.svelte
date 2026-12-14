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
	const playback = $derived(read('video_playing'));
	const playing = $derived(playback?.kind === 'bool' && playback.value);
	const speed = $derived(time('video_speed'));
	const loop = $derived(read('video_looping'));
	const looping = $derived(loop?.kind === 'bool' && loop.value);
	const length = $derived(active ? time('video_length_ms') : 0);
	const position = $derived(length > 0 ? Math.min(length, time('video_current_position_ms')) : 0);
	const loopProgress = $derived(length > 0 && looping ? time('video_loop_progress') : 0);
	const range = $derived(
		[
			time('video_start_ms'),
			length,
			looping,
			time('video_loop_start_ms'),
			time('video_auto_smooth_loop_ms')
		].join(':')
	);

	const nominalFeedbackMs = 100;
	const feedbackSlackMs = 40;
	const maxInterpolationMs = 250;

	function paintProgress(element: HTMLElement) {
		function sample() {
			return {
				media,
				range,
				playing,
				speed,
				position,
				loopProgress,
				receivedAt: performance.now()
			};
		}
		let previous: ReturnType<typeof sample> | undefined;
		$effect(() => {
			const current = sample();
			const interval = previous ? current.receivedAt - previous.receivedAt : 0;
			const advance = previous ? (current.position - previous.position) / current.speed : 0;
			const continuous =
				previous?.media === current.media &&
				previous.range === current.range &&
				previous.playing &&
				current.playing &&
				previous.speed === current.speed &&
				advance > 0 &&
				advance <= Math.min(maxInterpolationMs, Math.max(175, interval + feedbackSlackMs));
			// Keep moving through ordinary delivery jitter and retarget from the current
			// painted position when the next sample arrives. Stop at the sampled value.
			const duration = Math.min(
				maxInterpolationMs,
				Math.max(nominalFeedbackMs, interval, advance) + feedbackSlackMs
			);
			const motion = continuous ? `transform ${duration}ms linear` : 'none';
			element.style.setProperty('--video-motion', motion);
			element.style.setProperty(
				'--loop-motion',
				continuous && previous && current.loopProgress >= previous.loopProgress ? motion : 'none'
			);
			element.style.setProperty('--video-fill', `scaleX(${length > 0 ? position / length : 0})`);
			element.style.setProperty('--loop-fill', `scaleX(${current.loopProgress})`);
			previous = current;
		});
	}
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
	<span class="progress" use:paintProgress>
		<span class="bar">
			<progress
				aria-label="Video position"
				title={`Position ${(position / 1000).toFixed(1)} / ${(length / 1000).toFixed(1)} s`}
				max={length}
				value={position}></progress>
			<span class="fill" aria-hidden="true"></span>
		</span>
		{#if looping}
			<span class="bar loop">
				<progress
					aria-label="Loop position"
					title={`Loop ${Math.round(loopProgress * 100)}%`}
					max="1"
					value={loopProgress}></progress>
				<span class="fill" aria-hidden="true"></span>
			</span>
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
	.bar {
		--progress-fill: var(--gc-color-node-enabled);
		--progress-motion: var(--video-motion, none);
		--progress-transform: var(--video-fill, scaleX(0));
		position: relative;
		border-radius: 0.1rem;
		background: var(--gc-color-panel);
		overflow: hidden;
	}
	.bar.loop {
		--progress-fill: var(--gc-color-focus);
		--progress-motion: var(--loop-motion, none);
		--progress-transform: var(--loop-fill, scaleX(0));
	}
	progress {
		/* Keep the exact sampled value and native tooltip/accessibility semantics. */
		display: block;
		width: 100%;
		height: max(3px, 0.2rem);
		opacity: 0;
	}
	.fill {
		position: absolute;
		inset: 0;
		background: var(--progress-fill);
		transform-origin: left center;
		transform: var(--progress-transform);
		transition: var(--progress-motion);
		pointer-events: none;
	}
	.fill:dir(rtl) {
		transform-origin: right center;
	}
	@media (prefers-reduced-motion: reduce) {
		.fill {
			transition: none;
		}
	}
</style>
