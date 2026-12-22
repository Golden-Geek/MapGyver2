// Translate a package's typed bindings into the same spatial objects as native scenes.
import { untrack } from 'svelte';
import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
import { children, objectFor, type SpatialObject } from './scene';
import { type V3 } from './geometry';

import { spatialObjects, type Motion, type SpatialBindings } from './spatial-bindings';

interface ModifierType {
	label: string;
	collection: number;
	bindings: Record<string, string>;
	programs: string[];
}
interface Info {
	motion?: Motion;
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
export function extensionScene(session: WorkbenchSession, media: UiNodeDto, root: UiNodeDto) {
	let info = $state.raw<Info | null>(null);
	let problem = $state('');
	$effect(() => {
		let stopped = false,
			timer: ReturnType<typeof setTimeout>;
		async function refresh() {
			try {
				const next = (await session.invokeAppOperation(
					{
						kind: 'invokeAppOperation',
						namespace: 'mapgyver.media',
						operation: 'spatialScene',
						payload: { media: media.node_id }
					},
					undefined,
					{ activity: 'background' }
				)) as Info | null;
				if (stopped) return;
				if (JSON.stringify(next) !== JSON.stringify(info)) info = next;
				problem = next?.failure ? (next.message ?? '') : '';
			} catch (e) {
				if (!stopped) problem = String(e);
			}
			if (!stopped)
				timer = setTimeout(refresh, info?.motion?.playing ? 16 : info?.motion ? 85 : 600);
		}
		untrack(() => void refresh());
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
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
	const objects = $derived.by(() => {
		const result: SpatialObject[] = [];
		if (!info) return result;
		if (info.spatial)
			return spatialObjects(session, root, info.spatial, info.collection, info.motion?.pose);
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
			const object = objectFor(session, model, 0, {
				kind: 'spatial',
				roles: {
					translation: control('position'),
					rotation: control('rotation'),
					extent: control('scale')
				},
				unitExtent: extent
			});
			if (object) result.push(object);
		}
		const camera = parentOf(control('eye'));
		if (camera) {
			const object = objectFor(session, camera, 0, {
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
			});
			if (object) result.push(object);
		}
		for (const row of rows) {
			const object = objectFor(session, row, 0, {
				kind: 'field',
				roles: {
					translation: rowField(row, 'position'),
					rotation: rowField(row, 'rotation'),
					radius: rowField(row, 'radius')
				},
				fields: { global: rowField(row, 'global'), field: rowField(row, 'mode') }
			});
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
			return info?.motion;
		},
		get rows() {
			return rows;
		},
		get objects() {
			return objects;
		},
		get revision() {
			return info?.spatial ? root.node_id : info?.draftCount ? info.revision : null;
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
