<script lang="ts">
	import { onDestroy } from 'svelte';
	import { appState, ViewportHandle, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import { createUiEditSession, sendSetParamIntent } from 'golden_ui/store/ui-intents';
	import {
		LatestEditGesture,
		createLatestEditGestureState
	} from 'golden_ui/store/latest-edit-gesture';
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
	import { capturePreviewPointer, type OverlayPrimitive } from 'golden_video_ui';
	import { overlayRem } from '../preview/overlays';
	import { useDocumentSelection } from '../selection.svelte';
	import { cubic, oppositeTangent, segmentAt, type MaskAnchor, type XY } from './bezier-mask';
	import { createDoubleClick } from './double-click';
	import type { MaskPathEdit } from './generated/MaskPathEdit';
	import { invokeScreenEdit } from './operations';
	import { maskType } from './mask-creation';

	type MaskValue = { kind: 'vec2'; value: XY } | { kind: 'float'; value: number };
	type Tangents = { incoming: XY; outgoing: XY; linked: boolean };
	type TangentHandle = {
		point: string;
		side: 'incoming' | 'outgoing';
		parameters: { [K in keyof Tangents]: number };
		original: Tangents;
	};
	type Handle = {
		id: number;
		uuid: string;
		point?: string;
		tangent?: TangentHandle;
		label: string;
		position: XY;
		value(point: XY): MaskValue;
	};
	let {
		owner,
		extent,
		showMasks,
		enabled,
		inputAvailable,
		onoverlays
	}: {
		owner: string;
		extent: { width: number; height: number } | null;
		showMasks: boolean;
		enabled: boolean;
		inputAvailable: boolean;
		onoverlays(overlays: OverlayPrimitive[]): void;
	} = $props();
	const session = $derived(appState.session);
	const nodes = $derived(session?.graph.state.nodesById);
	const ownerNode = $derived(nodes?.getByUuid(owner));
	const selected = $derived(session?.selectedNodeUuid);
	const selection = useDocumentSelection();
	const panel = usePanelVisibility();
	const pointType = 'mapgyver.screen.mask.point';
	const currentMask = $derived.by(() => {
		const node = selected ? nodes?.getByUuid(selected) : undefined;
		const parents = session?.graph.state.parentById;
		const owner = node?.node_type === pointType ? parents?.get(node.node_id) : undefined;
		const mask = owner === undefined ? node : nodes?.get(owner);
		return mask?.node_type === maskType && parents?.get(mask.node_id) === ownerNode?.node_id
			? mask
			: null;
	});
	const scale = $derived.by<XY>(() => {
		const { width, height } = extent ?? { width: 1920, height: 1080 };
		const shorter = Math.min(width, height);
		return [shorter / width, shorter / height];
	});

	let canvas: SVGSVGElement;
	type MaskParameter = { id: number; uuid: string; project: number | null; owner: string };
	type Sample = { value: MaskValue } | { tangents: Tangents };
	const doubleClick = createDoubleClick();
	let bodyPress: { pointer: number; mask: string; client: XY } | null = null;
	let pathBusy = $state(false);
	let pathError = $state('');
	let drag = $state.raw<{
		pointer: number;
		handle: Handle;
		reference: MaskParameter;
		owner: string;
		session: WorkbenchSession;
		start: XY;
		offset: XY;
		original: MaskValue;
		unlinkAtStart: boolean;
		tangents?: Tangents;
	} | null>(null);
	let draft = $state.raw(new Map<number, MaskValue | { kind: 'bool'; value: boolean }>());
	const gestureState = $state(createLatestEditGestureState());
	const gesture = new LatestEditGesture<WorkbenchSession, MaskParameter, Handle, Sample, void>(
		() => session ?? null,
		gestureState,
		{
			group: (host) => createUiEditSession('Edit Mask Geometry', 'mask-geometry', host),
			move: async (host, parameter, handle, sample) => {
				if (host.projectGeneration !== parameter.project || !writable(host, parameter))
					throw new Error('Mask parameter is no longer editable');
				if ('tangents' in sample && handle.tangent) {
					await invokeScreenEdit(host, {
						kind: 'EditMaskPath',
						mask: parameter.owner,
						edit: { kind: 'SetTangents', point: handle.tangent.point, ...sample.tangents }
					});
				} else if (
					'value' in sample &&
					!(await sendSetParamIntent(parameter.id, sample.value, 'Coalesce'))
				)
					throw new Error('Could not change mask geometry');
			},
			accepted: () => {},
			active: () => {},
			finished: () => {},
			present: (sample) => {
				const next: typeof draft = new Map();
				if (sample && 'value' in sample.sample) next.set(sample.reference.id, sample.sample.value);
				const ids = sample?.handle.tangent?.parameters;
				if (ids && sample && 'tangents' in sample.sample) {
					const { incoming, outgoing, linked } = sample.sample.tangents;
					next.set(ids.incoming, { kind: 'vec2', value: incoming });
					next.set(ids.outgoing, { kind: 'vec2', value: outgoing });
					next.set(ids.linked, { kind: 'bool', value: linked });
				}
				draft = next;
			}
		}
	);
	function writable(host: WorkbenchSession, parameter: MaskParameter) {
		const node = host.graph.state.nodesById.get(parameter.id);
		return (
			node?.uuid === parameter.uuid &&
			node.meta.enabled &&
			node.data.kind === 'parameter' &&
			!node.data.param.read_only &&
			node.data.param.control.mode === 'manual'
		);
	}
	$effect(() => {
		gesture.observe();
		if (
			drag &&
			(!panel.visible ||
				!inputAvailable ||
				currentMask?.uuid !== drag.owner ||
				session !== drag.session ||
				session.projectGeneration !== drag.reference.project ||
				!writable(drag.session, drag.reference))
		)
			cancel();
	});
	onDestroy(() => gesture.dispose());
	const children = (node: UiNodeDto | undefined) =>
		(node?.children ?? []).flatMap((id) => {
			const child = nodes?.get(id);
			return child ? [child] : [];
		});
	const params = (node: UiNodeDto) =>
		children(children(node).find((child) => child.decl_id === 'parameters'));
	const valueOf = (node: UiNodeDto) =>
		draft.get(node.node_id) ??
		session?.editOperations.get(node.node_id, node.uuid) ??
		session?.graph.state.paramsById.get(node.node_id)?.value;
	const add = (a: XY, b: XY): XY => [a[0] + b[0], a[1] + b[1]];
	const offset = (a: XY, b: XY): XY => [a[0] - b[0], a[1] - b[1]];
	const bound = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
	const vec = (point: XY): ReturnType<Handle['value']> => ({
		kind: 'vec2',
		value: [bound(point[0], -8, 8), bound(point[1], -8, 8)]
	});

	function guide(node: UiNodeDto) {
		const parameters = params(node);
		const field = (name: string) =>
			parameters.find((parameter) => parameter.decl_id === `parameters/${name}`);
		const shape = field('shape');
		const reverse = field('reverse');
		const shapeValue = shape && valueOf(shape);
		const reverseValue = reverse && valueOf(reverse);
		const mode = shapeValue?.kind === 'enum' ? shapeValue.value : 'Rectangle';
		const inverted = reverseValue?.kind === 'bool' && reverseValue.value;
		const handles: Handle[] = [];
		const lines: XY[][] = [];
		let points: XY[] = [];
		let active = selected === node.uuid;
		const handle = (
			parameter: UiNodeDto,
			label: string,
			position: XY,
			value = vec,
			point?: string,
			tangent?: TangentHandle
		) =>
			handles.push({
				id: parameter.node_id,
				uuid: parameter.uuid,
				label,
				position,
				value,
				point,
				tangent
			});
		const vector = (parameter?: UiNodeDto): XY | null => {
			const value = parameter && valueOf(parameter);
			return value?.kind === 'vec2' ? value.value : null;
		};
		let path = '';
		let anchors: MaskAnchor[] = [];
		if (mode === 'Bezier') {
			anchors = children(node)
				.filter((point) => point.node_type === pointType)
				.slice(0, 32)
				.flatMap((point, index) => {
					const [anchor, incoming, outgoing, linked] = [
						'anchor',
						'incoming',
						'outgoing',
						'linked'
					].map((name) =>
						params(point).find((parameter) => parameter.decl_id === `parameters/${name}`)
					);
					const a = vector(anchor),
						i = vector(incoming),
						o = vector(outgoing);
					if (!anchor || !incoming || !outgoing || !a || !i || !o) return [];
					const left = add(a, i),
						right = add(a, o);
					active ||= selected === point.uuid;
					if (selected === point.uuid) {
						lines.push([left, a, right]);
						const linkValue = linked && valueOf(linked);
						const tangent = linked && {
							point: point.uuid,
							parameters: {
								incoming: incoming.node_id,
								outgoing: outgoing.node_id,
								linked: linked.node_id
							},
							original: {
								incoming: i,
								outgoing: o,
								linked: linkValue?.kind !== 'bool' || linkValue.value
							}
						};
						handle(
							incoming,
							'Incoming Bézier handle',
							left,
							(point) => vec(offset(point, a)),
							undefined,
							tangent && { ...tangent, side: 'incoming' }
						);
						handle(
							outgoing,
							'Outgoing Bézier handle',
							right,
							(point) => vec(offset(point, a)),
							undefined,
							tangent && { ...tangent, side: 'outgoing' }
						);
					}
					handle(anchor, `Bézier anchor ${index + 1}`, a, vec, point.uuid);
					return [{ id: point.uuid, a, left, right }];
				});
			const steps = Math.max(3, Math.floor(120 / Math.max(1, anchors.length)));
			if (anchors.length >= 2) {
				path = `M${anchors[0].a.join(' ')}`;
				for (const [index, a] of anchors.entries()) {
					const b = anchors[(index + 1) % anchors.length];
					path += ` C${a.right.join(' ')} ${b.left.join(' ')} ${b.a.join(' ')}`;
					for (let step = 0; step < steps; step++) points.push(cubic(a, b, step / steps));
				}
				path += ' Z';
			}
		} else {
			const center = field('center'),
				position = vector(center),
				rotation = field('rotation');
			const rotationValue = rotation && valueOf(rotation);
			if (center && position) {
				handle(center, 'Mask center', position);
				const angle = rotationValue?.kind === 'float' ? rotationValue.value : 0;
				const sin = Math.sin((angle * Math.PI) / 180),
					cos = Math.cos((angle * Math.PI) / 180);
				// Rotate in pixels of the owning coordinate space.
				const screenPoint = ([x, y]: XY): XY =>
					add(position, [(x * cos - y * sin) * scale[0], (x * sin + y * cos) * scale[1]]);
				const screenOffset = (point: XY): XY => [
					(point[0] - position[0]) / scale[0],
					(point[1] - position[1]) / scale[1]
				];
				const localPoint = (point: XY): XY => {
					const [x, y] = screenOffset(point);
					return [x * cos + y * sin, -x * sin + y * cos];
				};
				let top: number | null = null;
				if (mode === 'Circle') {
					const radius = field('radius'),
						axes = field('ellipse_scale'),
						factors = vector(axes);
					const value = radius && valueOf(radius);
					if (axes && factors && value?.kind === 'float') {
						const base = value.value;
						const [x, y] = factors.map((factor) => base * factor);
						top = y;
						points = Array.from({ length: 96 }, (_, step) => {
							const a = (step * Math.PI) / 48;
							return screenPoint([Math.cos(a) * x, Math.sin(a) * y]);
						});
						const factor = (sample: number) => bound(sample / base, 0.001, 64);
						handle(axes, 'Ellipse scale X', screenPoint([x, 0]), (point) => ({
							kind: 'vec2',
							value: [factor(localPoint(point)[0]), factors[1]]
						}));
						handle(axes, 'Ellipse scale Y', screenPoint([0, y]), (point) => ({
							kind: 'vec2',
							value: [factors[0], factor(localPoint(point)[1])]
						}));
					}
				} else {
					const size = field('size'),
						dimensions = vector(size);
					if (size && dimensions) {
						const x = dimensions[0] / (2 * scale[0]),
							y = dimensions[1] / (2 * scale[1]);
						top = y;
						points = [
							screenPoint([-x, -y]),
							screenPoint([x, -y]),
							screenPoint([x, y]),
							screenPoint([-x, y])
						];
						handle(size, 'Mask size', points[2], (point) => {
							const [x, y] = localPoint(point);
							return {
								kind: 'vec2',
								value: [
									bound(2 * Math.abs(x) * scale[0], 0.0001, 8),
									bound(2 * Math.abs(y) * scale[1], 0.0001, 8)
								]
							};
						});
					}
				}
				if (rotation && top !== null) {
					const knob = screenPoint([0, -top - 0.06]);
					lines.push([screenPoint([0, -top]), knob]);
					handle(rotation, 'Mask rotation', knob, (point) => {
						const [x, y] = screenOffset(point);
						const next = (Math.atan2(x, -y) * 180) / Math.PI;
						return { kind: 'float', value: next };
					});
				}
			}
		}
		const visible = active || showMasks;
		const outline =
			path || (points.length ? `M${points.map((point) => point.join(' ')).join(' L')} Z` : '');
		return {
			id: node.uuid,
			label: node.meta.label,
			anchors,
			points,
			path,
			outline,
			active,
			visible,
			inverted,
			handles,
			lines
		};
	}

	const guides = $derived(
		children(ownerNode)
			.filter(
				(node) =>
					node.node_type === maskType && (node.meta.enabled || node.uuid === currentMask?.uuid)
			)
			.slice(0, 128)
			.reverse()
			.map(guide)
	);
	const active = $derived(guides.find((guide) => guide.active));
	const pointsAttribute = (points: XY[]) => points.map((point) => point.join(',')).join(' ');
	const guidesOverlays = $derived.by(() => {
		const rem = overlayRem();
		const yellow: [number, number, number, number] = [1, 0.84, 0.2, 1];
		return guides.flatMap(({ id, points, inverted, active, visible }): OverlayPrimitive[] =>
			points.length >= 3 && (visible || inputAvailable)
				? [
						{
							shape: {
								kind: 'Path',
								points,
								closed: true
							},
							hit: enabled ? `mask-body:${id}` : null,
							fill: [0, 0, 0, 0],
							stroke: visible ? yellow : [0, 0, 0, 0],
							width: (visible ? (active ? 0.13 : 0.1) : 0.55) * rem,
							dash: visible && inverted ? [0.35 * rem, 0.22 * rem] : null
						}
					]
				: []
		);
	});
	$effect(() => {
		const rem = overlayRem();
		const yellow: [number, number, number, number] = [1, 0.84, 0.2, 1];
		onoverlays([
			...guidesOverlays,
			...(active?.lines ?? []).map((points): OverlayPrimitive => ({
				shape: { kind: 'Path', points, closed: false },
				hit: null,
				fill: [0, 0, 0, 0],
				stroke: yellow,
				width: rem * 0.07,
				dash: null
			})),
			...(active?.handles ?? []).map(({ id, label, position }): OverlayPrimitive => ({
				shape: { kind: 'Circle', center: position, radius: rem * 0.26 },
				hit: enabled ? `mask:${id}:${label}` : null,
				fill: yellow,
				stroke: [0.16, 0.12, 0.02, 1],
				width: rem * 0.08,
				dash: null
			}))
		]);
	});
	onDestroy(() => onoverlays([]));

	function canvasPoint(event: PointerEvent): [XY, XY] | null {
		const { left, top, width, height } = canvas.getBoundingClientRect();
		return width > 0 && height > 0
			? [
					[(event.clientX - left) / width, (event.clientY - top) / height],
					[event.clientX, event.clientY]
				]
			: null;
	}
	function start(event: PointerEvent, handle: Handle) {
		if (
			!enabled ||
			pathBusy ||
			!session ||
			session.hasActiveEditSession ||
			drag ||
			gestureState.active ||
			!currentMask ||
			event.button !== 0 ||
			event.defaultPrevented
		)
			return;
		const origin = canvasPoint(event);
		const reference = {
			id: handle.id,
			uuid: handle.uuid,
			project: session.projectGeneration,
			owner: currentMask.uuid
		};
		const node = nodes?.get(handle.id);
		const original = node && valueOf(node);
		if (
			!origin ||
			!writable(session, reference) ||
			(original?.kind !== 'vec2' && original?.kind !== 'float')
		)
			return;
		event.preventDefault();
		event.stopPropagation();
		capturePreviewPointer(canvas, event);
		drag = {
			pointer: event.pointerId,
			handle,
			reference,
			owner: currentMask.uuid,
			session,
			start: origin[1],
			offset: offset(handle.position, origin[0]),
			original,
			unlinkAtStart: event.shiftKey
		};
	}
	function move(event: PointerEvent) {
		if (drag?.pointer !== event.pointerId) return;
		const point = canvasPoint(event);
		if (!point) return;
		if (!gestureState.active) {
			const [x, y] = offset(point[1], drag.start);
			if (Math.hypot(x, y) < 2 || !gesture.start(drag.reference, drag.handle)) return;
			doubleClick.clear();
		}
		const value = drag.handle.value(add(point[0], drag.offset));
		const tangent = drag.handle.tangent;
		if (tangent && value.kind === 'vec2') {
			const previous = drag.tangents ?? tangent.original;
			const linked = previous.linked && !drag.unlinkAtStart && !event.shiftKey;
			drag.tangents = tangentSample(
				tangent.side,
				linked ? tangent.original : previous,
				value.value,
				linked
			);
			gesture.move({ tangents: drag.tangents });
		} else gesture.move({ value });
	}
	function tangentSample(
		side: TangentHandle['side'],
		original: Tangents,
		value: XY,
		linked: boolean
	): Tangents {
		const opposite = side === 'incoming' ? 'outgoing' : 'incoming';
		return {
			...original,
			linked,
			[side]: value,
			[opposite]: linked ? oppositeTangent(value, original[opposite]) : original[opposite]
		};
	}
	function release(pointer: number) {
		if (canvas.hasPointerCapture(pointer)) canvas.releasePointerCapture(pointer);
	}
	function cancel(event?: Event) {
		if (bodyPress && (!(event instanceof PointerEvent) || event.pointerId === bodyPress.pointer)) {
			const pointer = bodyPress.pointer;
			bodyPress = null;
			release(pointer);
			doubleClick.clear();
		}
		if (!drag || (event instanceof PointerEvent && event.pointerId !== drag.pointer)) return;
		const previous = drag;
		drag = null;
		doubleClick.clear();
		if (
			gestureState.active &&
			session === previous.session &&
			session.projectGeneration === previous.reference.project &&
			writable(session, previous.reference)
		) {
			gesture.move(
				previous.handle.tangent
					? { tangents: previous.handle.tangent.original }
					: { value: previous.original }
			);
			gesture.finish();
		} else gesture.stop();
		release(previous.pointer);
	}
	function finish(event: PointerEvent) {
		if (bodyPress?.pointer === event.pointerId) {
			const { mask, client } = bodyPress;
			bodyPress = null;
			release(event.pointerId);
			const tolerance = overlayRem() * 0.5;
			if (Math.hypot(event.clientX - client[0], event.clientY - client[1]) > tolerance) {
				doubleClick.clear();
				return;
			}
			const guide = guides.find((entry) => entry.id === mask);
			if (!guide || guide.anchors.length < 2 || guide.anchors.length >= 32) return;
			if (doubleClick.release(mask, event, tolerance)) {
				const origin = canvasPoint(event);
				const { width, height } = canvas.getBoundingClientRect();
				const segment = origin && segmentAt(guide.anchors, origin[0], [width, height], tolerance);
				if (segment) void editPath(mask, { kind: 'Insert', ...segment });
			}
			return;
		}
		if (drag?.pointer !== event.pointerId) return;
		move(event);
		const { handle, owner } = drag;
		drag = null;
		if (gestureState.active) gesture.finish();
		release(event.pointerId);
		if (gestureState.active) return;
		if (handle.point) {
			selection?.select(handle.point);
			if (
				doubleClick.release(handle.uuid, event, overlayRem() * 0.5) &&
				(active?.anchors.length ?? 0) > 2
			)
				void editPath(owner, { kind: 'Remove', point: handle.point });
		} else if (handle.tangent && doubleClick.release(handle.uuid, event, overlayRem() * 0.5)) {
			const tangent = handle.tangent;
			void editPath(owner, {
				kind: 'SetTangents',
				point: tangent.point,
				...tangentSample(tangent.side, tangent.original, tangent.original[tangent.side], true)
			});
		}
	}
	async function editPath(mask: string, edit: MaskPathEdit) {
		if (!session || session.hasActiveEditSession || pathBusy) return;
		const select = selection?.capture();
		pathBusy = true;
		pathError = '';
		try {
			const result = await invokeScreenEdit(session, { kind: 'EditMaskPath', mask, edit });
			if (result.kind === 'MaskPointCreated') select?.(result.point);
			else if (edit.kind === 'Remove') select?.(mask);
		} catch (error) {
			pathError = String(error);
		} finally {
			pathBusy = false;
		}
	}
	function selectMask(event: Event, id: string) {
		event.preventDefault();
		event.stopPropagation();
		if (enabled && !gestureState.active && !pathBusy && selected !== id) selection?.select(id);
	}
	function pressMask(event: PointerEvent, id: string, bezier: boolean) {
		if (
			event.button !== 0 ||
			event.defaultPrevented ||
			!enabled ||
			session?.hasActiveEditSession ||
			pathBusy ||
			drag ||
			bodyPress ||
			gestureState.active
		)
			return;
		selectMask(event, id);
		if (!bezier) {
			doubleClick.clear();
			return;
		}
		bodyPress = { pointer: event.pointerId, mask: id, client: [event.clientX, event.clientY] };
		capturePreviewPointer(canvas, event);
	}
</script>

<svelte:window
	onblur={cancel}
	onkeydown={(event) => {
		if (event.key === 'Escape' && (drag || bodyPress)) {
			cancel();
			event.preventDefault();
		}
	}} />

<svg
	class="mask-guides"
	data-native-overlay-control
	bind:this={canvas}
	viewBox="0 0 1 1"
	preserveAspectRatio="none"
	role="group"
	aria-label="Mask mapping controls"
	onpointermove={move}
	onpointerup={finish}
	onpointercancel={cancel}
	onlostpointercapture={cancel}>
	{#each guides as guide (guide.id)}
		{#if guide.outline}
			{#if guide.visible && guide.path}
				<path data-mask-guide={guide.id} class:inverted={guide.inverted} d={guide.path} />
			{:else if guide.visible}
				<polygon
					data-mask-guide={guide.id}
					class:inverted={guide.inverted}
					points={pointsAttribute(guide.points)} />
			{/if}
			<path
				class="mask-hit"
				d={guide.outline}
				data-native-hit-id={`mask-body:${guide.id}`}
				role="button"
				tabindex={enabled ? 0 : -1}
				aria-label={`Select ${guide.label}`}
				aria-disabled={!enabled}
				onpointerdown={(event) => pressMask(event, guide.id, !!guide.anchors.length)}
				onclick={(event) => {
					event.stopPropagation();
					if (event.detail === 0) selectMask(event, guide.id);
				}}
				onkeydown={(event) => {
					if (event.key === 'Enter' || event.key === ' ') selectMask(event, guide.id);
				}} />
		{/if}
	{/each}
	{#each active?.lines ?? [] as line}
		<polyline points={pointsAttribute(line)} />
	{/each}
</svg>
{#each active?.handles ?? [] as handle (handle.label)}
	<ViewportHandle
		data-native-overlay-control
		data-native-hit-id={`mask:${handle.id}:${handle.label}`}
		x={handle.position[0]}
		y={handle.position[1]}
		label={handle.label}
		title={handle.tangent
			? 'Drag tangents. Shift-drag to unlink. Double-click to relink.'
			: handle.point
				? 'Drag anchor. Double-click to remove.'
				: 'Drag to edit. Use the Inspector to enter values.'}
		tabindex={enabled ? 0 : -1}
		disabled={!enabled}
		onpointerdown={(event) => start(event, handle)}
		onclick={(event) => {
			event.stopPropagation();
			if (enabled && event.detail === 0 && handle.point) selection?.select(handle.point);
		}} />
{/each}
{#if gestureState.error || pathError}<span class="mask-error" role="alert"
		>{gestureState.error || pathError}</span
	>{/if}

<style>
	.mask-guides {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		overflow: visible;
		pointer-events: none;
	}
	.mask-guides :is(path, polygon, polyline) {
		fill: none;
		stroke: #ffd633;
		stroke-width: 1.6;
		vector-effect: non-scaling-stroke;
	}
	.mask-guides .mask-hit {
		stroke: transparent;
		stroke-width: 10;
		fill-rule: evenodd;
		cursor: pointer;
		fill: transparent;
		pointer-events: all;
	}
	.mask-guides .mask-hit[aria-disabled='true'] {
		pointer-events: none;
	}
	.mask-guides .mask-hit:focus-visible {
		stroke: #ffd633;
		stroke-width: 2;
	}
	.mask-guides .inverted {
		stroke-dasharray: 6 4;
	}
	.mask-guides polyline {
		stroke-width: 1;
	}
	.mask-error {
		position: absolute;
		bottom: 0;
		left: 0;
		background: var(--gc-color-background);
		color: var(--gc-color-warning);
	}
</style>
