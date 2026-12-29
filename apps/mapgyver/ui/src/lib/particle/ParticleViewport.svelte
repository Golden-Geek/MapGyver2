<script lang="ts">
	import { extensionScene } from './sprite-scene.svelte';
	import { pickAttachment, type Assembly } from './attachment-graph';
	import type { V3 } from './geometry';
	import { mediaChannels } from '../media/hierarchy';
	import { onDestroy, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { appState, type UiEditIntent, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import type { ParamValue } from 'golden_ui/types';
	import { hasDesktopHost, hasNativePresentation } from 'golden_ui/host/desktop';
	import { createEditSession } from 'golden_ui/store/session/edit-session';
	import {
		LatestEditGesture,
		createLatestEditGestureState
	} from 'golden_ui/store/latest-edit-gesture';
	import { VideoPreview } from 'golden_video_ui';
	import { invokeMediaEdit } from '../media/operations';
	import { usePreview } from '../preview/context.svelte';
	import { useVideoStatus } from '../runtime/context.svelte';
	import { useViewSource } from '../preview/view-source.svelte';
	import { sequenceScrub } from '../timeline/sequence-scrub.svelte';
	import { createParticleCamera, viewIdentity } from './portable-camera';
	import PreviewMessage from '../preview/PreviewMessage.svelte';
	import BehaviorEditor from './BehaviorEditor.svelte';
	import OutputCameraPreview from './OutputCameraPreview.svelte';
	import ParticleOutliner from './ParticleOutliner.svelte';
	import { spatialEdit } from './drag';
	import ViewCube from './ViewCube.svelte';
	import ViewportGrid from './ViewportGrid.svelte';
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
		height,
		home,
		orbitByPixels,
		panByPixels,
		project,
		rasterParameters,
		segment,
		width,
		wheelZoom,
		zoomLogDistance,
		type CubeFace,
		type Orbit,
		type V2
	} from './geometry';
	import {
		children,
		particleSceneObjects,
		particleFolderType,
		behaviorDefinitionType,
		colorFor,
		finalChannel,
		framingRadius,
		memberGuides,
		objectFor,
		outerFadeWires,
		roleEnabled,
		shapeWires,
		type SpatialObject,
		type Wire
	} from './scene';
	let {
		session,
		media,
		scene,
		external = false
	}: {
		external?: boolean;
		session: WorkbenchSession;
		media: UiNodeDto;
		scene: UiNodeDto;
	} = $props();
	let presented = $state.raw<{
		object: number | undefined;
		values: ReadonlyMap<number, ParamValue>;
	}>();
	const extension = untrack(() =>
		external ? extensionScene(session, media, scene, () => presented?.values) : null
	);
	let aperture: HTMLDivElement = $state()!;
	let apertureWidth = $state(width);
	let apertureHeight = $state(height);
	const viewport = $derived<V2>([Math.max(1, apertureWidth), Math.max(1, apertureHeight)]);
	let orbit = $state<Orbit>(home());
	let tool = $state<Tool>('move');
	let immersiveTool = $state<'move' | 'rotate'>('move');
	let linkCamera = $state(false);
	let cameraPathRange = $state(2);
	let rotationSpace = $state<RotationSpace>('world');
	let cameraAnimating = $state(false);
	let cameraFrame = 0;
	let wheelFrame = 0;
	let wheelGoal: number | null = null;
	let showGuides = $state(true);
	let showCameraGuides = $state(true);
	let throughCamera = $state(false);
	const hiddenGizmos = new SvelteSet<string>();
	let gizmoFilters = $state({
		forces: true,
		emitters: true,
		onlySelected: untrack(() => external)
	});
	const view = $derived(camera(orbit, viewport));
	const activeFace = $derived(
		orbit.orthographic === 1
			? (cubeFaces.find((face) => dot(face.axis, view.basis[2]) < -0.999999) ?? null)
			: null
	);
	const parameters = $derived(rasterParameters(view));
	const native = hasNativePresentation();
	const desktop = hasDesktopHost();
	const canNavigate = $derived((native || desktop) && !throughCamera);
	const viewId = viewIdentity();
	const portable = createParticleCamera(viewId);
	const owner = usePreview();
	const runtime = useVideoStatus();
	const editorFps = $derived(native ? runtime?.status?.particle_editor_target_fps : null);
	const assembly = $derived(extension?.assembly);
	const channel = $derived.by(() => {
		if (!extension) return finalChannel(session, media);
		const first = mediaChannels(media, (id) => session.getNodeData(id)).find(
			(node) => node.meta.enabled && (!assembly || node.decl_id === 'view/' + assembly.reviewView)
		);
		return first ? { media: media.uuid, channel: first.uuid } : null;
	});
	const video = useViewSource(() =>
		channel
			? throughCamera
				? { kind: 'Channel', reference: channel }
				: native
					? { kind: 'ParticleView', reference: channel }
					: { kind: 'BrowserParticleView', reference: channel, view: viewId }
			: null
	);
	const outputExtent = useViewSource(() =>
		channel ? { kind: 'Channel', reference: channel } : null
	);
	const sceneChildren = $derived(particleSceneObjects(session, scene));
	const outputAspect = $derived.by(() => {
		// An editor-only view need not have an active channel preview.
		const folder = children(session, media).find((node) => node.decl_id === 'parameters');
		const resolution =
			folder &&
			children(session, folder).find(
				(node) => node.decl_id === 'parameters/resolution' && node.meta.enabled
			);
		const value = resolution?.data.kind === 'parameter' && resolution.data.param.value;
		if (value && value.kind === 'vec2' && value.value[1] > 0) {
			return value.value[0] / value.value[1];
		}
		const extent = outputExtent.extent;
		return extent ? extent.width / extent.height : width / height;
	});
	let portableDiagnostics = $state<string | null>(null);
	$effect(() => {
		if (!throughCamera && !native && desktop && channel && session.projectGeneration != null) {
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
	const nativeObjects = $derived.by(() => {
		if (extension) return [];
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
	const objects = $derived.by(() => {
		if (extension) return extension.objects;
		if (!presented) return nativeObjects;
		const { object: id, values } = presented;
		let directions = 0;
		return nativeObjects.map((object) => {
			const index = directions;
			if (object.kind === 'directional') directions++;
			return object.node.node_id === id
				? (objectFor(session, object.node, index, undefined, values) ?? object)
				: object;
		});
	});
	const authoredObjects = $derived(extension?.authoredObjects ?? nativeObjects);
	const hasCamera = $derived(authoredObjects.some(({ kind }) => kind === 'camera'));
	const objectsById = $derived(new Map(objects.map((object) => [object.node.node_id, object])));
	const gizmoNodes = $derived(new Set(authoredObjects.map(({ node }) => node.uuid)));
	const motion = $derived(extension?.motion);
	const sequenceId = $derived(motion?.sequence);
	const timelineFps = $derived(motion?.fps);
	let keyMode = $state(false);
	const timeline = $derived(
		sequenceId ? children(session, media).find((n) => n.uuid === sequenceId) : undefined
	);
	let seekError = $state('');
	const scrub = sequenceScrub(
		() => session,
		() => timeline,
		(error) => (seekError = error)
	);
	function transport(name: string) {
		for (const id of timeline?.children ?? []) {
			const node = session.getNodeData(id);
			if (node?.decl_id === name) return node;
		}
	}
	const playing = $derived.by(() => {
		const data = transport('playing')?.data;
		return data?.kind === 'parameter' && data.param.value.kind === 'bool'
			? data.param.value.value
			: (motion?.playing ?? false);
	});
	const acceptedPosition = $derived.by(() => {
		const data = transport('position_ms')?.data;
		return data?.kind === 'parameter' && data.param.value.kind === 'float'
			? data.param.value.value
			: Number(motion?.at ?? 0) / 1e6;
	});
	const framePosition = $derived(scrub.position ?? acceptedPosition);
	const motionReady = $derived(
		!motion ||
			Math.round((Number(motion.at) * motion.fps) / 1e9) ===
				Math.round((acceptedPosition * motion.fps) / 1000)
	);
	const frames = $derived.by(() => {
		const data = transport('duration_ms')?.data;
		return timelineFps && data?.kind === 'parameter' && data.param.value.kind === 'float'
			? Math.round((data.param.value.value * timelineFps) / 1000)
			: 0;
	});
	function movePlayhead(name: 'play' | 'pause') {
		const control = transport(name);
		if (control && motion)
			void session.sendIntent({
				kind: 'setParam',
				node: control.node_id,
				value: { kind: 'trigger' },
				behaviour: 'Coalesce'
			});
	}
	let sliderDrag: { id: number; moved: boolean } | undefined;
	function slideFrame(input: HTMLInputElement) {
		if (!timelineFps) return;
		if (sliderDrag) sliderDrag.moved = true;
		scrub.seek((1000 * input.valueAsNumber) / timelineFps, sliderDrag ? 'drag' : 'commit');
	}
	function endFrameSlide(
		event: PointerEvent & { currentTarget: HTMLInputElement },
		cancel: boolean
	) {
		if (sliderDrag?.id !== event.pointerId) return;
		const moved = sliderDrag.moved;
		sliderDrag = undefined;
		if (cancel) scrub.seek(0, 'cancel');
		else if (moved) slideFrame(event.currentTarget);
	}
	function selectedObject(id: number | null) {
		let linked = false;
		while (id != null && id !== scene.node_id) {
			const found = objectsById.get(id);
			if (found) return found;
			const link = !linked && motion?.links.find(([clip, row]) => id === row || id === clip);
			if (link) {
				linked = true;
				id = link[2];
			} else id = session.graph.state.parentById.get(id) ?? null;
		}
		return null;
	}
	const selection = $derived(selectedObject(session.selectedNodeId));
	let pivotRow = $state<string>();
	const pivotMode = $derived(!!selection?.attachment && pivotRow === selection.node.uuid);
	const soloRoots = $derived.by(() => {
		if (!gizmoFilters.onlySelected) return null;
		const ids = new Set<number>();
		for (const id of session.selectedNodesIds) {
			if (session.getNodeData(id)?.node_type === particleFolderType) ids.add(id);
			else {
				const object = selectedObject(id);
				if (object) ids.add(object.node.node_id);
			}
		}
		return ids;
	});
	const foldersByObject = $derived.by(() => {
		const parents = session.graph.state.parentById;
		return new Map(
			authoredObjects.map(({ node }) => {
				const folders: UiNodeDto[] = [];
				for (
					let id = parents.get(node.node_id);
					id != null && id !== scene.node_id;
					id = parents.get(id)
				) {
					const parent = session.getNodeData(id);
					if (parent?.node_type === particleFolderType) folders.push(parent);
				}
				return [node.node_id, folders];
			})
		);
	});
	const overriddenGizmos = $derived.by(() => {
		const overridden = new Set<string>();
		if (gizmoFilters.forces && gizmoFilters.emitters && soloRoots === null) return overridden;
		const filteredFolders = new Set<string>();
		const availableFolders = new Set<string>();
		for (const { node, kind } of authoredObjects) {
			const folders = foldersByObject.get(node.node_id) ?? [];
			const isForce =
				kind === 'directional' ||
				kind === 'vortex' ||
				kind === 'field' ||
				node.node_type === 'mapgyver.particle.force_group';
			const isEmitter =
				kind === 'spatial' ||
				kind === 'emitter' ||
				node.node_type === 'mapgyver.particle.emitter_group';
			const filtered =
				(isForce && !gizmoFilters.forces) ||
				(isEmitter && !gizmoFilters.emitters) ||
				(!(external && kind === 'camera') &&
					soloRoots !== null &&
					!soloRoots.has(node.node_id) &&
					!folders.some((folder) => soloRoots.has(folder.node_id)));
			if (filtered) overridden.add(node.uuid);
			for (const folder of folders) {
				(filtered ? filteredFolders : availableFolders).add(folder.uuid);
			}
		}
		// A mixed folder still controls its unfiltered objects.
		for (const uuid of filteredFolders) if (!availableFolders.has(uuid)) overridden.add(uuid);
		return overridden;
	});
	const visibleObjects = $derived(
		objects.filter(
			({ node, kind, attachment }) =>
				attachment?.active !== false &&
				!overriddenGizmos.has(node.uuid) &&
				!hiddenGizmos.has(node.uuid) &&
				!foldersByObject.get(node.node_id)?.some((folder) => hiddenGizmos.has(folder.uuid)) &&
				(external && kind === 'camera' ? showCameraGuides : showGuides)
		)
	);
	let groupSample = $state.raw<{
		host: WorkbenchSession;
		scene: string;
		generation: number;
		phases: Map<string, number>;
	} | null>(null);
	const groupPhases = $derived(
		groupSample?.host === session &&
			groupSample.scene === scene.uuid &&
			groupSample.generation === session.projectGeneration
			? groupSample.phases
			: null
	);
	const visibleGroups = $derived(
		showGuides &&
			visibleObjects.some(
				({ node, pattern }) => pattern && session.isNodeEnabledInHierarchy(node.node_id)
			)
	);
	$effect(() => {
		const host = session;
		const id = scene.uuid;
		const generation = host.projectGeneration;
		if (!visibleGroups || generation == null || host.status !== 'connected') return;
		const owner = { host, scene: id, generation };
		let cancelled = false;
		let timer: ReturnType<typeof setTimeout>;
		async function poll() {
			let interval = 120;
			try {
				const result = await invokeMediaEdit(host, {
					kind: 'InspectParticlePatterns',
					scene: id
				});
				if (!cancelled && result.kind === 'ParticlePatterns' && result.preview) {
					const { phases, moving } = result.preview;
					groupSample = {
						...owner,
						phases: new Map(phases.map(({ pattern, offset }) => [pattern, offset]))
					};
					if (moving) interval = 24;
				}
			} catch {
				// Keep the last pose through resyncs instead of flashing the authored layout.
			} finally {
				if (!cancelled) timer = setTimeout(poll, interval);
			}
		}
		// The operation pipeline reads graph and snapshot state synchronously.
		// Only the viewport's visibility and identity should restart this poll.
		void untrack(poll);
		return () => {
			cancelled = true;
			clearTimeout(timer);
		};
	});
	const gizmoSelection = $derived(
		selection && visibleObjects.includes(selection) ? selection : null
	);
	const fixedTool = $derived<Tool | null>(
		selection?.cameraPose ? 'move' : selection?.globalForce ? 'rotate' : null
	);
	const immersiveSelection = $derived(!!selection?.projectionGuide);
	const transformTool = $derived(fixedTool ?? (immersiveSelection ? immersiveTool : tool));
	const canLinkCamera = $derived(
		selection?.kind === 'camera' &&
			roleEnabled(selection, 'translation') &&
			roleEnabled(selection, 'cameraTarget')
	);
	const linkedCamera = $derived(canLinkCamera && linkCamera);
	const transformTools = $derived(
		fixedTool
			? tools.filter(({ id }) => id === fixedTool)
			: immersiveSelection
				? tools.filter(({ id }) => id !== 'scale')
				: tools
	);
	const definition = $derived.by(() => {
		let id = session.selectedNodeId;
		while (id != null && id !== scene.node_id) {
			if (extension) {
				const source = extension.source(id);
				if (source) return source;
			}
			const found = sceneChildren.find(
				(node) => node.node_id === id && node.node_type === behaviorDefinitionType
			);
			if (found) return found;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return null;
	});
	const renderMessage = $derived(
		extension?.failure || (video.status?.message ?? portableDiagnostics)
	);
	const diagnostics = $derived(
		extension?.diagnostics ?? (renderMessage?.startsWith('GLSL') ? renderMessage : null)
	);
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
	const guideWires = $derived(
		visibleObjects.map((object) => ({
			object,
			wires: shapeWires(object, outputAspect),
			outerWires: outerFadeWires(object)
		}))
	);
	const projected = $derived(
		guideWires.map(({ object, wires, outerWires }) => ({
			object,
			at: project(view, object.position),
			path: wirePath(wires),
			outerPath: wirePath(outerWires)
		}))
	);
	const gizmos = $derived(
		gizmoSelection
			? handles(gizmoSelection, view, transformTool, rotationSpace).flatMap((handle) => {
					const at = project(view, handle.point);
					if (!at) return [];
					const eye = project(view, gizmoSelection.position);
					const target = handle.role === 'cameraTarget';
					const pivot =
						target && gizmoSelection.cameraTarget
							? project(view, gizmoSelection.cameraTarget)
							: eye;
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
	type Reference = {
		graph?: { media: string; snapshot: Assembly; row?: string; pivot: boolean };
		motion?: { sequence: string; at: string; key: boolean };
		object?: number;
		parameters: { id: number; uuid: string }[];
	};
	function reference(parameters: Reference['parameters']): Reference {
		return {
			graph: assembly && {
				media: media.uuid,
				snapshot: assembly,
				row: selection?.attachment?.id,
				pivot: pivotMode && transformTool === 'move'
			},
			object: selection?.node.node_id,
			parameters,
			motion: motion && { sequence: motion.sequence, at: motion.at, key: keyMode }
		};
	}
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
				end: async () => {
					await host.sendIntent({ kind: 'endEdit', client_edit_id: id });
					if (extension?.motion || assembly) await extension?.refresh();
				}
			});
		},
		move: async (host, { parameters, motion, graph }, _handle, { values }) => {
			if (graph) {
				const { snapshot, row, pivot } = graph;
				const fields = row ? snapshot.graph.find((r) => r.id === row)?.fields : snapshot.camera;
				if (!fields) throw Error('Spatial binding changed');
				const action: Record<string, string | number | number[]> = row
					? { kind: pivot ? 'pivot' : 'transform', row }
					: { kind: 'camera' };
				for (const [i, { id, uuid }] of parameters.entries()) {
					const name = Object.entries(fields).find(([, field]) => field === id)?.[0];
					if (!name || host.getNodeData(id)?.uuid !== uuid)
						throw Error('Spatial parameter changed');
					action[pivot ? 'point' : name] = values[i].value;
				}
				await host.invokeAppOperation({
					kind: 'invokeAppOperation',
					namespace: 'mapgyver.media',
					operation: 'editSpatialGraph',
					payload: { media: graph.media, guard: snapshot.guard, at: snapshot.at, action }
				});
				await extension?.refresh();
				if (assembly && assembly.at === snapshot.at) graph.snapshot = assembly;
				return;
			}
			if (motion) {
				await host.invokeAppOperation({
					kind: 'invokeAppOperation',
					namespace: 'mapgyver.media',
					operation: 'editSpatialMotion',
					payload: {
						media: media.uuid,
						...motion,
						values: parameters.map(({ uuid }, i) => ({ parameter: uuid, value: values[i].value }))
					}
				});
				return;
			}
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
		finished: () => {},
		present: (update) => {
			presented =
				update && !update.reference.graph
					? {
							object: update.reference.object,
							values: new Map(
								update.reference.parameters.map(({ id }, i) => [id, update.sample.values[i]])
							)
						}
					: undefined;
		}
	});
	type Pointer =
		| { id: number; drag: Drag }
		| { id: number; mode: 'orbit' | 'pan'; start: V2; initial: Orbit; size: V2; scale: V2 };
	let pointer: Pointer | null = null;
	let pointerFrame = 0;
	let pointerPoint: V2 | undefined;
	function position(event: Pick<PointerEvent, 'clientX' | 'clientY'>): V2 {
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
			playing ||
			!motionReady ||
			scrub.position != null ||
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
		if (gesture.start(reference(parameters), { label })) {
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
		if (throughCamera) return;
		if (pointer || editState.closing || (event.target as Element).closest('.view-cube')) return;
		if (
			event.button === 2 ||
			event.button === 1 ||
			(event.button === 0 && (event.altKey || event.shiftKey))
		) {
			if (!canNavigate || cameraAnimating) return;
			const box = aperture.getBoundingClientRect();
			if (box.width === 0 || box.height === 0) return;
			prime(event, {
				id: event.pointerId,
				mode: event.button === 1 || event.shiftKey ? 'pan' : 'orbit',
				start: [event.clientX, event.clientY],
				initial: { ...orbit },
				size: viewport,
				scale: [viewport[0] / box.width, viewport[1] / box.height]
			});
		} else if (event.button === 0 && !(event.target as Element).closest('.gizmo, .handle-hit')) {
			aperture.focus({ preventScroll: true });
			const picked =
				targetObject(event.target) ?? (assembly && pickAttachment(view, position(event), objects));
			session.selectNode(picked?.node.node_id ?? scene.node_id);
		}
	}
	function pointerMove(event: PointerEvent) {
		if (!pointer || pointer.id !== event.pointerId) return;
		pointerPoint = [event.clientX, event.clientY];
		if (!pointerFrame) pointerFrame = requestAnimationFrame(presentPointer);
	}
	function presentPointer() {
		cancelAnimationFrame(pointerFrame);
		pointerFrame = 0;
		const point = pointerPoint;
		pointerPoint = undefined;
		if (!pointer || !point) return;
		const [clientX, clientY] = point;
		if ('drag' in pointer) {
			gesture.move(pointer.drag.value(position({ clientX, clientY })));
			return;
		}
		const { initial, start, mode, size, scale } = pointer;
		const delta: V2 = [(clientX - start[0]) * scale[0], (clientY - start[1]) * scale[1]];
		orbit =
			mode === 'orbit' ? orbitByPixels(initial, delta, size) : panByPixels(initial, delta, size);
	}
	function finish(cancel = false) {
		const active = pointer;
		if (!active) return;
		cancelAnimationFrame(pointerFrame);
		pointerFrame = 0;
		pointerPoint = undefined;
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
		pointerPoint = [event.clientX, event.clientY];
		presentPointer();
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
		const target = (base: number) => zoomLogDistance(base, logDelta, 0.35, external ? 1e8 : 1600);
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
		animate(fit(orbit, [object]));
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
	function fit(from: Orbit, items: SpatialObject[]) {
		const bounds = items.map((object) => {
			const box = object.attachment?.bounds;
			if (box)
				return {
					center: box.min.map((n, i) => (n + box.max[i]) / 2) as V3,
					radius: Math.hypot(...box.max.map((n, i) => n - box.min[i])) / 2
				};
			return {
				center: object.position,
				radius: objectRadius(object)
			};
		});
		const aspect = viewport[0] / viewport[1];
		const next = frameAll(from, bounds, aspect);
		if (!external) return next;
		const extent = Math.max(
			...bounds.map((b) => Math.hypot(...b.center.map((v, i) => v - next.target[i])) + b.radius)
		);
		return { ...next, distance: Math.max(1, (extent * 2.85) / Math.min(1, aspect)) };
	}
	let framed: number | null = null;
	$effect(() => {
		const revision = extension?.revision;
		if (!revision || revision === framed || !objects.length || !apertureWidth || !apertureHeight)
			return;
		framed = revision;
		orbit = untrack(() => fit(home(), objects));
	});
	function goHome() {
		if (pointer || !canNavigate || editState.active) return;
		aperture.focus({ preventScroll: true });
		animate(fit(home(), objects), 330);
	}
	function setTool(next: Tool) {
		if (pointer || editState.active || fixedTool) return;
		if (!immersiveSelection) tool = next;
		else if (next !== 'scale') immersiveTool = next;
	}
	function key(event: KeyboardEvent) {
		if (throughCamera) return;
		const target = event.target as HTMLElement;
		if (target.closest('input, textarea, select, [contenteditable="true"]')) return;
		if (
			external &&
			selection?.cameraPose &&
			target === aperture &&
			!event.ctrlKey &&
			!event.altKey &&
			!event.metaKey
		) {
			const key = event.key.toLowerCase();
			const axes: Record<string, [number, number]> = {
				a: [0, -1],
				d: [0, 1],
				w: [2, 1],
				s: [2, -1],
				q: [1, -1],
				e: [1, 1]
			};
			if (axes[key]) {
				event.preventDefault();
				event.stopPropagation();
				const [index, sign] = axes[key];
				const delta = selection.cameraPose.basis[index].map(
					(v) => v * sign * (event.shiftKey ? 2 : 0.2)
				);
				if (
					pointer ||
					editState.active ||
					session.hasActiveEditSession ||
					playing ||
					!motionReady ||
					scrub.position != null
				)
					return;
				const parameters: Reference['parameters'] = [];
				const values: Drag['initial']['values'] = [];
				for (const node of [selection.params.translation, selection.params.cameraTarget]) {
					const initial = node?.data.param.value;
					if (!node || initial?.kind !== 'vec3') continue;
					parameters.push({ id: node.node_id, uuid: node.uuid });
					values.push({
						kind: 'vec3',
						value: initial.value.map((x, i) => x + delta[i]) as [number, number, number]
					});
				}
				if (
					parameters.length &&
					gesture.start(reference(parameters), { label: 'Move output camera and target' })
				) {
					gesture.move({ values });
					gesture.finish();
				}
				return;
			}
		}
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
		scrub.seek(0, 'cancel');
		finish(true);
	});
</script>

{#snippet navigation()}
	<div class="viewport-toolbar" role="group" aria-label="Viewport controls">
		{#if external && hasCamera}
			<button
				class="view-button"
				aria-label="Preview output camera"
				title="Preview output camera"
				aria-pressed={throughCamera}
				disabled={!channel || editState.active}
				onclick={() => {
					finish(true);
					throughCamera = !throughCamera;
				}}>
				<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.cameraPreview} /></svg>
			</button>
		{/if}
		{#if !throughCamera}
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
			{#if selection?.attachment?.fields?.pivot != null && transformTool === 'move'}
				<button
					class="view-button pivot-tool"
					aria-pressed={pivotMode}
					title="Move the pivot and keep the surface in place at this frame"
					disabled={editState.active}
					onclick={() => (pivotRow = pivotMode ? undefined : selection?.node.uuid)}>Pivot</button>
			{/if}
			{#if selection?.cameraPose && transformTool === 'move'}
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
			{#if external && hasCamera}
				<button
					class="view-button"
					aria-label="Camera guides"
					title="Show camera and frustum"
					aria-pressed={showCameraGuides}
					onclick={() => (showCameraGuides = !showCameraGuides)}>
					<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.camera} /></svg>
				</button>
			{/if}
			{#if selection?.cameraPose && !external}
				<label class="path-range" title="Camera path range in seconds, past and future">
					<span>Path</span>
					<input
						type="range"
						aria-label="Camera path range"
						aria-valuetext={`${cameraPathRange} seconds`}
						min={0.25}
						max={6}
						step={0.25}
						bind:value={cameraPathRange} />
				</label>
			{/if}
		{/if}
	</div>
{/snippet}

<div class="viewport-controls" role="presentation" onkeydown={key}>
	<div class="editor-body">
		<ParticleOutliner
			linkedObject={sequenceId || assembly ? selection?.node.node_id : undefined}
			{assembly}
			collection={extension?.collection}
			refresh={extension?.refresh}
			animated={!!motion?.links.length}
			{playing}
			{external}
			menus={extension?.menus}
			catalog={extension?.items}
			behavior={extension?.behavior}
			objects={authoredObjects}
			{session}
			{media}
			{scene}
			{gizmoNodes}
			{hiddenGizmos}
			{overriddenGizmos}
			bind:filters={gizmoFilters} />
		<div class="editor-canvas particle-canvas">
			{#if timelineFps && timeline}
				{@const frame = Math.round((framePosition * timelineFps) / 1000)}
				<div class="motion-controls" role="group" aria-label="Scene animation">
					<button
						class="view-button"
						disabled={editState.active}
						aria-label={playing ? 'Pause scene' : 'Play scene'}
						onclick={() => movePlayhead(playing ? 'pause' : 'play')}>
						<svg aria-hidden="true" viewBox="0 0 16 16"
							><path d={playing ? 'M3 2h4v12H3zm6 0h4v12H9z' : 'M3 1l11 7-11 7z'} /></svg>
					</button>
					<input
						aria-label="Scene frame"
						type="range"
						min="0"
						max={frames}
						value={frame}
						disabled={editState.active || playing}
						onpointerdown={(e) => {
							if (e.button === 0) sliderDrag = { id: e.pointerId, moved: false };
						}}
						oninput={(e) => slideFrame(e.currentTarget)}
						onpointerup={(e) => endFrameSlide(e, false)}
						onpointercancel={(e) => endFrameSlide(e, true)}
						onlostpointercapture={(e) => endFrameSlide(e, true)} />
					<output class="frame-counter" style:--frame-digits={String(frames).length}>
						<span>{frame}</span> / {frames}
					</output>
					{#if !assembly}
						<button
							class="view-button motion-mode"
							aria-label="Keyframe mode"
							aria-pressed={keyMode}
							disabled={editState.active}
							title={keyMode
								? 'Drag to key the active track at this frame'
								: 'Drag to offset the entire motion'}
							onclick={() => (keyMode = !keyMode)}>
							<svg aria-hidden="true" viewBox="0 0 16 16"><path d="M8 1l7 7-7 7-7-7z" /></svg>
							{keyMode ? 'Keyframe' : 'Offset'}</button>
					{/if}
				</div>
			{/if}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The 3D application owns keyboard framing and pointer capture; the scene list provides button navigation.) -->
			<div
				class="aperture"
				role="application"
				aria-label={external ? 'Scene 3D viewport' : 'Particle 3D viewport'}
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
					const object =
						targetObject(e.target) ?? (assembly && pickAttachment(view, position(e), objects));
					if (object) frameObject(object);
				}}
				use:wheel
				oncontextmenu={(e) => e.preventDefault()}>
				{#if channel}
					<VideoPreview
						session={owner.session}
						source={video.wire}
						rasterParameters={native && !throughCamera ? parameters : undefined}
						browserFill={!native && !throughCamera}
						onextent={video.onextent}
						lifetime={session.projectGeneration ?? 0}
						label={throughCamera
							? 'Output camera'
							: external
								? 'Scene draft'
								: 'Live particle simulation'}>
						{#if renderMessage && !diagnostics}<PreviewMessage message={renderMessage} />{/if}
					</VideoPreview>
				{:else}
					<div class="offline">No particle channel.</div>
				{/if}
				{#if !throughCamera}
					<ViewportGrid {orbit} {view} visible={showGuides} />
				{/if}
				{#if !throughCamera && (showGuides || (external && showCameraGuides && hasCamera))}
					<svg
						aria-hidden="true"
						viewBox={`0 0 ${viewport.join(' ')}`}
						preserveAspectRatio="none"
						class="guides">
						{#each visibleObjects.filter(({ pattern }) => pattern) as object (object.node.uuid)}
							{@const active = session.isNodeEnabledInHierarchy(object.node.node_id)}
							<g class="member-guides" data-particle-members={object.node.uuid}>
								{#each object.pattern!.templates as template (template.node.uuid)}
									{@const enabled =
										active && session.isNodeEnabledInHierarchy(template.node.node_id)}
									<g class:inactive={!enabled} style:--wire={colorFor[template.kind]}>
										{#each memberGuides(object, template, enabled ? groupPhases : null, outputAspect) as { index, position, wires, outerWires } (index)}
											{@const at = project(view, position)}
											{@const outerPath = wirePath(outerWires)}
											<g data-particle-member={index}>
												{#if outerPath}<path class="wire outer-fade" d={outerPath} />{/if}
												<path class="wire" d={wirePath(wires)} />
												{#if at}<circle class="marker" cx={at[0]} cy={at[1]} r="2.5" />{/if}
											</g>
										{/each}
									</g>
								{/each}
							</g>
						{/each}
						{#each projected as { object, at, path, outerPath } (object.node.uuid)}
							{@const chosen = selection?.node.uuid === object.node.uuid}
							<g
								data-particle-pick={object.node.uuid}
								data-camera-guide={external && object.kind === 'camera' ? '' : undefined}
								class:chosen
								class:inactive={!session.isNodeEnabledInHierarchy(object.node.node_id)}
								style:--wire={colorFor[object.kind]}>
								{#if outerPath}<path class="wire outer-fade" d={outerPath} />{/if}
								<path class="wire" d={path} />
								<path class="hit" d={outerPath ? `${path} ${outerPath}` : path} />
								{#if at}
									{#if external && object.kind === 'camera'}
										<path
											class="camera-marker"
											transform={`translate(${at[0] - 8} ${at[1] - 8})`}
											d={viewportIcons.camera} />
									{:else}
										<circle class="marker" cx={at[0]} cy={at[1]} r={chosen ? 6 : 5} />
									{/if}
									<circle class="marker-hit" cx={at[0]} cy={at[1]} r="12" />
									{#if chosen}<text x={at[0] + 10} y={at[1] - 12}>{object.node.meta.label}</text
										>{/if}
								{/if}
							</g>
							{#if object.cameraPose && !external}
								<OutputCameraPreview
									{session}
									{object}
									{view}
									aspect={outputAspect}
									pathRange={cameraPathRange} />
							{/if}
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
			{#if editorFps && !throughCamera}
				<output
					class="editor-rate"
					aria-label="3D draft target frame rate"
					title="Configured render target for the 3D draft">
					3D target · {editorFps} fps
				</output>
			{/if}
			{#if !throughCamera}<ViewCube
					{view}
					active={activeFace}
					transitioning={cameraAnimating}
					disabled={!canNavigate || editState.active}
					onsnap={snap} />{/if}
			{#if editState.error || seekError}
				<div class="particle-edit-error" role="alert">{editState.error || seekError}</div>
			{/if}
		</div>
	</div>
</div>
{#if definition}
	{#key definition.uuid}
		<BehaviorEditor
			{external}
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
	.editor-rate {
		position: absolute;
		bottom: 0.5rem;
		right: 0.5rem;
		background: #222630f2;
		color: #d7deeb;
		border-radius: 0.25rem;
		padding: 0.15rem 0.35rem;
		font-size: 0.72rem;
		font-variant-numeric: tabular-nums;
		pointer-events: none;
	}
	.motion-controls {
		position: absolute;
		z-index: 3;
		bottom: 0.6rem;
		left: 50%;
		translate: -50% 0;
		display: flex;
		align-items: center;
		gap: 0.45rem;
		background: #222630f2;
		color: #d7deeb;
		border: 1px solid #737d8e60;
		border-radius: 0.5rem;
		width: min(30rem, max(15rem, 100% - 8rem));
		padding: 0.2rem;
		font-size: 0.75rem;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.motion-controls input {
		min-width: 0;
		flex: 1;
		accent-color: var(--gc-color-selection);
	}
	.motion-controls ~ .editor-rate,
	.motion-controls ~ .particle-edit-error {
		bottom: 3.35rem;
	}
	.particle-canvas:has(.particle-edit-error) .editor-rate {
		display: none;
	}
	.frame-counter {
		flex: none;
		inline-size: calc((var(--frame-digits) * 2 + 3) * 1ch);
		font-family: var(--font-mono, monospace);
	}
	.frame-counter span {
		display: inline-block;
		inline-size: calc(var(--frame-digits) * 1ch);
		text-align: end;
	}
	.motion-controls .motion-mode {
		width: 6rem;
		display: flex;
		gap: 0.25rem;
		justify-content: center;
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
	.view-button.pivot-tool {
		width: auto;
		padding-inline: 0.45rem;
		font-size: 0.75rem;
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
	.path-range {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		padding: 0 0.35rem;
		border-left: 1px solid #9abaff25;
		font-size: 0.68rem;
	}
	.path-range input {
		width: 3.75rem;
		margin: 0;
		accent-color: #9abaff;
		cursor: pointer;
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
	.guides .camera-marker {
		fill: var(--wire);
	}
	.wire,
	.marker {
		stroke: var(--wire);
		stroke-width: 1.2;
		opacity: 0.65;
	}
	.outer-fade {
		stroke-opacity: 0.3;
	}
	.member-guides {
		pointer-events: none;
	}
	.member-guides .wire {
		stroke-width: 1;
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
