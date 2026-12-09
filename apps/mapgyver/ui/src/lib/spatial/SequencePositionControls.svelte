<script lang="ts" module>
	import type { SequenceBox } from './sequence-placement';
	export type SequenceItemBox = {
		id: string;
		label: string;
		enabled: boolean;
		box: SequenceBox;
		parent: SequenceBox | null;
	};
</script>

<script lang="ts">
	import { onDestroy } from 'svelte';
	import { createViewportPointer, ViewportHandle, viewportContour } from 'golden_ui';
	import type { Extent2D } from '../media/generated/Extent2D';
	import type { Point } from '../media/generated/Point';
	import {
		boxCorners,
		boxPoint,
		editSequenceBox,
		layerSpace,
		type SequenceMode
	} from './sequence-placement';
	import { spatialOverlays, useSpatialPaint } from './native-paint';

	let {
		canvas,
		items,
		selected,
		disabled,
		select,
		commit,
		onenter
	}: {
		canvas: Extent2D;
		items: SequenceItemBox[];
		selected: string | null;
		disabled: boolean;
		select(id: string): void;
		commit(id: string, mode: SequenceMode, box: SequenceBox): Promise<void>;
		onenter(id: string): void;
	} = $props();
	let svg: SVGSVGElement;
	let ghost = $state<Point | null>(null);
	let hovered = $state<string | null>(null);
	let draft = $state<{
		item: SequenceItemBox;
		mode: SequenceMode;
		start: Point;
		box: SequenceBox;
		changed: boolean;
	} | null>(null);
	const paint = useSpatialPaint();
	const project = (item: SequenceItemBox) => layerSpace(item.parent, canvas).project;
	const displayed = $derived(
		items.map((item) => (draft?.item.id === item.id ? { ...item, box: draft.box } : item))
	);
	const current = $derived(
		displayed.find((item) => item.id === (draft?.item.id ?? selected)) ?? null
	);
	const ordered = $derived(
		current ? [...displayed.filter((item) => item.id !== current.id), current] : displayed
	);
	const handleNames = ['top left', 'top right', 'bottom right', 'bottom left'];
	const cursors = ['nwse-resize', 'nesw-resize', 'nwse-resize', 'nesw-resize'];
	const handles = $derived(current ? boxCorners(current.box).map(project(current)) : []);
	const rotateHandle = $derived(
		current ? project(current)(boxPoint(current.box, 0, -0.5 - 24 / current.box.size.height)) : null
	);
	const outline = (item: SequenceItemBox) => boxCorners(item.box).map(project(item));
	const pointer = createViewportPointer({
		canvas: () => svg,
		extent: () => canvas,
		ghost: (point) => (ghost = point),
		move(point) {
			if (!draft) return;
			const local = layerSpace(draft.item.parent, canvas).unproject(point);
			if (Math.hypot(local.x - draft.start.x, local.y - draft.start.y) < 1 && !draft.changed)
				return;
			draft.box = editSequenceBox(draft.item.box, draft.mode, draft.start, local);
			draft.changed = true;
		},
		finish() {
			const update = draft;
			if (!update?.changed) {
				draft = null;
				return;
			}
			void commit(update.item.id, update.mode, update.box).finally(() => {
				if (draft === update) draft = null;
			});
		},
		stop: () => (draft = null)
	});
	function down(event: PointerEvent, item: SequenceItemBox, mode: SequenceMode) {
		pointer.start(event, {
			selectable: true,
			editable: !disabled,
			select: () => select(item.id),
			begin(point) {
				const start = layerSpace(item.parent, canvas).unproject(point);
				draft = { item, mode, start, box: item.box, changed: false };
				return true;
			}
		});
	}
	$effect(() => {
		if (!paint) return;
		paint(
			spatialOverlays(
				canvas,
				ordered.map((item) => ({
					hit: item.id,
					points: outline(item),
					selected: current?.id === item.id,
					enabled: item.enabled,
					hovered: hovered === item.id
				})),
				rotateHandle ? [...handles, rotateHandle] : handles,
				ghost,
				[]
			)
		);
	});
	$effect(() => {
		if (draft && !items.some((item) => item.id === draft?.item.id)) pointer.cancel();
	});
	onDestroy(() => {
		pointer.cancel();
		paint?.([]);
	});
</script>

<svg
	class="sequence-controls"
	bind:this={svg}
	role="group"
	aria-label="Sequence transform controls"
	viewBox={`0 0 ${canvas.width} ${canvas.height}`}
	preserveAspectRatio="none"
	onpointermove={pointer.move}
	onpointerup={(event) => pointer.release(event)}
	onpointercancel={(event) => pointer.release(event, true)}
	onlostpointercapture={pointer.cancel}>
	{#each ordered as item (item.id)}
		<polygon
			points={outline(item)
				.map(({ x, y }) => `${x},${y}`)
				.join(' ')}
			use:viewportContour={{
				identity: item.id,
				enabled: item.enabled,
				selected: current?.id === item.id
			}}
			data-native-overlay-control=""
			data-sequence-item={item.id}
			role="button"
			tabindex="0"
			aria-label={'Move ' + item.label}
			onpointerenter={() => (hovered = item.id)}
			onpointerleave={() => (hovered = null)}
			onpointerdown={(event) => down(event, item, 'move')}
			ondblclick={() => onenter(item.id)}
			onkeydown={(event) => {
				if (event.key === 'Enter' || event.key === ' ') {
					event.preventDefault();
					select(item.id);
				}
			}} />
	{/each}
</svg>
{#if current && !disabled}
	{#each handles as point, index (index)}
		<ViewportHandle
			x={point.x / canvas.width}
			y={point.y / canvas.height}
			paint={!paint}
			label={`Resize ${current.label} ${handleNames[index]}`}
			style={`cursor: ${cursors[index]}`}
			onpointerdown={(event) => down(event, current!, { corner: index })} />
	{/each}
	{#if rotateHandle}
		<ViewportHandle
			x={rotateHandle.x / canvas.width}
			y={rotateHandle.y / canvas.height}
			paint={!paint}
			label={`Rotate ${current.label}`}
			style="cursor: crosshair"
			onpointerdown={(event) => down(event, current!, 'rotate')} />
	{/if}
{/if}

<style>
	.sequence-controls {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
		overflow: visible;
	}
	polygon {
		pointer-events: auto;
		cursor: move;
		touch-action: none;
		vector-effect: non-scaling-stroke;
	}
</style>
