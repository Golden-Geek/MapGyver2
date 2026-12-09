<script lang="ts">
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
	import type { WorkbenchSession } from 'golden_ui';
	import type { BlockTiming, TimeView } from 'golden_timeline_ui';
	import { invokeMediaEdit } from '../media/operations';
	import type { MediaEditResult } from '../media/generated/MediaEditResult';

	let {
		session,
		block,
		file,
		timing,
		view,
		width
	}: {
		session: WorkbenchSession;
		block: string;
		file: string;
		timing: BlockTiming;
		view: TimeView;
		width: number;
	} = $props();
	type Waveform = Extract<MediaEditResult, { kind: 'SequenceWaveform' }>;
	const panel = usePanelVisibility();
	let visible = $state(false);
	let observation = $state<{ key: string; waveform: Waveform }>();
	const key = $derived(JSON.stringify([session.projectGeneration, file]));

	function observe(element: HTMLElement) {
		const observer = new IntersectionObserver(([entry]) => (visible = entry.isIntersecting));
		observer.observe(element);
		return { destroy: () => observer.disconnect() };
	}

	$effect(() => {
		const source = key;
		if (
			!file ||
			!visible ||
			!panel.visible ||
			session.status !== 'connected' ||
			observation?.key === source
		)
			return;
		let disposed = false;
		let timer: ReturnType<typeof setTimeout>;
		async function inspect() {
			try {
				const result = await invokeMediaEdit(session, { kind: 'InspectSequenceWaveform', block });
				if (disposed || source !== key || result.kind !== 'SequenceWaveform') return;
				if (result.pending) timer = setTimeout(inspect, 350);
				else observation = { key: source, waveform: result };
			} catch {
				// A disconnected or replaced project will trigger a fresh inspection.
			}
		}
		timer = setTimeout(inspect, 170);
		return () => {
			disposed = true;
			clearTimeout(timer);
		};
	});

	const path = $derived.by(() => {
		const waveform = observation?.key === key ? observation.waveform : undefined;
		if (!waveform?.peaks.length || timing.length <= 0 || width <= 0) return '';
		const { peaks, bin_ms } = waveform;
		const from = Math.max(0, view.start - timing.start);
		const to = Math.min(timing.length, view.end - timing.start);
		if (to <= from) return '';
		const pixels = ((to - from) / (view.end - view.start)) * width;
		const count = Math.max(1, Math.min(2048, Math.ceil(pixels / 1.5)));
		let path = '';
		for (let i = 0; i < count; i++) {
			const start = from + ((to - from) * i) / count;
			const end = from + ((to - from) * (i + 1)) / count;
			const first = Math.max(0, Math.floor((timing.offset + start) / bin_ms));
			const last = Math.min(peaks.length, Math.ceil((timing.offset + end) / bin_ms));
			let low = 0;
			let high = 0;
			for (let j = first; j < last; j++) {
				low = Math.min(low, peaks[j][0]);
				high = Math.max(high, peaks[j][1]);
			}
			if (low === high) continue;
			const x = (100 * ((start + end) / 2)) / timing.length;
			path += `M${x.toFixed(5)} ${(50 - high * 48).toFixed(2)}V${(50 - low * 48).toFixed(2)}`;
		}
		return path;
	});
</script>

<div class="waveform" use:observe aria-hidden="true">
	{#if observation?.key === key && observation.waveform.peaks.length}
		<svg data-sequence-waveform viewBox="0 0 100 100" preserveAspectRatio="none">
			<path class="baseline" d="M0 50H100" vector-effect="non-scaling-stroke" />
			<path d={path} vector-effect="non-scaling-stroke" />
		</svg>
	{/if}
</div>

<style>
	.waveform {
		position: absolute;
		inset: min(20px, 42%) 0 3px;
		pointer-events: none;
	}
	svg {
		display: block;
		width: 100%;
		height: 100%;
		fill: none;
		stroke: #9dc2d9;
		stroke-width: 1.25px;
	}
	.baseline {
		opacity: 0.27;
	}
</style>
