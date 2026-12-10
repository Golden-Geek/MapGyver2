<script lang="ts">
	import { onDestroy } from 'svelte';
	import {
		appState,
		IconButton,
		type ParamValue,
		type UiNodeDto,
		type WorkbenchSession
	} from 'golden_ui';
	import { hasDesktopHost, hasNativePresentation } from 'golden_ui/host/desktop';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
	import frameIcon from 'golden_ui/style/icons/viewport/frame.svg';
	import { createEditSession } from 'golden_ui/store/session/edit-session';
	import {
		LatestEditGesture,
		createLatestEditGestureState
	} from 'golden_ui/store/latest-edit-gesture';
	import { VideoPreview } from 'golden_video_ui';
	import { usePreview } from '../preview/context.svelte';
	import { useViewSource } from '../preview/view-source.svelte';
	import { createParticleCamera, viewIdentity } from './portable-camera';
	import PreviewMessage from '../preview/PreviewMessage.svelte';
	import BehaviorEditor from './BehaviorEditor.svelte';
	import { spatialDrag } from './drag';
	import {
		camera,
		clamp,
		frame,
		height,
		home,
		plus,
		project,
		rasterParameters,
		scale,
		segment,
		width,
		worldPerPixel,
		type Orbit,
		type V2
	} from './geometry';
	import {
		children,
		behaviorDefinitionType,
		behaviorInstanceType,
		colorFor,
		finalChannel,
		framingRadius,
		handles,
		objectFor,
		shapeWires,
		type Handle,
		type SpatialObject,
		type Wire
	} from './scene';
	let { session, media, scene }: { session: WorkbenchSession; media: UiNodeDto; scene: UiNodeDto } =
		$props();
	let aperture: HTMLDivElement = $state()!;
	let orbit = $state<Orbit>(home());
	let showGuides = $state(true);
	const view = $derived(camera(orbit));
	const parameters = $derived(rasterParameters(view));
	const native = hasNativePresentation();
	const desktop = hasDesktopHost();
	const canNavigate = native || desktop;
	const viewId = viewIdentity();
	const portable = createParticleCamera(viewId);
	const owner = usePreview();
	const channel = $derived(finalChannel(session, media));
	const video = useViewSource(() =>
		channel
			? native
				? { kind: 'ParticleView', reference: channel }
				: { kind: 'BrowserParticleView', reference: channel, view: viewId }
			: null
	);
	const outputExtent = useViewSource(() =>
		channel ? { kind: 'Channel', reference: channel } : null
	);
	const aspect = $derived(
		native && outputExtent.extent
			? outputExtent.extent.width / outputExtent.extent.height
			: width / height
	);
	let portableDiagnostics = $state<string | null>(null);
	$effect(() => {
		if (!native && desktop && channel && session.projectGeneration != null) {
			portable.update(session.projectGeneration, channel, parameters);
		}
	});
	$effect(() => {
		const reference = channel;
		const generation = session.projectGeneration;
		portableDiagnostics = null;
		if (!native && desktop && reference && generation != null)
			return portable.observe(generation, reference, (message) => (portableDiagnostics = message));
	});
	const objects = $derived.by(() => {
		const result: SpatialObject[] = [];
		let directions = 0;
		for (const node of children(session, scene)) {
			const object = objectFor(session, node, directions);
			if (object) {
				result.push(object);
				if (object.kind === 'directional') directions++;
			}
		}
		return result;
	});
	const selection = $derived.by(() => {
		let id = session.selectedNodeId;
		while (id != null && id !== scene.node_id) {
			const found = objects.find((object) => object.node.node_id === id);
			if (found) return found;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return null;
	});
	const behaviorItems = $derived(
		children(session, scene).filter(
			(node) =>
				node.node_type === behaviorDefinitionType ||
				(node.node_type === behaviorInstanceType &&
					!objects.some(({ node: object }) => object.uuid === node.uuid))
		)
	);
	const definition = $derived.by(() => {
		let id = session.selectedNodeId;
		while (id != null && id !== scene.node_id) {
			const found = behaviorItems.find(
				(node) => node.node_id === id && node.node_type === behaviorDefinitionType
			);
			if (found) return found;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return null;
	});
	const renderMessage = $derived(video.status?.message ?? portableDiagnostics);
	const diagnostics = $derived(renderMessage?.startsWith('GLSL') ? renderMessage : null);
	const handleColors = ['#ff827d', '#a8e77d', '#8dbaff'];
	const axisNames = ['X', 'Y', 'Z'];
	const toolLabels = {
		translation: 'Move',
		rotation: 'Rotate',
		extent: 'Resize',
		radius: 'Radius'
	};
	function wirePath(wires: Wire[]) {
		return wires
			.flatMap(([a, b]) => {
				const line = segment(view, a, b);
				return line
					? [
							`M${line[0][0].toFixed(2)},${line[0][1].toFixed(2)}L${line[1][0].toFixed(2)},${line[1][1].toFixed(2)}`
						]
					: [];
			})
			.join(' ');
	}
	const grid = $derived.by(() => {
		const wires: Wire[] = [];
		const step = 10 ** Math.floor(Math.log10(orbit.distance / 5));
		const x = Math.round(orbit.target[0] / step) * step;
		const z = Math.round(orbit.target[2] / step) * step;
		for (let i = -10; i <= 10; i++) {
			wires.push([
				[x - 10 * step, 0, z + i * step],
				[x + 10 * step, 0, z + i * step]
			]);
			wires.push([
				[x + i * step, 0, z - 10 * step],
				[x + i * step, 0, z + 10 * step]
			]);
		}
		return wirePath(wires);
	});
	const projected = $derived(
		objects.map((object) => ({
			object,
			at: project(view, object.position),
			path: wirePath(shapeWires(object, aspect))
		}))
	);
	const gizmos = $derived(
		selection
			? handles(selection, 56 * worldPerPixel(view, selection.position)).flatMap((handle) => {
					const at = project(view, handle.point);
					return at
						? [
								{
									handle,
									at,
									path: wirePath(handle.wire),
									key: `${handle.role}-${axisNames[handle.index]}`
								}
							]
						: [];
				})
			: []
	);

	const editState = $state(createLatestEditGestureState());
	type Reference = { id: number; uuid: string };
	const gesture = new LatestEditGesture<
		WorkbenchSession,
		Reference,
		{ label: string },
		ParamValue,
		void
	>(() => appState.session, editState, {
		group: (host, { label }) => {
			const id = crypto.randomUUID();
			return createEditSession({
				host: () => appState.session,
				begin: async () => {
					await host.sendIntent({ kind: 'beginEdit', client_edit_id: id, label });
					return host.hasActiveEditSession;
				},
				end: () => host.sendIntent({ kind: 'endEdit', client_edit_id: id })
			});
		},
		move: async (host, { id, uuid }, _handle, value) => {
			if (host.getNodeData(id)?.uuid !== uuid)
				throw Error('Particle parameter is no longer available');
			await host.sendIntent({ kind: 'setParam', node: id, value, behaviour: 'Coalesce' });
		},
		accepted: () => {},
		active: () => {},
		finished: () => {}
	});
	type Drag = NonNullable<ReturnType<typeof spatialDrag>>;
	type Pointer =
		{ id: number; drag: Drag } | { id: number; mode: 'orbit' | 'pan'; start: V2; initial: Orbit };
	let pointer: Pointer | null = null;
	function position(event: PointerEvent): V2 {
		const box = aperture.getBoundingClientRect();
		return [
			((event.clientX - box.left) * width) / box.width,
			((event.clientY - box.top) * height) / box.height
		];
	}
	function prime(event: PointerEvent, next: Pointer) {
		pointer = next;
		aperture.focus({ preventScroll: true });
		aperture.setPointerCapture(event.pointerId);
		event.preventDefault();
	}
	function startHandle(event: PointerEvent, handle: Handle) {
		if (event.button !== 0 || !selection || pointer || session.hasActiveEditSession) return;
		const drag = spatialDrag(view, selection, handle, position(event));
		const label = `${toolLabels[handle.role]} ${selection.node.meta.label}`;
		if (drag && gesture.start({ id: drag.param.node_id, uuid: drag.param.uuid }, { label })) {
			event.stopPropagation();
			prime(event, { id: event.pointerId, drag });
		}
	}
	function targetObject(target: EventTarget | null) {
		const uuid = (target as Element | null)
			?.closest('[data-particle-pick]')
			?.getAttribute('data-particle-pick');
		return objects.find((object) => object.node.uuid === uuid);
	}
	function pointerDown(event: PointerEvent) {
		if (pointer || editState.closing || (event.target as Element).closest('.gizmo')) return;
		if (
			event.button === 2 ||
			event.button === 1 ||
			(event.button === 0 && (event.altKey || event.shiftKey))
		) {
			if (!canNavigate) return;
			prime(event, {
				id: event.pointerId,
				mode: event.button === 1 || event.shiftKey ? 'pan' : 'orbit',
				start: position(event),
				initial: { ...orbit }
			});
		} else if (event.button === 0) {
			aperture.focus({ preventScroll: true });
			session.selectNode(targetObject(event.target)?.node.node_id ?? scene.node_id);
		}
	}
	function pointerMove(event: PointerEvent) {
		if (!pointer || pointer.id !== event.pointerId) return;
		const at = position(event);
		if ('drag' in pointer) {
			gesture.move(pointer.drag.value(at));
			return;
		}
		const { initial, start, mode } = pointer;
		const dx = at[0] - start[0],
			dy = at[1] - start[1];
		if (mode === 'orbit')
			orbit = {
				...initial,
				yaw: initial.yaw - dx * 0.008,
				pitch: clamp(initial.pitch + dy * 0.008, -1.49, 1.49)
			};
		else {
			const current = camera(initial);
			const units = worldPerPixel(current, initial.target);
			orbit = {
				...initial,
				target: plus(
					initial.target,
					plus(scale(current.basis[0], -dx * units), scale(current.basis[1], dy * units))
				)
			};
		}
	}
	function finish(cancel = false) {
		const active = pointer;
		if (!active) return;
		pointer = null;
		if ('drag' in active) {
			if (cancel) gesture.move(active.drag.initial);
			gesture.finish();
		} else if (cancel) orbit = active.initial;
		if (aperture?.hasPointerCapture(active.id)) aperture.releasePointerCapture(active.id);
	}
	function onup(event: PointerEvent) {
		if (pointer?.id !== event.pointerId) return;
		if ('drag' in pointer) pointerMove(event);
		finish();
	}
	function zoom(event: WheelEvent) {
		if (pointer || !canNavigate) return;
		event.preventDefault();
		const units = event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? height : 1;
		orbit = {
			...orbit,
			distance: clamp(
				orbit.distance * Math.exp(clamp(event.deltaY * units, -400, 400) * 0.0016),
				0.35,
				1600
			)
		};
	}
	function wheel(target: HTMLElement) {
		target.addEventListener('wheel', zoom, { passive: false });
		return { destroy: () => target.removeEventListener('wheel', zoom) };
	}
	function frameObject(object = selection) {
		if (object && !pointer && canNavigate)
			orbit = frame(orbit, object.position, framingRadius(object));
	}
	function key(event: KeyboardEvent) {
		if (event.key === 'Escape' && pointer) {
			event.preventDefault();
			event.stopPropagation();
			finish(true);
		} else if (
			!event.altKey &&
			!event.ctrlKey &&
			!event.metaKey &&
			event.key.toLowerCase() === 'f'
		) {
			event.preventDefault();
			frameObject();
		}
	}
	$effect(() => gesture.observe());
	onDestroy(() => {
		portable.dispose();
		finish(true);
	});
</script>

<div class="editor-toolbar">
	<span>{media.meta.label} · Particle Scene</span>
	<IconButton
		icon={frameIcon}
		label="Frame selected object (F)"
		disabled={!selection || editState.active || !canNavigate}
		onclick={() => frameObject()} />
	<button
		class="view-button"
		onclick={() => {
			orbit = home();
		}}
		disabled={editState.active || !canNavigate}>Home</button>
	<button
		class="view-button"
		aria-pressed={showGuides}
		onclick={() => {
			showGuides = !showGuides;
		}}>Guides</button>
</div>
<div class="editor-body">
	<div class="objects" aria-label="Particle scene objects">
		<div class="list-title">
			<span>Scene Objects</span><NodeAddButton
				node={scene}
				disabled={session.status !== 'connected' || session.hasActiveEditSession} />
		</div>
		{#each objects as object (object.node.uuid)}
			<button
				class="object"
				class:chosen={selection?.node.uuid === object.node.uuid}
				aria-pressed={selection?.node.uuid === object.node.uuid}
				data-particle-object={object.node.uuid}
				onclick={() => session.selectNode(object.node.node_id)}
				ondblclick={() => frameObject(object)}>
				<span class="object-dot" style:background={colorFor[object.kind]}></span>
				<span>{object.node.meta.label}</span>
			</button>
		{/each}
		{#each behaviorItems as item (item.uuid)}
			<button
				class="object"
				class:chosen={definition?.uuid === item.uuid || session.selectedNodeId === item.node_id}
				aria-pressed={definition?.uuid === item.uuid || session.selectedNodeId === item.node_id}
				data-particle-object={item.uuid}
				onclick={() => session.selectNode(item.node_id)}>
				<span
					class="object-dot"
					style:background={item.node_type === behaviorDefinitionType
						? '#8dd6ff'
						: colorFor.spatial}></span
				><span>{item.meta.label}</span>
			</button>
		{/each}
	</div>
	<div class="editor-canvas particle-canvas">
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The 3D application owns keyboard framing and pointer capture; the scene list provides button navigation.) -->
		<div
			class="aperture"
			role="application"
			aria-label="Particle 3D viewport"
			tabindex="0"
			bind:this={aperture}
			data-camera-target={orbit.target.join(',')}
			data-camera-distance={orbit.distance}
			data-camera-yaw={orbit.yaw}
			data-particle-selection={selection?.node.uuid ?? ''}
			data-edit-active={editState.active}
			onpointerdown={pointerDown}
			onpointermove={pointerMove}
			onpointerup={onup}
			onpointercancel={(e) => {
				if (pointer?.id === e.pointerId) finish(true);
			}}
			onlostpointercapture={(e) => {
				if (pointer?.id === e.pointerId) finish(true);
			}}
			ondblclick={(e) => {
				const object = targetObject(e.target);
				if (object) frameObject(object);
			}}
			onkeydown={key}
			use:wheel
			oncontextmenu={(e) => e.preventDefault()}>
			{#if channel}
				<VideoPreview
					session={owner.session}
					source={video.wire}
					rasterParameters={native ? parameters : undefined}
					browserFill={!native}
					onextent={video.onextent}
					lifetime={session.projectGeneration ?? 0}
					label="Live particle simulation">
					{#if renderMessage && !diagnostics}<PreviewMessage message={renderMessage} />{/if}
				</VideoPreview>
			{:else}
				<div class="offline">No particle channel.</div>
			{/if}
			{#if showGuides}
				<svg aria-hidden="true" viewBox={`0 0 ${width} ${height}`} class="guides">
					<path class="grid" d={grid} />
					{#each projected as { object, at, path } (object.node.uuid)}
						{@const chosen = selection?.node.uuid === object.node.uuid}
						<g
							data-particle-pick={object.node.uuid}
							class:chosen
							style:--wire={colorFor[object.kind]}>
							<path class="wire" d={path} />
							<path class="hit" d={path} />
							{#if at}
								<circle class="marker" cx={at[0]} cy={at[1]} r={chosen ? 6 : 5} />
								<circle class="marker-hit" cx={at[0]} cy={at[1]} r="12" />
								{#if chosen}<text x={at[0] + 10} y={at[1] - 12}>{object.node.meta.label}</text>{/if}
							{/if}
						</g>
					{/each}
					{#each gizmos as { key, handle, path } (key)}
						<path
							class="handle-wire"
							data-particle-wire={key}
							d={path}
							stroke={handle.role === 'radius' ? '#e5c4ff' : handleColors[handle.index]}
							class:extent={handle.role === 'extent'} />
					{/each}
				</svg>
				{#each gizmos as { key, handle, at } (key)}
					{@const title = `${toolLabels[handle.role]}${handle.role === 'radius' ? '' : ` ${axisNames[handle.index]}`}`}
					<button
						class="gizmo"
						class:round={handle.role === 'rotation' || handle.role === 'radius'}
						aria-label={title}
						{title}
						data-particle-handle={key}
						style:left={`${(at[0] / width) * 100}%`}
						style:top={`${(at[1] / height) * 100}%`}
						style:--gizmo={handle.role === 'radius' ? '#e5c4ff' : handleColors[handle.index]}
						onpointerdown={(e) => startHandle(e, handle)}></button>
				{/each}
			{/if}
		</div>
	</div>
</div>
{#if definition}
	{#key definition.uuid}
		<BehaviorEditor
			{definition}
			{session}
			{diagnostics}
			onclose={() => session.selectNode(scene.node_id)} />
	{/key}
{/if}
<footer>
	{#if editState.error}<span role="alert">{editState.error}</span>{:else}
		<span>Right drag orbit · Middle drag pan · Scroll zoom · F frame · Esc cancel</span>
		<span>Editor camera</span>
	{/if}
</footer>

<style>
	.editor-body {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.objects {
		width: clamp(7rem, 19%, 13rem);
		flex: none;
		overflow: auto;
		padding: 0.3rem;
		background: var(--gc-color-panel);
		border-right: 1px solid #8da6c326;
	}
	.list-title {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.2rem;
		padding: 0 0.15rem 0.2rem;
		font-size: 0.72rem;
		color: var(--gc-muted-text-color, #b8c2d0);
	}
	.object,
	.view-button {
		color: inherit;
		border: 1px solid transparent;
		background: transparent;
		border-radius: 0.25rem;
		cursor: pointer;
	}
	.object {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 0.45rem;
		padding: 0.35rem;
		text-align: left;
		font-size: 0.78rem;
		min-width: 0;
	}
	.object span:last-child {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.object:hover,
	.view-button:hover {
		background: #7699c322;
	}
	.object.chosen,
	.view-button[aria-pressed='true'] {
		background: #7699c333;
		border-color: #9abaff3d;
	}
	.object-dot {
		width: 0.5rem;
		height: 0.5rem;
		flex: none;
		border-radius: 50%;
	}
	.view-button {
		padding: 0.24rem 0.55rem;
		font-size: 0.76rem;
	}
	.particle-canvas {
		display: grid;
		place-items: center;
	}
	.aperture {
		width: min(100cqw, calc(100cqh * 16 / 9));
		height: min(100cqh, calc(100cqw * 9 / 16));
		min-height: 0;
		overflow: hidden;
		position: relative;
		touch-action: none;
		user-select: none;
	}
	.aperture:focus-visible {
		outline: 1px solid #9abaff66;
		outline-offset: -1px;
	}
	.offline {
		position: absolute;
		inset: 0;
		display: grid;
		place-content: end center;
		padding: 1rem;
		text-align: center;
		background: #131820;
		font-size: 0.76rem;
	}
	.guides {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	.guides path {
		fill: none;
		vector-effect: non-scaling-stroke;
	}
	.grid {
		stroke: #8da6c3;
		stroke-opacity: 0.26;
		stroke-width: 1;
	}
	.wire,
	.marker {
		stroke: var(--wire);
		stroke-width: 1.2;
		opacity: 0.65;
	}
	.marker {
		fill: #14202c;
		vector-effect: non-scaling-stroke;
	}
	.chosen .wire,
	.chosen .marker {
		opacity: 1;
		stroke-width: 1.75;
	}
	.hit,
	.marker-hit {
		stroke: transparent;
		stroke-width: 11;
		pointer-events: stroke;
		cursor: pointer;
	}
	.marker-hit {
		fill: transparent;
		pointer-events: all;
	}
	text {
		fill: var(--wire);
		stroke: #101927;
		stroke-width: 2.5;
		paint-order: stroke;
		font-size: 12px;
	}
	.handle-wire {
		stroke-width: 1.45;
	}
	.handle-wire.extent {
		stroke-dasharray: 4 3;
	}
	.gizmo {
		position: absolute;
		translate: -50% -50%;
		border: 1px solid #0b111c;
		border-radius: 2px;
		padding: 0;
		width: 12px;
		height: 12px;
		background: var(--gizmo);
		cursor: grab;
		box-shadow: 0 0 0 1px var(--gizmo);
	}
	.gizmo.round {
		border-radius: 50%;
	}
	.gizmo:hover,
	.gizmo:focus-visible {
		outline: 2px solid white;
	}
	footer {
		display: flex;
		gap: 1ch;
		justify-content: space-between;
		flex-wrap: wrap;
		flex: none;
		padding: 0.25rem 0.55rem;
		font-size: 0.7rem;
		color: var(--gc-muted-text-color, #bac4d1);
		background: var(--gc-color-panel);
		border-top: 1px solid #8da6c326;
	}
</style>
