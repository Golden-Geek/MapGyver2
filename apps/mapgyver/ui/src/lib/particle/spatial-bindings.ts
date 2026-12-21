import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
import { children, objectFor, type SpatialObject } from './scene';

type Path = string[];
type Transform = { path: Path; position: Path; rotation: Path | null; scale: Path | null };
type Camera = { path: Path; eye: Path; target: Path; fov: Path | null; roll: Path | null };
export interface SpatialBindings {
	objects: Transform[];
	camera: Camera | null;
}

// Resolve paths against the current graph so undo and row mutations keep the
// existing editor selection and gestures bound to live Golden parameters.
export function spatialObjects(
	session: WorkbenchSession,
	settings: UiNodeDto,
	bindings: SpatialBindings,
	collection?: Path | null
) {
	const result: SpatialObject[] = [];
	function at(parent: UiNodeDto, path: Path | null) {
		return path?.reduce<UiNodeDto | undefined>(
			(node, id) => node && children(session, node).find((child) => child.decl_id === id),
			parent
		);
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
		for (const node of rows ? children(session, owner) : [owner]) {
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
