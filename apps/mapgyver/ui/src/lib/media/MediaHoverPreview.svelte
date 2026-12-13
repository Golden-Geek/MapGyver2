<script lang="ts">
	let {
		label,
		image,
		x,
		y
	}: { label: string; image: string | null | undefined; x: number; y: number } = $props();

	function open(element: HTMLElement) {
		element.showPopover();
	}
</script>

<div
	class="media-hover-preview"
	role="tooltip"
	popover="manual"
	use:open
	style:--pointer-x={`${x}px`}
	style:--pointer-y={`${y}px`}>
	<div class="preview-image">
		{#if image}
			<img src={image} alt="" draggable="false" />
		{:else}
			<span>{image === null ? 'Preview unavailable' : 'Loading preview…'}</span>
		{/if}
	</div>
	<div class="label">{label}</div>
</div>

<style>
	.media-hover-preview {
		--preview-width: min(20rem, calc(100vw - 1rem));
		position: fixed;
		inset: auto;
		top: clamp(
			0.5rem,
			calc(var(--pointer-y) + 1rem),
			calc(100vh - 0.5625 * var(--preview-width) - 2.5rem)
		);
		left: clamp(0.5rem, calc(var(--pointer-x) + 1rem), calc(100vw - var(--preview-width) - 0.5rem));
		width: var(--preview-width);
		box-sizing: border-box;
		margin: 0;
		padding: 0.3rem;
		border: 1px solid var(--gc-border-color, #555);
		border-radius: 0.4rem;
		background: var(--gc-color-panel, #222);
		color: var(--gc-color-text);
		box-shadow: 0 0.3rem 1rem #0008;
		pointer-events: none;
	}
	.preview-image {
		display: grid;
		place-items: center;
		aspect-ratio: 16 / 9;
		background: #141414;
	}
	.preview-image > img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}
	.label,
	.preview-image > span {
		font-size: 0.8rem;
	}
	.label {
		margin: 0.3rem 0.2rem 0.1rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
