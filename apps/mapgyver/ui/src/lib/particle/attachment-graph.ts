import type { ParamValue, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { NEAR_PLANE } from 'golden_ui/viewport-3d';
import { basis, dot, minus, planePoint, plus, type V2, type V3, type View } from './geometry.ts';
import type { objectFor, SpatialObject } from './scene';

type Guide = { id: string; form: string; center: V3; size: V3 };
export interface Attachment {
	id: string;
	node: number;
	parent: string | null;
	active: boolean;
	drawable: boolean;
	pin: V3;
	angles: V3;
	scale: number;
	fields: {
		position: number;
		rotation: number;
		scale: number;
		parent: number | null;
		pivot: number | null;
	} | null;
	bounds: { min: V3; max: V3 } | null;
	guide?: Guide;
}

export interface Assembly {
	guard: Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload'];
	at: string;
	reviewView: string;
	nodeHierarchy?: boolean;
	graph: Attachment[];
	camera: { eye: number; target: number; roll: number | null; fov: number | null } | null;
	guides: { items: Guide[]; eye: V3; target: V3; roll: number; fov: number | null };
}

export function graphObjects(
	session: WorkbenchSession,
	root: UiNodeDto,
	info: Assembly,
	create: typeof objectFor
) {
	const objects: SpatialObject[] = [];
	const guides = new Map(info.guides.items.map((guide) => [guide.id, guide]));
	function sampled(id: number | null, value: ParamValue) {
		const node = id == null ? null : session.getNodeData(id);
		if (node?.data.kind !== 'parameter' || node.data.param.value.kind !== value.kind) return null;
		const { param } = node.data;
		// The range belongs to the local field. The host checks it after inversion.
		return {
			...node,
			data: {
				...node.data,
				param: { ...param, value, constraints: { ...param.constraints, range: undefined } }
			}
		} satisfies UiNodeDto;
	}
	const point = (id: number, value: V3) => sampled(id, { kind: 'vec3', value });
	const number = (id: number | null, value: number) => sampled(id, { kind: 'float', value });
	for (const row of info.graph) {
		const node = session.getNodeData(row.node);
		const f = row.fields;
		if (!node || node.uuid !== row.id || !f) continue;
		const [x, y, z] = row.angles;
		const uniform = number(f.scale, row.scale);
		const object = create(session, node, 0, {
			kind: 'spatial',
			roles: {
				translation: point(f.position, row.pin),
				rotation: point(f.rotation, [-x, -y, z]),
				meshScale: uniform
			},
			fields: { mesh_scale: uniform }
		});
		if (!object) continue;
		const guide = guides.get(row.id);
		object.attachment = { ...row, guide: guide?.form === 'box' ? guide : undefined };
		objects.push(object);
	}
	const { camera, guides: pose } = info;
	if (camera) {
		const eye = point(camera.eye, pose.eye);
		const target = point(camera.target, pose.target);
		const parent = session.graph.state.parentById.get(camera.eye);
		const group = parent == null ? null : session.getNodeData(parent);
		const owner = group && group.node_id !== root.node_id ? group : eye;
		if (eye && target && owner) {
			const object = create(session, owner, 0, {
				kind: 'camera',
				roles: { translation: eye, cameraTarget: target },
				fields: {
					target_position: target,
					field_of_view: number(camera.fov, pose.fov ?? 48),
					roll: number(camera.roll, pose.roll)
				}
			});
			if (object) objects.push(object);
		}
	}
	return objects;
}

// Intersect the sampled oriented boxes along the same projection as the viewport.
// The distance parameter is depth along the view axis in both projection modes.
export function pickAttachment(view: View, pointer: V2, objects: SpatialObject[]) {
	const forward = view.basis[2];
	const start = planePoint(view, pointer, view.eye, forward);
	const next = planePoint(view, pointer, plus(view.eye, forward), forward);
	if (!start || !next) return;
	const direction = minus(next, start);
	let closest = Infinity;
	let selected: SpatialObject | undefined;
	for (const object of objects) {
		const row = object.attachment;
		if (!row?.active || !row.drawable || !row.guide) continue;
		const offset = minus(row.guide.center, start);
		let near = NEAR_PLANE,
			far = Infinity;
		for (const [i, axis] of basis(row.angles).entries()) {
			const delta = dot(offset, axis),
				rate = dot(direction, axis),
				half = row.guide.size[i] / 2;
			if (Math.abs(rate) < 1e-10) {
				if (Math.abs(delta) > half) {
					far = -Infinity;
					break;
				}
				continue;
			}
			const a = (delta - half) / rate,
				b = (delta + half) / rate;
			near = Math.max(near, Math.min(a, b));
			far = Math.min(far, Math.max(a, b));
			if (far < near) break;
		}
		if (near <= far && near < closest) {
			closest = near;
			selected = object;
		}
	}
	return selected;
}

export function assemblyRows(
	objects: SpatialObject[],
	term: string,
	openness: Record<string, boolean>
) {
	const members = new Map<string | null, SpatialObject[]>();
	const matches = new Set<string>();
	const byId = new Map(objects.map((o) => [o.node.uuid, o]));
	for (const object of objects) {
		const parent = object.attachment?.parent ?? null;
		const group = members.get(parent) ?? [];
		group.push(object);
		members.set(parent, group);
		if (term && object.node.meta.label.toLowerCase().includes(term)) {
			let current: SpatialObject | undefined = object;
			while (current && !matches.has(current.node.uuid)) {
				matches.add(current.node.uuid);
				current = byId.get(current.attachment?.parent ?? '');
			}
		}
	}
	const visible: { node: UiNodeDto; kind: string; level: number; expanded?: boolean }[] = [];
	function visit(parent: string | null, level: number) {
		for (const { node, kind } of members.get(parent) ?? []) {
			if (term && !matches.has(node.uuid)) continue;
			const expanded = members.has(node.uuid)
				? !!term || (openness[node.node_id] ?? true)
				: undefined;
			visible.push({ node, kind, level, expanded });
			if (expanded) visit(node.uuid, level + 1);
		}
	}
	visit(null, 0);
	return visible;
}
