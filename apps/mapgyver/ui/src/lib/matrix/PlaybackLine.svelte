<script lang="ts">
	import { lineWeight, type PlaybackLines } from './playback-mix';
	let { lines, time }: { lines: PlaybackLines; time(): number } = $props();
</script>

<span class="playback-rail" aria-hidden="true">
	{#if lines.incoming.length}
		<span
			data-matrix-weight="incoming"
			style:transform={`scaleX(${lineWeight(lines.incoming, time())})`}></span>
	{/if}
	{#if lines.outgoing.length}
		<span
			data-matrix-weight="outgoing"
			style:transform={`scaleX(${lineWeight(lines.outgoing, time())})`}></span>
	{/if}
</span>

<style>
	.playback-rail {
		position: absolute;
		inset: auto var(--matrix-radius) var(--matrix-playback-bottom, 0.1rem);
		height: var(--matrix-playback-height);
		border-radius: 999px;
		overflow: hidden;
		pointer-events: none;
	}
	[data-matrix-weight] {
		position: absolute;
		inset: 0;
		border-radius: inherit;
		background: color-mix(in srgb, var(--gc-color-node-enabled) 75%, transparent);
		transform-origin: left center;
	}
	[data-matrix-weight='outgoing'] {
		transform-origin: right center;
	}
</style>
