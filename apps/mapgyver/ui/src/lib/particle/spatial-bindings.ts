import { authoredRows } from '../media/authored-rows.ts';
import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
import { children, objectFor, type SpatialObject } from './scene';

export interface Motion {
	sequence: string;
	at: string;
	fps: number;
	playing: boolean;
	links: [number, number, number][];
	pose: Record<number, { Vec3?: [number, number, number]; Float?: number }>;
}

type Path = string[];
type Transform = { path: Path; position: Path; rotation: Path | null; scale: Path | null };
type Camera = { path: Path; eye: Path; target: Path; fov: Path | null; roll: Path | null };
export interface SpatialBindings {
	items?: {
		key: string | null;
		visibility: string | null;
		minimum: number;
		presets: { id: string; label: string }[];
	} | null;
	objects: Transform[];
	camera: Camera | null;
}
export type SceneItems = NonNullable<SpatialBindings['items']> & { parent: UiNodeDto };

// Resolve paths against the current graph so undo and row mutations keep the
// existing editor selection and gestures bound to live Golden parameters.
export function spatialObjects(
	session: WorkbenchSession,
	settings: UiNodeDto,
	bindings: SpatialBindings,
	collection?: Path | null,
	pose?: Motion['pose']
) {
	const result: SpatialObject[] = [];
	function at(parent: UiNodeDto, path: Path | null) {
		const field = path?.reduce<UiNodeDto | undefined>(
			(node, id) => node && children(session, node).find((child) => child.decl_id === id),
			parent
		);
		if (!field || field.data.kind !== 'parameter') return field;
		const sample = pose?.[field.node_id];
		if (!sample) return field;
		const param = field.data.param;
		const value =
			param.value.kind === 'vec3' && sample.Vec3
				? { ...param.value, value: sample.Vec3 }
				: param.value.kind === 'float' && sample.Float != null
					? { ...param.value, value: sample.Float }
					: param.value;
		return { ...field, data: { ...field.data, param: { ...param, value } } } satisfies UiNodeDto;
	}
	const root = session.getNodeData(settings.node_id);
	if (!root || root.uuid !== settings.uuid) return result;
	for (const binding of bindings.objects) {
		const owner = at(root, binding.path);
		if (!owner) continue;
		const rows =
			collection &&
			collection.length === binding.path.length &&
			collection.every((id, i) => binding.path[i] === id);
		for (const node of rows
			? authoredRows(owner, (n) => children(session, n)).map((r) => r.node)
			: [owner]) {
			const position = at(node, binding.position);
			if (!position) continue;
			const object = objectFor(session, node, 0, {
				kind: 'spatial',
				roles: {
					translation: position,
					rotation: at(node, binding.rotation),
					extent: at(node, binding.scale)
				}
			});
			if (object) result.push(object);
		}
	}
	const camera = bindings.camera;
	if (camera) {
		const owner = at(root, camera.path);
		if (!owner) return result;
		const eye = at(owner, camera.eye);
		const target = at(owner, camera.target);
		if (!eye || !target) return result;
		const object = objectFor(session, owner, 0, {
			kind: 'camera',
			roles: { translation: eye, cameraTarget: target },
			fields: {
				target_position: target,
				field_of_view: at(owner, camera.fov),
				roll: at(owner, camera.roll)
			}
		});
		if (object) result.push(object);
	}
	return result;
}
