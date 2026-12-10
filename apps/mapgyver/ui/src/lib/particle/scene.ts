import type { ParamValue, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { getPanelById, showPanel } from 'golden_ui/store/ui-panels';
import { mediaChannels } from '../media/hierarchy';
import type { ChannelReference } from '../media/generated/ChannelReference';
import {
	axes,
	basis,
	cross,
	length,
	normalize,
	origin,
	plus,
	radians,
	rotationAxes,
	scale,
	type Axis,
	type V3
} from './geometry';

export const sceneType = 'mapgyver.particle.scene';
export const behaviorDefinitionType = 'mapgyver.particle.behavior_definition';
export const behaviorInstanceType = 'mapgyver.particle.behavior_instance';
const kinds = {
	'mapgyver.particle.emitter': 'emitter',
	'mapgyver.particle.directional_force': 'directional',
	'mapgyver.particle.vortex': 'vortex',
	'mapgyver.particle.camera': 'camera'
} as const;
export type Kind = (typeof kinds)[keyof typeof kinds] | 'spatial';
export type Role = 'translation' | 'rotation' | 'extent' | 'radius';
const roles: Role[] = ['translation', 'rotation', 'extent', 'radius'];
const prefix = 'mapgyver.spatial.';
export const children = (session: WorkbenchSession, node: UiNodeDto) =>
	node.children.map((id) => session.getNodeData(id)).filter((child): child is UiNodeDto => !!child);
export const sceneOf = (session: WorkbenchSession, media: UiNodeDto) =>
	media.node_type === 'mapgyver.media'
		? children(session, media).find((child) => child.node_type === sceneType)
		: undefined;

export function selectedParticle(session: WorkbenchSession) {
	let node = session.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId);
	while (node) {
		const scene = sceneOf(session, node);
		if (scene) return { media: node, scene };
		const parent = session.graph.state.parentById.get(node.node_id);
		node = parent == null ? null : session.getNodeData(parent);
	}
	return null;
}

export function finalChannel(session: WorkbenchSession, media: UiNodeDto): ChannelReference | null {
	const channel = mediaChannels(media, (id) => session.getNodeData(id)).find((node) => {
		const all = children(session, node);
		return all.some(
			(child) =>
				child.decl_id === 'parameters' &&
				children(session, child).some(
					(p) =>
						p.decl_id === 'parameters/source_kind' &&
						p.data.kind === 'parameter' &&
						p.data.param.value.kind === 'enum' &&
						p.data.param.value.value === 'ParticleSystem'
				)
		);
	});
	return channel ? { media: media.uuid, channel: channel.uuid } : null;
}

export function openParticleEditor(session: WorkbenchSession, node: UiNodeDto) {
	if (!sceneOf(session, node)) return false;
	if (session.selectedNodeId !== node.node_id) session.selectNode(node.node_id);
	const panel = getPanelById('particle-editor');
	if (panel) panel.setActive();
	else
		showPanel({
			panelId: 'particle-editor',
			panelType: 'particleEditor',
			position: { referencePanelId: 'screen-warp', direction: 'within' }
		});
	return true;
}

type ParameterNode = UiNodeDto & { data: Extract<UiNodeDto['data'], { kind: 'parameter' }> };
export interface SpatialObject {
	node: UiNodeDto;
	kind: Kind;
	shape: 'Point' | 'Directional' | 'Box';
	params: Partial<Record<Role, ParameterNode>>;
	position: V3;
	rotation: V3;
	extent: V3;
	radius: number;
	spread: number;
	field: number;
	ortho: number;
}

export function objectFor(
	session: WorkbenchSession,
	node: UiNodeDto,
	directionIndex: number
): SpatialObject | null {
	if (node.node_type === behaviorDefinitionType) return null;
	const params: SpatialObject['params'] = {};
	const values = new Map<string, ParamValue>();
	for (const child of children(session, node)) {
		if (child.data.kind !== 'parameter') continue;
		values.set(child.decl_id, child.data.param.value);
		for (const role of roles)
			if (child.meta.tags?.includes(prefix + role)) {
				// Role metadata, rather than a node-kind/field switch, is the gizmo contract.
				const kind = child.data.param.value.kind;
				if (kind === (role === 'radius' ? 'float' : 'vec3')) params[role] = child as ParameterNode;
			}
	}
	const kind =
		kinds[node.node_type as keyof typeof kinds] ?? (Object.keys(params).length ? 'spatial' : null);
	if (!kind) return null;
	const vec = (role: Role, fallback: V3 = origin): V3 => {
		const value = params[role]?.data.param.value;
		return value?.kind === 'vec3' ? value.value : fallback;
	};
	const num = (value: ParamValue | undefined, fallback: number) =>
		value?.kind === 'float' ? value.value : fallback;
	const shape = values.get('shape');
	const projection = values.get('projection');
	return {
		node,
		kind,
		shape:
			shape?.kind === 'enum' && (shape.value === 'Directional' || shape.value === 'Box')
				? shape.value
				: 'Point',
		params,
		position: vec(
			'translation',
			kind === 'directional'
				? [-1.6 + (directionIndex % 4) * 1.05, 2.4 + Math.floor(directionIndex / 4) * 0.75, 0]
				: origin
		),
		rotation: vec('rotation'),
		extent: vec('extent', [1, 1, 1]),
		radius: num(params.radius?.data.param.value, 1),
		spread: num(values.get('spread'), 0),
		field: num(values.get('field_of_view'), 48),
		ortho:
			projection?.kind === 'enum' && projection.value === 'Orthographic'
				? num(values.get('view_height'), 5.34) / 2
				: 0
	};
}

