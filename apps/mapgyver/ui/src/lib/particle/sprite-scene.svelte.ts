// Translate a package's typed bindings into the same spatial objects as native scenes.
import { untrack } from 'svelte';
import type { ParamValue, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { children, objectFor, type SpatialObject } from './scene';
import { type V3 } from './geometry';
import { graphObjects, type Assembly } from './attachment-graph';

import { bindSpatialObjects, type Motion, type SpatialBindings } from './spatial-bindings';

interface ModifierType {
	label: string;
	collection: number;
	bindings: Record<string, string>;
	programs: string[];
}
interface Info extends Partial<Assembly> {
	controls?: Record<string, number>;
	spatial?: SpatialBindings;
	collection?: string[] | null;
	modifierTypes?: ModifierType[];
	unitFactors?: Record<string, number>;
	draftCount?: number;
	bounds?: V3;
	revision?: number;
	message?: string;
	failure?: boolean;
	error?: string;
}

interface MotionWindow {
	frames: Motion['pose'][];
	rate: number;
	ageMs: number;
	processingMs: number;
}

export function extensionScene(
	session: WorkbenchSession,
	media: UiNodeDto,
	root: UiNodeDto,
	preview: () => ReadonlyMap<number, ParamValue> | undefined
) {
	let info = $state.raw<Info | null>(null);
	let motion = $state.raw<Motion | undefined>(undefined);
	let motionWindow = $state.raw<{ samples: MotionWindow; start: number }>();
	let livePose = $state.raw<Motion['pose']>();
	let problem = $state('');
	const sequenceId = $derived(motion?.sequence);
	const timeline = $derived(
		sequenceId ? session.graph.state.nodesById.getByUuid(sequenceId) : undefined
	);
	function transport(name: string) {
		const control = timeline && children(session, timeline).find((node) => node.decl_id === name);
		return control?.data.kind === 'parameter' ? control.data.param.value : undefined;
	}
	const playingValue = $derived(transport('playing'));
	const transportPlaying = $derived(playingValue?.kind === 'bool' && playingValue.value);
	const pausedPosition = $derived.by(() => {
		if (transportPlaying) return undefined;
		const position = transport('position_ms');
		return position?.kind === 'float' ? position.value : undefined;
	});
	let readSoon: (() => void) | undefined;
	let readAfterCurrent: (() => Promise<void>) | undefined;
	$effect(() => {
		let stopped = false,
			timer: ReturnType<typeof setTimeout>;
		let description = '';
		let running: Promise<void> | undefined;
		let changed = false;
		async function read() {
			const start = performance.now();
			try {
				const fields = boundObjects?.fieldIds;
				const next = (await session.invokeAppOperation(
					{
						kind: 'invokeAppOperation',
						namespace: 'mapgyver.media',
						operation: 'spatialScene',
						payload: { media: media.node_id, ...(fields && { live: [...fields].slice(-512) }) }
					},
					undefined,
					{ activity: 'background' }
				)) as (Info & { motion?: Motion; motionWindow?: MotionWindow }) | null;
				if (stopped) return;
				const { motion: sample, motionWindow: window, ...metadata } = next ?? {};
				const received = performance.now();
				const encoded = JSON.stringify(metadata);
				if (description !== encoded) {
					description = encoded;
					info = next && metadata;
				}
				if (JSON.stringify(sample) !== JSON.stringify(motion)) motion = sample;
				motionWindow = window && {
					samples: window,
					start: received - window.ageMs - Math.max(0, received - start - window.processingMs) / 2
				};
				problem = next?.failure ? (next.message ?? '') : '';
			} catch (e) {
				if (!stopped) problem = String(e);
			}
		}
		function refresh() {
			clearTimeout(timer);
			if (stopped) return;
			running ??= read().finally(() => {
				running = undefined;
				if (stopped) return;
				const delay = changed
					? 0
					: motion?.playing && motionWindow
						? 130
						: motion?.playing
							? 16
							: 600;
				changed = false;
				timer = setTimeout(refresh, delay);
			});
			return running;
		}
		readSoon = () => {
			clearTimeout(timer);
			if (running) changed = true;
			else timer = setTimeout(refresh, 0);
		};
		readAfterCurrent = async () => {
			await running;
			await refresh();
		};
		untrack(refresh);
		return () => {
			stopped = true;
			clearTimeout(timer);
			readSoon = undefined;
			readAfterCurrent = undefined;
		};
	});
	$effect(() => {
		const window = motionWindow;
		if (!window) {
			livePose = undefined;
			return;
		}
		if (!transportPlaying) {
			livePose = undefined;
			return;
		}
		const {
			samples: { frames, rate },
			start
		} = window;
		let request = 0;
		function sample(now: number) {
			const frame = Math.min(
				frames.length - 1,
				Math.max(0, Math.floor(((now - start) * rate) / 1000))
			);
			livePose = frames[frame];
			if (frame < frames.length - 1) request = requestAnimationFrame(sample);
		}
		sample(performance.now());
		return () => cancelAnimationFrame(request);
	});
	const collections = $derived(
		(info?.modifierTypes ?? []).flatMap((spec) => {
			const node = session.getNodeData(spec.collection);
			return node ? [{ node, spec }] : [];
		})
	);
	const typeOf = (row: UiNodeDto) =>
		collections.find((c) => c.node.node_id === session.graph.state.parentById.get(row.node_id))
			?.spec;
	const order = (row: UiNodeDto) => {
		const data = rowField(row, 'order')?.data;
		return data?.kind === 'parameter' && data.param.value.kind === 'int'
			? data.param.value.value
			: 0;
	};
	const rows = $derived(
		collections.flatMap(({ node }) => children(session, node)).sort((a, b) => order(a) - order(b))
	);
	const read = (id?: number) => (id == null ? null : session.getNodeData(id));
	const control = (k: string) => read(info?.controls?.[k]);
	function rowField(row: UiNodeDto, key: string) {
		const path = typeOf(row)?.bindings[key];
		return path
			?.split('/')
			.reduce<UiNodeDto | undefined>(
				(node, segment) => node && children(session, node).find((c) => c.decl_id === segment),
				row
			);
	}
	type Graph = WorkbenchSession['graph']['state'];
	let previousGraph: Graph | undefined;
	let authoredRevision = 0;
	let timelineRevision = 0;
	function inSubtree(graph: Graph, id: number, rootId: number) {
		for (
			let ancestor: number | undefined = id;
			ancestor != null;
			ancestor = graph.parentById.get(ancestor)
		) {
			if (ancestor === rootId) return true;
		}
		return false;
	}
	const revisions = $derived.by(() => {
		const graph = session.graph.state;
		const before = previousGraph;
		previousGraph = graph;
		const sequence = timeline?.node_id;
		let authored = false;
		let animation = false;
		if (before) {
			graph.nodesById.forEachChange(before.nodesById, (id) => {
				authored ||= inSubtree(graph, id, root.node_id) || inSubtree(before, id, root.node_id);
				if (animation || sequence == null) return;
				// Position and play state are observed separately. Ignore transport feedback
				// here so playback can continue to use its rolling sample window.
				const node = graph.nodesById.get(id) ?? before.nodesById.get(id);
				if (
					node?.data.kind === 'parameter' &&
					graph.parentById.get(id) === sequence &&
					['position_ms', 'preview_position_ms', 'playing', 'cancel_preview'].includes(node.decl_id)
				)
					return;
				animation = inSubtree(graph, id, sequence) || inSubtree(before, id, sequence);
			});
		}
		return {
			spatial: authored ? ++authoredRevision : authoredRevision,
			animation: animation ? ++timelineRevision : timelineRevision
		};
	});
	const spatialRevision = $derived(revisions.spatial);
	const animationRevision = $derived(revisions.animation);
	$effect(() => {
		pausedPosition;
		spatialRevision;
		animationRevision;
		readSoon?.();
	});
	let previousBinding: ReturnType<typeof bindSpatialObjects> | null = null;
	const boundObjects = $derived.by(() => {
		const bindings = info?.spatial;
		if (!bindings) return (previousBinding = null);
		// A transform gesture can rebuild its guide from the captured binding and
		// the pointer sample while one authored update is in flight.
		if (preview() && previousBinding) return previousBinding;
		const collection = info?.collection;
		spatialRevision;
		session.selectedNodeId;
		return (previousBinding = untrack(() =>
			bindSpatialObjects(session, root, bindings, collection)
		));
	});
	const assembly = $derived(info?.graph ? (info as Assembly) : undefined);
	const objects = $derived.by(() => {
		const result: SpatialObject[] = [];
		if (!info) return result;
		if (assembly) return graphObjects(session, root, assembly, objectFor);
		const bound = boundObjects;
		const values = preview();
		if (bound) {
			let pose = livePose ?? motion?.pose;
			if (values?.size) {
				pose = { ...pose };
				for (const [id, value] of values) {
					if (value.kind === 'vec3') pose[id] = { Vec3: value.value };
					else if (value.kind === 'float') pose[id] = { Float: value.value };
				}
			}
			return untrack(() => bound.sample(pose));
		}
		function parentOf(field: UiNodeDto | null) {
			if (!field) return null;
			const parent = read(session.graph.state.parentById.get(field.node_id));
			if (parent?.node_id === root.node_id) return field;
			let object = parent;
			while (object) {
				const next = read(session.graph.state.parentById.get(object.node_id));
				if (!next || next.node_id === root.node_id) break;
				object = next;
			}
			return object;
		}
		const model = parentOf(control('position') ?? control('scale') ?? control('rotation'));
		const unit = (control('unit') ?? control('metersPerUnit'))?.data;
		const factor =
			unit?.kind !== 'parameter'
				? 1
				: unit.param.value.kind === 'enum'
					? (info.unitFactors?.[unit.param.value.value] ?? 1)
					: unit.param.value.kind === 'float'
						? unit.param.value.value
						: 1;
		if (model) {
			const extent = (info.bounds ?? [1, 1, 1]).map((v) => Math.max(v * factor, 0.001)) as V3;
			const object = objectFor(
				session,
				model,
				0,
				{
					kind: 'spatial',
					roles: {
						translation: control('position'),
						rotation: control('rotation'),
						extent: control('scale')
					},
					unitExtent: extent
				},
				values
			);
			if (object) result.push(object);
		}
		const camera = parentOf(control('eye'));
		if (camera) {
			const object = objectFor(
				session,
				camera,
				0,
				{
					kind: 'camera',
					roles: {
						translation: control('eye'),
						cameraTarget: control('target'),
						rotation: control('angles')
					},
					fields: {
						target_position: control('target'),
						field_of_view: control('fov'),
						view_height: control('span'),
						projection: control('projection'),
						roll: control('roll')
					},
					guideSize: Math.max(1, Math.hypot(...(info.bounds ?? [1, 1, 1])) * factor * 0.08)
				},
				values
			);
			if (object) result.push(object);
		}
		for (const row of rows) {
			const object = objectFor(
				session,
				row,
				0,
				{
					kind: 'field',
					roles: {
						translation: rowField(row, 'position'),
						rotation: rowField(row, 'rotation'),
						radius: rowField(row, 'radius')
					},
					fields: { global: rowField(row, 'global'), field: rowField(row, 'mode') }
				},
				values
			);
			if (object) {
				if (object.params.rotation && !object.fieldKind) object.fieldKind = typeOf(row)?.label;
				result.push(object);
			}
		}
		return result;
	});
	function source(id: number) {
		const row = rows.find((n) => n.node_id === id);
		if (row) {
			const mode = rowField(row, 'mode')?.data;
			if (
				mode?.kind === 'parameter' &&
				mode.param.value.kind === 'enum' &&
				typeOf(row)?.programs.includes(mode.param.value.value)
			)
				return null;
			return rowField(row, 'code');
		}
		const node = control('code');
		return node && (node.node_id === id || session.graph.state.parentById.get(node.node_id) === id)
			? node
			: null;
	}
	return {
		refresh: () => readAfterCurrent?.(),
		get assembly() {
			return assembly;
		},
		get collection() {
			return (
				assembly &&
				info?.collection?.reduce<UiNodeDto | undefined>(
					(node, id) => node && children(session, node).find((c) => c.decl_id === id),
					session.getNodeData(root.node_id) ?? undefined
				)
			);
		},
		get items() {
			const items = info?.spatial?.items;
			const parent =
				items &&
				info?.collection?.reduce<UiNodeDto | undefined>(
					(node, id) => node && children(session, node).find((c) => c.decl_id === id),
					session.getNodeData(root.node_id) ?? undefined
				);
			return items && parent ? { ...items, parent } : undefined;
		},
		get behavior() {
			return control('code');
		},
		get menus() {
			const next = 1 + Math.max(0, ...rows.map(order));
			return collections.flatMap(({ node, spec }) =>
				(node.creatable_user_items ?? []).map((item) => ({
					parent: node.node_id,
					item: {
						...item,
						label: spec.label,
						initial_params: spec.bindings.order
							? [
									...item.initial_params,
									{ decl_id: spec.bindings.order, value: { kind: 'int' as const, value: next } }
								]
							: item.initial_params
					}
				}))
			);
		},
		get motion() {
			return motion;
		},
		get rows() {
			return rows;
		},
		get objects() {
			return objects;
		},
		get authoredObjects() {
			return boundObjects?.objects ?? objects;
		},
		get revision() {
			return info?.spatial || assembly ? root.node_id : info?.draftCount ? info.revision : null;
		},
		get failure() {
			return problem;
		},
		get diagnostics() {
			return info?.error;
		},
		source
	};
}
