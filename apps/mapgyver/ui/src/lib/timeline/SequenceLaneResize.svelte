<script lang="ts">
	let {
		label,
		height,
		minimum = 32,
		resizing = $bindable(false),
		onresize
	}: {
		label: string;
		height: number;
		minimum?: number;
		resizing?: boolean;
		onresize: (height: number) => void;
	} = $props();
	const maximum = 800;
	let drag: { id: number; y: number; height: number } | null = null;
	const resize = (next: number) => onresize(Math.round(Math.max(minimum, Math.min(maximum, next))));

	function start(event: PointerEvent) {
		if (event.button !== 0 || drag) return;
		(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
		drag = { id: event.pointerId, y: event.clientY, height };
		resizing = true;
		event.preventDefault();
	}
	function move(event: PointerEvent) {
		if (drag?.id === event.pointerId) resize(drag.height + event.clientY - drag.y);
	}
	function finish(event: PointerEvent) {
		if (drag?.id !== event.pointerId) return;
		drag = null;
		resizing = false;
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="resize"
	class:resizing
	role="separator"
	aria-orientation="horizontal"
	aria-label={label}
	aria-valuemin={minimum}
	aria-valuemax={maximum}
	aria-valuenow={height}
	tabindex="0"
	onpointerdown={start}
	onpointermove={move}
	onpointerup={(event) => {
		move(event);
		finish(event);
	}}
	onlostpointercapture={finish}
	onpointercancel={(event) => {
		if (drag?.id === event.pointerId) resize(drag.height);
		finish(event);
	}}
	onkeydown={(event) => {
		if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
		event.preventDefault();
		event.stopPropagation();
		resize(height + (event.key === 'ArrowDown' ? 8 : -8));
	}}>
</div>

<style>
	.resize {
		position: absolute;
		z-index: 2;
		inset: auto 0 -1px;
		height: 5px;
		cursor: ns-resize;
		touch-action: none;
	}
	.resize::after {
		content: '';
		position: absolute;
		inset: auto 3px 0 calc(var(--row-inset) + 3px);
		height: 3px;
		border-radius: 3px;
		background: #b6c4ce8c;
		box-shadow: 0 1px 5px #0005;
		opacity: 0;
		transform: scaleY(0.33);
		transition:
			opacity 115ms ease-out,
			transform 115ms ease-out;
		pointer-events: none;
	}
	.resize:is(:hover, :focus-visible, .resizing)::after {
		opacity: 1;
		transform: scaleY(1);
	}
	.resize:focus-visible::after {
		background: var(--accent-color, #e4ab59);
	}
	@media (prefers-reduced-motion: reduce) {
		.resize::after {
			transition: none;
		}
	}
</style>
