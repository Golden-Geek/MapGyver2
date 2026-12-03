<script lang="ts">
	import { onDestroy } from 'svelte';
	import { ViewportHandle } from 'golden_ui';
	import { capturePreviewPointer, type OverlayPrimitive } from 'golden_video_ui';
	import { handleOverlays, overlayRem, quadOverlay } from '../preview/overlays';
	import { cropCorners } from './gesture-presentation';
	import { createDoubleClick } from './double-click';
	import type { InnerWarpEdit } from './generated/InnerWarpEdit';
	import type { Point } from './generated/Point';
	import type { SurfaceSnapshot } from './generated/SurfaceSnapshot';
	import type { SurfaceHandle, SurfacePresentation } from './surface-gesture';

	let {
		surface,
		presentation,
		inputAvailable,
		disabled,
		start,
		move,
		finish,
		stop,
		edit,
		onoverlays
	}: {
		surface: SurfaceSnapshot;
		presentation: SurfacePresentation | null;
		inputAvailable: boolean;
		disabled: boolean;
		start(handle: SurfaceHandle): boolean;
		move(point: Point): void;
		finish(): void;
		stop(): void;
		edit(edit: InnerWarpEdit): Promise<boolean>;
		onoverlays(overlays: OverlayPrimitive[]): void;
	} = $props();

	let region: HTMLDivElement;
	let placement: HTMLButtonElement;
	let selected = $state<string | null>(null);
	let press: {
		pointer: number;
		anchor: string | null;
		client: Point;
		offset: Point;
		threshold: number;
		moved: boolean;
		editing: boolean;
	} | null = null;
	const doubleClick = createDoubleClick();
	const crop = $derived(surface.definition.crop);
	const points = $derived(surface.inner_warp.custom_points);
	const anchors = $derived(
		points.map(({ id, source }) => {
			const position =
				presentation?.handle.kind === 'InnerWarpAnchor' &&
				presentation.handle.id === id &&
				presentation.reference.surface === surface.reference.surface
					? presentation.sample
					: source;
			return { id, x: crop.x + position.x * crop.width, y: crop.y + position.y * crop.height };
		})
	);
	$effect(() => {
		const rem = overlayRem();
		onoverlays([
			quadOverlay(cropCorners(surface, null), rem, {
				selected: true,
				hit: inputAvailable && !disabled ? 'warp-source-crop' : null
			}),
			...anchors.flatMap((anchor) =>
				handleOverlays(anchor, rem, selected === anchor.id, false, `anchor:${anchor.id}`)
			)
		]);
	});
	$effect(() => {
		if (!inputAvailable) cancel();
		if (selected && !points.some((point) => point.id === selected)) selected = null;
	});
	onDestroy(cancel);

	function sourcePoint(event: PointerEvent): Point | null {
		const bounds = placement.getBoundingClientRect();
		if (bounds.width <= 0 || bounds.height <= 0) return null;
		return {
			x: (event.clientX - bounds.left) / bounds.width,
			y: (event.clientY - bounds.top) / bounds.height
		};
	}
	function down(event: PointerEvent, anchor: string | null) {
		if (!inputAvailable || disabled || press || event.button !== 0 || event.defaultPrevented)
			return;
		const point = sourcePoint(event);
		if (!point) return;
		const origin = points.find((point) => point.id === anchor)?.source ?? point;
		event.preventDefault();
		event.stopPropagation();
		press = {
			pointer: event.pointerId,
			anchor,
			client: { x: event.clientX, y: event.clientY },
			offset: { x: point.x - origin.x, y: point.y - origin.y },
			threshold: overlayRem() * 0.15,
			moved: false,
			editing: false
		};
		capturePreviewPointer(region, event);
	}
	function update(event: PointerEvent) {
		if (!press || press.pointer !== event.pointerId) return;
		if (!press.moved) {
			if (
				Math.hypot(event.clientX - press.client.x, event.clientY - press.client.y) < press.threshold
			)
				return;
			press.moved = true;
			doubleClick.clear();
			if (press.anchor && !disabled) {
				press.editing = start({ kind: 'InnerWarpAnchor', id: press.anchor });
				if (press.editing) selected = press.anchor;
			}
		}
		if (!press.editing) return;
		const point = sourcePoint(event);
		if (!point) return cancel();
		// Keep the anchor within the open crop rectangle even when the pointer leaves it.
		const withinCrop = (unit: number) => Math.max(0.0001, Math.min(0.9999, unit));
		move({
			x: withinCrop(point.x - press.offset.x),
			y: withinCrop(point.y - press.offset.y)
		});
	}
	function release(event: PointerEvent) {
		if (press?.pointer !== event.pointerId) return;
		update(event);
		const previous = clearPress();
		if (!previous) return;
		if (previous.editing) finish();
		else if (!previous.moved) click(event, previous.anchor);
	}
	function click(event: PointerEvent, anchor: string | null) {
		if (disabled || !inputAvailable) return;
		selected = anchor;
		if (!doubleClick.release(anchor, event, overlayRem() * 0.4)) return;
		if (anchor) {
			void edit({ kind: 'RemovePoint', id: anchor });
			return;
		}
		const source = sourcePoint(event);
		if (source && source.x > 0 && source.x < 1 && source.y > 0 && source.y < 1)
			void edit({ kind: 'AddPoint', source });
	}
	function clearPress() {
		const previous = press;
		press = null;
		if (previous && region?.hasPointerCapture(previous.pointer))
			region.releasePointerCapture(previous.pointer);
		return previous;
	}
	function cancel() {
		doubleClick.clear();
		if (clearPress()?.editing) stop();
	}
</script>

<svelte:window
	onblur={cancel}
	onkeydown={(event) => {
		if (event.key === 'Escape' && press) {
			event.preventDefault();
			cancel();
		}
	}} />
<div
	bind:this={region}
	class="point-editor"
	role="group"
	aria-label="Source warp points"
	onpointermove={update}
	onpointerup={release}
	onpointercancel={(event) => {
		if (press?.pointer === event.pointerId) cancel();
	}}
	onlostpointercapture={(event) => {
		if (press?.pointer === event.pointerId) cancel();
	}}>
	<button
		bind:this={placement}
		class="point-placement"
		data-native-overlay-control
		data-native-hit-id="warp-source-crop"
		style:left={`${crop.x * 100}%`}
		style:top={`${crop.y * 100}%`}
		style:width={`${crop.width * 100}%`}
		style:height={`${crop.height * 100}%`}
		type="button"
		tabindex="-1"
		disabled={disabled || !inputAvailable}
		aria-label="Source warp placement area"
		title="Double-click to add a warp point"
		onpointerdown={(event) => down(event, null)}></button>
	{#each anchors as anchor, index (anchor.id)}
		<ViewportHandle
			data-native-overlay-control
			data-native-hit-id={`anchor:${anchor.id}`}
			x={anchor.x}
			y={anchor.y}
			label={`Source warp point ${index + 1}`}
			title="Drag to move. Double-click to remove."
			selected={selected === anchor.id}
			tabindex={inputAvailable ? 0 : -1}
			disabled={!inputAvailable}
			onpointerdown={(event) => down(event, anchor.id)}
			onclick={(event) => event.stopPropagation()} />
	{/each}
</div>

<style>
	.point-editor {
		position: absolute;
		inset: 0;
		pointer-events: none;
	}
	.point-placement {
		position: absolute;
		box-sizing: border-box;
		padding: 0;
		border: 1px solid #a3bfff;
		background: transparent;
		pointer-events: auto;
		touch-action: none;
		cursor: crosshair;
	}
</style>
