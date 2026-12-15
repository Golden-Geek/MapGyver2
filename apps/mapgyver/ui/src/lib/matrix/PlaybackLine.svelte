<script lang="ts">
	import { lineWeight, type PlaybackLines } from './playback-mix';
	let {
		lines,
		time,
		column = false
	}: { lines: PlaybackLines | undefined; time(): number; column?: boolean } = $props();

	function paint(element: HTMLElement) {
		$effect(() => {
			// Keep the last shape while the Column line fades out after a cut.
			if (!lines) return;
			const now = time();
			element.style.setProperty('--incoming', String(lineWeight(lines.incoming, now)));
			element.style.setProperty('--outgoing', String(lineWeight(lines.outgoing, now)));
		});
	}
</script>

<span
	class={column ? 'column-playback' : 'playback-rail'}
	class:visible={lines !== undefined}
	aria-hidden="true"
	use:paint>
	<span data-matrix-weight="incoming"></span>
	<span data-matrix-weight="outgoing"></span>
</span>

<style>
	.playback-rail,
	.column-playback {
		position: absolute;
		overflow: hidden;
		pointer-events: none;
	}
	.playback-rail {
		inset: auto var(--matrix-radius) var(--matrix-playback-bottom, 0.1rem);
		height: var(--matrix-playback-height);
		border-radius: 999px;
	}
	.column-playback {
		inset: 0;
		border-radius: inherit;
		opacity: 0;
		transition: opacity 140ms ease;
	}
	.column-playback.visible {
		opacity: 1;
	}
	[data-matrix-weight] {
		position: absolute;
		inset: 0;
		border-radius: inherit;
		background: color-mix(in srgb, var(--gc-color-node-enabled) 75%, transparent);
		transform: scaleX(var(--incoming, 0));
		transform-origin: left center;
	}
	[data-matrix-weight='outgoing'] {
		transform: scaleX(var(--outgoing, 0));
		transform-origin: right center;
	}
	.column-playback [data-matrix-weight] {
		inset-block-start: auto;
		height: 0.2rem;
		border-radius: 0;
		background: var(--gc-color-node-inactive);
	}
	@media (prefers-reduced-motion: reduce) {
		.column-playback {
			transition: none;
		}
	}
</style>