export const roleEnabled = (object: SpatialObject, role: Role) => {
	const param = object.params[role];
	if (
		!param ||
		param.data.param.read_only ||
		(param.data.param.control?.mode && param.data.param.control.mode !== 'manual')
	)
		return false;
	if (object.kind === 'emitter') {
		if (role === 'rotation' && object.shape === 'Point') return false;
		if (role === 'extent' && object.shape !== 'Box') return false;
	}
	return true;
};

export type Wire = [V3, V3];
export const colorFor: Record<Kind, string> = {
	emitter: '#7de4cd',
	directional: '#f4c27e',
	vortex: '#c3a6ff',
	camera: '#9abaff',
	spatial: '#f4c27e'
};
const path = (points: V3[]): Wire[] => points.slice(1).map((point, i) => [points[i], point]);
function corners(at: V3, right: V3, up: V3) {
	return [
		plus(at, plus(right, up)),
		plus(at, plus(scale(right, -1), up)),
		plus(at, scale(plus(right, up), -1)),
		plus(at, plus(right, scale(up, -1)))
	];
}
const loop = (points: V3[]) => path([...points, points[0]]);

export function circle(at: V3, right: V3, up: V3, radius: number, slices = 40): V3[] {
	return Array.from({ length: slices }, (_, i) => {
		const phase = (i * 2 * Math.PI) / slices;
		return plus(
			at,
			plus(scale(right, radius * Math.cos(phase)), scale(up, radius * Math.sin(phase)))
		);
	});
}

export function shapeWires(object: SpatialObject, aspect: number): Wire[] {
	const { position: at, rotation, extent, kind, shape, radius, spread, field, ortho } = object;
	const [right, up, forward] = basis(rotation);
	const result: Wire[] = [];
	if (kind === 'camera') {
		const rectangle = (depth: number) => {
			const half = ortho || Math.tan((field / 2) * radians) * depth;
			return corners(plus(at, scale(forward, depth)), scale(right, half * aspect), scale(up, half));
		};
		const near = rectangle(0.1),
			far = rectangle(1.75);
		return [...loop(near), ...loop(far), ...far.map((p, i): Wire => [p, ortho ? near[i] : at])];
	}
	if (paramsSpherical(object)) {
		result.push(
			...loop(circle(at, right, up, radius)),
			...loop(circle(at, right, forward, radius)),
			...loop(circle(at, up, forward, radius))
		);
	}
	if (kind === 'directional' || kind === 'vortex' || (kind === 'emitter' && shape !== 'Point')) {
		const tip = plus(at, scale(forward, 0.95));
		result.push(
			[at, tip],
			...path([
				plus(tip, plus(scale(right, 0.16), scale(forward, -0.25))),
				tip,
				plus(tip, plus(scale(right, -0.16), scale(forward, -0.25)))
			])
		);
	}
	if ((kind === 'emitter' && shape === 'Box') || (kind === 'spatial' && object.params.extent)) {
		const box = (sign: number) =>
			corners(
				plus(at, scale(forward, (sign * extent[2]) / 2)),
				scale(right, extent[0] / 2),
				scale(up, extent[1] / 2)
			);
		const front = box(1),
			back = box(-1);
		result.push(...loop(front), ...loop(back), ...front.map((p, i): Wire => [p, back[i]]));
	}
	if (kind === 'emitter' && shape === 'Point') {
		for (const axis of axes)
			result.push([plus(at, scale(axis, -0.13)), plus(at, scale(axis, 0.13))]);
	}
	if (kind === 'emitter' && shape !== 'Box' && spread > 0) {
		const [r, u, f] = shape === 'Point' ? basis([90, 0, 0]) : [right, up, forward];
		const cone = circle(
			plus(at, scale(f, 0.85 * Math.cos(spread * radians))),
			r,
			u,
			0.85 * Math.sin(spread * radians),
			24
		);
		result.push(...loop(cone), ...[0, 6, 12, 18].map((i): Wire => [at, cone[i]]));
	}
	return result;
}

const paramsSpherical = (object: SpatialObject) => !!object.params.radius;
export function framingRadius(object: SpatialObject) {
	if (paramsSpherical(object)) return object.radius;
	if (object.params.extent && (object.kind !== 'emitter' || object.shape === 'Box'))
		return length(object.extent) / 2;
	if (object.kind === 'camera') return Math.max(1.7, object.ortho * 1.78);
	return object.kind === 'emitter' && object.shape === 'Point' ? 0.5 : 1;
}

export interface Handle {
	role: Role;
	index: Axis;
	axis: V3;
	point: V3;
	wire: Wire[];
}
export function handles(object: SpatialObject, size: number): Handle[] {
	const { position: at, rotation, extent, radius } = object;
	const result: Handle[] = [];
	const [right, up, forward] = basis(rotation);
	for (const role of roles) {
		if (!roleEnabled(object, role)) continue;
		const directions =
			role === 'rotation'
				? rotationAxes(rotation)
				: role === 'translation'
					? axes
					: [right, up, scale(forward, -1)];
		for (let index = 0 as Axis; index < (role === 'radius' ? 1 : 3); index++) {
			const axis = directions[index];
			if (role === 'rotation') {
				const u = normalize(cross(axis, axes[(index + 1) % 3]));
				const v = cross(axis, u);
				const ring = circle(at, u, v, size * 1.42);
				result.push({ role, index, axis, point: ring[3 + index * 6], wire: loop(ring) });
			} else {
				const distance = role === 'extent' ? extent[index] / 2 : role === 'radius' ? radius : size;
				const point = plus(at, scale(axis, distance));
				result.push({ role, index, axis, point, wire: [[at, point]] });
			}
		}
	}
	return result;
}
