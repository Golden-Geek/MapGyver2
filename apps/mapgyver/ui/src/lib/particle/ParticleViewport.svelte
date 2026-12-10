<script lang="ts">
	import { onDestroy } from 'svelte';
	import { fade } from 'svelte/transition';
	import { appState, type UiEditIntent, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import { hasDesktopHost, hasNativePresentation } from 'golden_ui/host/desktop';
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
	import ParticleOutliner from './ParticleOutliner.svelte';
	import { spatialEdit } from './drag';
	import ViewCube from './ViewCube.svelte';
	import { viewportIcons } from './viewport-icons';
	import {
		handles,
		rotationSpaces,
		tools,
		type Handle,
		type RotationSpace,
		type Tool
	} from './gizmos';
	import {
		camera,
		cameraTransition,
		clamp,
		cubeFaces,
		dot,
		faceOrbit,
		frame,
		frameAll,
		gridLines,
		height,
		home,
		plus,
		project,
		projectGridLine,
		rasterParameters,
		scale,
		segment,
		smooth,
		width,
		wheelZoom,
		worldPerPixel,
		type CubeFace,
		type Orbit,
		type V2
	} from './geometry';
	import {
		particleSceneObjects,
		behaviorDefinitionType,
		colorFor,
		finalChannel,
		framingRadius,
		objectFor,
		roleEnabled,
		shapeWires,
		type SpatialObject,
		type Wire
	} from './scene';
	let { session, media, scene }: { session: WorkbenchSession; media: UiNodeDto; scene: UiNodeDto } =
		$props();
	let aperture: HTMLDivElement = $state()!;
	let apertureWidth = $state(width);
	let apertureHeight = $state(height);
	const viewport = $derived<V2>([Math.max(1, apertureWidth), Math.max(1, apertureHeight)]);
	let orbit = $state<Orbit>(home());
	let tool = $state<Tool>('move');
	let linkCamera = $state(false);
	let rotationSpace = $state<RotationSpace>('world');
	let cameraAnimating = $state(false);
	let cameraFrame = 0;
	let wheelFrame = 0;
	let wheelGoal: number | null = null;
	let showGuides = $state(true);
	const view = $derived(camera(orbit, viewport));
	const activeFace = $derived(
		orbit.orthographic === 1
			? (cubeFaces.find((face) => dot(face.axis, view.basis[2]) < -0.999999) ?? null)
			: null
	);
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
	const sceneChildren = $derived(particleSceneObjects(session, scene));
	const outputAspect = $derived(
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
		for (const node of sceneChildren) {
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
	const transformTool = $derived(selection?.globalForce ? 'rotate' : tool);
	const canLinkCamera = $derived(
		selection?.kind === 'camera' &&
			roleEnabled(selection, 'translation') &&
			roleEnabled(selection, 'cameraTarget')
	);
	const linkedCamera = $derived(canLinkCamera && linkCamera);
	const transformTools = $derived(
		selection?.globalForce ? tools.filter(({ id }) => id === 'rotate') : tools
	);
	const definition = $derived.by(() => {
		let id = session.selectedNodeId;
		while (id != null && id !== scene.node_id) {
			const found = sceneChildren.find(
				(node) => node.node_id === id && node.node_type === behaviorDefinitionType
			);
			if (found) return found;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return null;
	});
	const renderMessage = $derived(video.status?.message ?? portableDiagnostics);
	const diagnostics = $derived(renderMessage?.startsWith('GLSL') ? renderMessage : null);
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
		const { lines, origin, radius } = gridLines(orbit, view);
		return lines.flatMap(({ key, wire, opacity }) => {
			const projected = projectGridLine(view, wire, origin, radius);
			return projected ? [{ key, ...projected, opacity }] : [];
		});
	});
	function fadeGrid(node: SVGSVGElement) {
		return fade(node, {
			duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 180
		});
	}
	const projected = $derived(
		objects.map((object) => ({
			object,
			at: project(view, object.position),
			path: wirePath(shapeWires(object, outputAspect))
		}))
	);
	const gizmos = $derived(
		selection
			? handles(selection, view, transformTool, rotationSpace).flatMap((handle) => {
					const at = project(view, handle.point);
					if (!at) return [];
					const eye = project(view, selection.position);
					const target = handle.role === 'cameraTarget';
					const pivot =
						target && selection.cameraTarget ? project(view, selection.cameraTarget) : eye;
					// Keep both planar handles reachable when the viewport looks straight down the rig.
					const offset: V2 | null =
						target &&
						handle.style === 'center' &&
						eye &&
						Math.hypot(at[0] - eye[0], at[1] - eye[1]) < 22
							? [eye[0] + 24, eye[1] - 24]
							: null;
					return [
						{
							handle,
							at: offset ?? at,
							leader: offset && `M${at[0]},${at[1]}L${offset[0]},${offset[1]}`,
							path: wirePath(handle.wire),
							angle: pivot ? Math.atan2(at[1] - pivot[1], at[0] - pivot[0]) : 0
						}
					];
				})
			: []
	);

	const editState = $state(createLatestEditGestureState());
	type Reference = { parameters: { id: number; uuid: string }[] };
	type Drag = NonNullable<ReturnType<typeof spatialEdit>>;
	const gesture = new LatestEditGesture<
		WorkbenchSession,
		Reference,
		{ label: string },
		Drag['initial'],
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
		move: async (host, { parameters }, _handle, { values }) => {
			const intents = parameters.map(({ id, uuid }, i): UiEditIntent => {
				if (host.getNodeData(id)?.uuid !== uuid)
					throw Error('Particle parameter is no longer available');
				return { kind: 'setParam', node: id, value: values[i], behaviour: 'Coalesce' };
			});
			if (intents.length === 1) await host.sendIntent(intents[0]);
			else await host.sendIntents(intents);
		},
		accepted: () => {},
		active: () => {},
		finished: () => {}
	});
	type Pointer =
		{ id: number; drag: Drag } | { id: number; mode: 'orbit' | 'pan'; start: V2; initial: Orbit };
	let pointer: Pointer | null = null;
	function position(event: PointerEvent): V2 {
		const box = aperture.getBoundingClientRect();
		return [
			((event.clientX - box.left) * viewport[0]) / box.width,
			((event.clientY - box.top) * viewport[1]) / box.height
		];
	}
	function prime(event: PointerEvent, next: Pointer) {
		cancelWheel();
		pointer = next;
		aperture.focus({ preventScroll: true });
		aperture.setPointerCapture(event.pointerId);
		event.preventDefault();
	}
	function startHandle(event: PointerEvent, handle: Handle) {
		if (
			event.button !== 0 ||
			event.altKey ||
			event.shiftKey ||
			!selection ||
			pointer ||
			cameraAnimating ||
			editState.closing ||
			session.hasActiveEditSession
		)
			return;
		const drag = spatialEdit(view, selection, handle, position(event), linkedCamera);
		if (!drag) return;
		const label =
			drag.params.length > 1
				? 'Move output camera and target'
				: handle.role === 'cameraTarget'
					? 'Move output camera target'
					: `${tools.find(({ id }) => id === transformTool)!.label} ${selection.node.meta.label}`;
		const parameters = drag.params.map(({ node_id: id, uuid }) => ({ id, uuid }));
		if (gesture.start({ parameters }, { label })) {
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
		if (pointer || editState.closing || (event.target as Element).closest('.view-cube')) return;
		if (
			event.button === 2 ||
			event.button === 1 ||
			(event.button === 0 && (event.altKey || event.shiftKey))
		) {
			if (!canNavigate || cameraAnimating) return;
			prime(event, {
				id: event.pointerId,
				mode: event.button === 1 || event.shiftKey ? 'pan' : 'orbit',
				start: position(event),
				initial: { ...orbit }
			});
		} else if (event.button === 0 && !(event.target as Element).closest('.gizmo, .handle-hit')) {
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
		if (mode === 'orbit') {
			const sensitivity = 3.6 / viewport[1];
			const pitch = clamp(initial.pitch + dy * sensitivity, -Math.PI / 2, Math.PI / 2);
			const yaw = initial.yaw + dx * sensitivity;
			// Drag smoothly out of the snapped projection during the first few degrees of orbit.
			const departure = Math.acos(
				clamp(
					Math.sin(initial.pitch) * Math.sin(pitch) +
						Math.cos(initial.pitch) * Math.cos(pitch) * Math.cos(yaw - initial.yaw),
					-1,
					1
				)
			);
			orbit = {
				...initial,
				yaw,
				pitch,
				orthographic: initial.orthographic * (1 - smooth(clamp(departure / 0.12, 0, 1)))
			};
		} else {
			const current = camera(initial, viewport);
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
		else if (
			active.mode === 'orbit' &&
			orbit.orthographic > 0 &&
			orbit.orthographic < active.initial.orthographic
		)
			animate({ ...orbit, orthographic: 0 }, 170);
		if (aperture?.hasPointerCapture(active.id)) aperture.releasePointerCapture(active.id);
	}
	function onup(event: PointerEvent) {
		if (pointer?.id !== event.pointerId) return;
		if ('drag' in pointer) pointerMove(event);
		finish();
	}
	function cancelWheel() {
		cancelAnimationFrame(wheelFrame);
		wheelGoal = null;
	}
	function zoom(event: WheelEvent) {
		if (pointer || !canNavigate || (event.target as Element).closest('.view-cube')) return;
		event.preventDefault();
		if (cameraAnimating) return;
		const { logDelta, notched } = wheelZoom(event, viewport[1]);
		if (logDelta === 0) return;
		const from = Math.log(orbit.distance);
		const target = (base: number) => clamp(base + logDelta, Math.log(0.35), Math.log(1600));
		if (!notched || matchMedia('(prefers-reduced-motion: reduce)').matches) {
			cancelWheel();
			orbit = { ...orbit, distance: Math.exp(target(from)) };
			return;
		}
		const goal = target(wheelGoal ?? from);
		cancelAnimationFrame(wheelFrame);
		wheelGoal = goal;
		const start = performance.now();
		const tick = (now: number) => {
			const progress = clamp((now - start) / 145, 0, 1);
			orbit = { ...orbit, distance: Math.exp(from + (goal - from) * (1 - (1 - progress) ** 3)) };
			if (progress < 1) wheelFrame = requestAnimationFrame(tick);
			else wheelGoal = null;
		};
		wheelFrame = requestAnimationFrame(tick);
	}
	function wheel(target: HTMLElement) {
		target.addEventListener('wheel', zoom, { passive: false });
		return { destroy: () => target.removeEventListener('wheel', zoom) };
	}
	function objectRadius(object: SpatialObject) {
		return Math.max(
			framingRadius(object),
			...shapeWires(object, outputAspect).flatMap((wire) =>
				wire.map((point) => Math.hypot(...point.map((n, i) => n - object.position[i])))
			)
		);
	}
	function frameObject(object = selection) {
		if (!object || pointer || cameraAnimating || !canNavigate || editState.active) return;
		aperture.focus({ preventScroll: true });
		animate(frame(orbit, object.position, objectRadius(object), viewport[0] / viewport[1]));
	}
	function animate(next: Orbit, duration = 300) {
		cancelWheel();
		cancelAnimationFrame(cameraFrame);
		if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
			orbit = next;
			cameraAnimating = false;
			return;
		}
		const start = performance.now();
		const initial = orbit;
		cameraAnimating = true;
		const tick = (now: number) => {
			const progress = (now - start) / duration;
			orbit = cameraTransition(initial, next, progress);
			if (progress < 1) cameraFrame = requestAnimationFrame(tick);
			else cameraAnimating = false;
		};
		cameraFrame = requestAnimationFrame(tick);
	}
	function snap(face: CubeFace) {
		if (pointer || !canNavigate || editState.active) return;
		aperture.focus({ preventScroll: true });
		animate(faceOrbit(orbit, face));
	}
	function goHome() {
		if (pointer || !canNavigate || editState.active) return;
		aperture.focus({ preventScroll: true });
		animate(
			frameAll(
				home(),
				objects.map((object) => ({
					center: object.position,
					radius: objectRadius(object)
				})),
				viewport[0] / viewport[1]
			),
			330
		);
	}
	function setTool(next: Tool) {
		if (pointer || editState.active) return;
		if (selection?.globalForce && next !== 'rotate') return;
		tool = next;
	}
	function key(event: KeyboardEvent) {
		const target = event.target as HTMLElement;
		if (target.closest('input, textarea, select, [contenteditable="true"]')) return;
		if (event.key === 'Escape' && pointer) {
			event.preventDefault();
			event.stopPropagation();
			finish(true);
		} else if (!event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
			const letter = event.key.toUpperCase();
			const next = transformTools.find(({ key }) => key === letter);
			if (next) setTool(next.id);
			else if (letter === 'F') frameObject();
			else if (letter === 'H') goHome();
			else return;
			event.preventDefault();
			event.stopPropagation();
		}
	}
	$effect(() => gesture.observe());
	onDestroy(() => {
		cancelWheel();
		cancelAnimationFrame(cameraFrame);
		portable.dispose();
		finish(true);
	});
</script>

{#snippet navigation()}
	<div class="viewport-toolbar" role="group" aria-label="Viewport controls">
		<div class="transform-tools" role="group" aria-label="Transform tool">
			{#each transformTools as { id, label, key } (id)}
				<button
					class="view-button transform-tool"
					aria-pressed={transformTool === id}
					aria-label={`${label} (${key})`}
					title={`${label} (${key})`}
					disabled={editState.active}
					onclick={() => setTool(id)}>
					<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons[id]} /></svg>
				</button>
			{/each}
		</div>
		{#if transformTool === 'rotate'}
			<div class="rotation-space" role="group" aria-label="Rotation space">
				{#each rotationSpaces as { id, label } (id)}
					<button
						class="view-button"
						aria-pressed={rotationSpace === id}
						title={`Rotate around ${label.toLowerCase()} axes`}
						disabled={editState.active}
						onclick={() => (rotationSpace = id)}>{label}</button>
				{/each}
			</div>
		{/if}
		{#if selection?.kind === 'camera' && transformTool === 'move'}
			<button
				class="view-button"
				aria-label="Move camera and target together"
				title="Move camera and target together"
				aria-pressed={linkedCamera}
				disabled={!canLinkCamera || editState.active}
				onclick={() => (linkCamera = !linkCamera)}>
				<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.linkCamera} /></svg>
			</button>
		{/if}
		<button
			class="view-button"
			aria-label="Frame selected object (F)"
			title="Frame selected object (F)"
			disabled={!selection || editState.active || !canNavigate || cameraAnimating}
			onclick={() => frameObject()}>
			<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.frame} /></svg>
		</button>
		<button
			class="view-button"
			aria-label="Home · Frame all (H)"
			title="Home · Frame all (H)"
			disabled={!canNavigate || editState.active}
			onclick={goHome}>
			<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.home} /></svg>
		</button>
		<button
			class="view-button"
			aria-label="Guides"
			title="Toggle guides"
			aria-pressed={showGuides}
			onclick={() => {
				showGuides = !showGuides;
			}}>
			<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.guides} /></svg>
		</button>
	</div>
{/snippet}

<div class="viewport-controls" role="presentation" onkeydown={key}>
	<div class="editor-body">
		<ParticleOutliner {session} {scene} />
		<div class="editor-canvas particle-canvas">
			<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The 3D application owns keyboard framing and pointer capture; the scene list provides button navigation.) -->
			<div
				class="aperture"
				role="application"
				aria-label="Particle 3D viewport"
				tabindex="0"
				bind:this={aperture}
				bind:clientWidth={apertureWidth}
				bind:clientHeight={apertureHeight}
				data-camera-target={orbit.target.join(',')}
				data-camera-distance={orbit.distance}
				data-camera-yaw={orbit.yaw}
				data-camera-projection={orbit.orthographic}
				data-camera-face={activeFace?.name ?? ''}
				data-camera-animating={cameraAnimating}
				data-transform-tool={transformTool}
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
					<svg
						aria-hidden="true"
						viewBox={`0 0 ${viewport.join(' ')}`}
						preserveAspectRatio="none"
						class="grid-overlay"
						transition:fadeGrid>
						{#each grid as { key, line: [[x1, y1], [x2, y2]], opacity, stops } (key)}
							{@const gradient = `${viewId}-grid-${key}`}
							<linearGradient id={gradient} gradientUnits="userSpaceOnUse" {x1} {y1} {x2} {y2}>
								{#each stops as { offset, alpha }}
									<stop {offset} stop-color="#8da6c3" stop-opacity={alpha} />
								{/each}
							</linearGradient>
							<path
								class="grid"
								stroke={`url(#${gradient})`}
								d={`M${x1},${y1}L${x2},${y2}`}
								{opacity} />
						{/each}
					</svg>
				{/if}
				{#if showGuides}
					<svg
						aria-hidden="true"
						viewBox={`0 0 ${viewport.join(' ')}`}
						preserveAspectRatio="none"
						class="guides">
						{#each projected as { object, at, path } (object.node.uuid)}
							{@const chosen = selection?.node.uuid === object.node.uuid}
							<g
								data-particle-pick={object.node.uuid}
								class:chosen
								class:inactive={!session.isNodeEnabledInHierarchy(object.node.node_id)}
								style:--wire={colorFor[object.kind]}>
								<path class="wire" d={path} />
								<path class="hit" d={path} />
								{#if at}
									<circle class="marker" cx={at[0]} cy={at[1]} r={chosen ? 6 : 5} />
									<circle class="marker-hit" cx={at[0]} cy={at[1]} r="12" />
									{#if chosen}<text x={at[0] + 10} y={at[1] - 12}>{object.node.meta.label}</text
										>{/if}
								{/if}
							</g>
						{/each}
						{#each gizmos as { handle, at, path, leader } (handle.key)}
							<g class="handle-art" style:--gizmo={handle.color}>
								<path
									class="handle-wire"
									data-particle-wire={handle.key}
									d={path}
									class:target-axis={handle.role === 'cameraTarget'}
									class:scale-axis={handle.style === 'cube'} />
								{#if leader}<path class="handle-wire target-axis" d={leader} />{/if}
								{#if handle.role === 'cameraTarget' && handle.style === 'center'}
									<text x={at[0] + 10} y={at[1] - 10} style:--wire={handle.color}>Target</text>
								{/if}
								{#if path}
									<!-- svelte-ignore a11y_no_static_element_interactions (The adjacent handle button names this duplicate pointer target.) -->
									<path class="handle-hit" d={path} onpointerdown={(e) => startHandle(e, handle)} />
								{/if}
							</g>
						{/each}
					</svg>
					{#each gizmos as { handle, at, angle } (handle.key)}
						<button
							class={`gizmo ${handle.style}`}
							class:camera-target={handle.role === 'cameraTarget'}
							aria-label={handle.label}
							title={handle.label}
							data-particle-handle={handle.key}
							style:left={`${(at[0] / viewport[0]) * 100}%`}
							style:top={`${(at[1] / viewport[1]) * 100}%`}
							style:--gizmo={handle.color}
							onpointerdown={(e) => startHandle(e, handle)}>
							{#if handle.style === 'arrow'}
								<svg aria-hidden="true" viewBox="0 0 16 16" style:rotate={`${angle}rad`}>
									<path d="M15 8 2 2l3 6-3 6Z" />
								</svg>
							{:else}<span></span>{/if}
						</button>
					{/each}
				{/if}
			</div>
			{@render navigation()}
			<ViewCube
				{view}
				active={activeFace}
				transitioning={cameraAnimating}
				disabled={!canNavigate || editState.active}
				onsnap={snap} />
			{#if editState.error}
				<div class="particle-edit-error" role="alert">{editState.error}</div>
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

<style>
	.viewport-controls {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.editor-body {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.viewport-toolbar {
		position: absolute;
		top: 0.5rem;
		left: 50%;
		translate: -50% 0;
		z-index: 2;
		display: flex;
		align-items: center;
		gap: 0.15rem;
		padding: 0.19rem;
		color: #d7deeb;
		background: #222630f2;
		border: 1px solid #737d8e60;
		border-radius: 0.5rem;
		box-shadow: 0 3px 14px #0006;
	}
	.view-button {
		display: grid;
		place-items: center;
		width: 27px;
		height: 27px;
		color: inherit;
		border: 1px solid transparent;
		background: transparent;
		border-radius: 0.25rem;
		cursor: pointer;
		padding: 0;
	}
	.view-button:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.view-button:hover:not(:disabled) {
		background: #7699c322;
	}
	.view-button[aria-pressed='true'] {
		background: #7699c333;
		border-color: #9abaff3d;
	}
	.guides .inactive {
		opacity: 0.35;
	}
	.transform-tools {
		display: flex;
		gap: 0.12rem;
		padding-right: 0.2rem;
		border-right: 1px solid #9abaff25;
	}
	.view-button svg {
		width: 14px;
		height: 14px;
		fill: currentColor;
	}
	.rotation-space {
		display: flex;
		align-items: center;
		gap: 1px;
		padding: 0 2px;
		background: #161a23;
		border-radius: 0.35rem;
	}
	.rotation-space .view-button {
		width: auto;
		min-width: 2.45rem;
		height: 23px;
		padding: 0 0.28rem;
		font-size: 0.68rem;
		white-space: nowrap;
	}
	.aperture {
		width: 100%;
		height: 100%;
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
	.guides,
	.grid-overlay {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	.guides path,
	.grid {
		fill: none;
		vector-effect: non-scaling-stroke;
	}
	.grid {
		stroke-opacity: 0.14;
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
		stroke: var(--gizmo);
		stroke-width: 1.5;
		stroke-linecap: round;
	}
	.handle-wire.scale-axis {
		stroke-opacity: 0.55;
	}
	.handle-wire.target-axis {
		stroke-dasharray: 4 3;
	}
	.handle-hit {
		stroke: transparent;
		stroke-width: 9;
		pointer-events: stroke;
		cursor: grab;
	}
	.handle-art:hover .handle-wire {
		stroke-width: 2.4;
	}
	.gizmo {
		position: absolute;
		translate: -50% -50%;
		display: grid;
		place-items: center;
		border: 0;
		border-radius: 4px;
		padding: 0;
		width: 19px;
		height: 19px;
		background: none;
		cursor: grab;
	}
	.gizmo svg {
		width: 17px;
		height: 17px;
		fill: var(--gizmo);
		stroke: #0b111c;
		stroke-width: 0.65;
		stroke-linejoin: round;
	}
	.gizmo span {
		width: 9px;
		height: 9px;
		box-sizing: border-box;
		border: 1px solid var(--gizmo);
		background: var(--gizmo);
		box-shadow: 0 0 0 1px #0b111c;
	}
	.gizmo.center span {
		width: 14px;
		height: 14px;
		border-radius: 4px;
		background: color-mix(in srgb, var(--gizmo) 36%, #172335);
	}
	.gizmo.camera-target.center span {
		border-radius: 50%;
	}
	.gizmo.cube span {
		width: 11px;
		height: 11px;
		border-radius: 2px;
		background: linear-gradient(
			135deg,
			var(--gizmo),
			color-mix(in srgb, var(--gizmo) 55%, #172335)
		);
	}
	.gizmo.ring span,
	.gizmo.surface span {
		border-radius: 50%;
	}
	.gizmo.ring span {
		width: 7px;
		height: 7px;
	}
	.gizmo:hover {
		filter: brightness(1.3) drop-shadow(0 0 3px var(--gizmo));
	}
	.gizmo:focus-visible {
		outline: 1px solid white;
	}
	.particle-edit-error {
		position: absolute;
		bottom: 0.4rem;
		left: 0.5rem;
		max-width: calc(100% - 1rem);
		pointer-events: none;
		font-size: 0.7rem;
		color: #c1ccdc;
		padding: 0.15rem 0.35rem;
		border-radius: 0.25rem;
		background: #121721db;
	}
</style>
