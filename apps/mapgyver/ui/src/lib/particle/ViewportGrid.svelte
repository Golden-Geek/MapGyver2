<script lang="ts">
	import { fade } from 'svelte/transition';
	import { gridLines, projectGridLine, type Orbit, type View } from './geometry';

	let { orbit, view, visible }: { orbit: Orbit; view: View; visible: boolean } = $props();
	let canvas: HTMLCanvasElement = $state()!;
	let pixelRatio = $state(1);

	$effect(() => {
		const context = canvas?.getContext('2d');
		if (!context) return;
		const [width, height] = view.viewport;
		const deviceWidth = Math.ceil(width * pixelRatio);
		const deviceHeight = Math.ceil(height * pixelRatio);
		if (canvas.width !== deviceWidth) canvas.width = deviceWidth;
		if (canvas.height !== deviceHeight) canvas.height = deviceHeight;
		context.setTransform(deviceWidth / width, 0, 0, deviceHeight / height, 0, 0);
		context.clearRect(0, 0, width, height);
		context.lineWidth = 1;
		const { lines, origin, radius } = gridLines(orbit, view);
		for (const { wire, opacity } of lines) {
			const projected = projectGridLine(view, wire, origin, radius);
			if (!projected) continue;
			const {
				line: [[x1, y1], [x2, y2]],
				stops
			} = projected;
			const gradient = context.createLinearGradient(x1, y1, x2, y2);
			for (const { offset, alpha } of stops)
				gradient.addColorStop(Math.min(1, Math.max(0, offset)), `rgba(141, 166, 195, ${alpha})`);
			context.globalAlpha = opacity * 0.14;
			context.strokeStyle = gradient;
			context.beginPath();
			context.moveTo(x1, y1);
			context.lineTo(x2, y2);
			context.stroke();
		}
	});

	function fadeGrid(node: HTMLCanvasElement) {
		return fade(node, {
			duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 180
		});
	}
</script>

<svelte:window bind:devicePixelRatio={pixelRatio} />

{#if visible}
	<canvas aria-hidden="true" bind:this={canvas} class="grid-overlay" transition:fadeGrid></canvas>
{/if}

<style>
	.grid-overlay {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
</style>
