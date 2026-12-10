import type { ParamValue, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { mediaChannels } from '../media/hierarchy';
import type { ChannelReference } from '../media/generated/ChannelReference';
import {
	axes,
	basis,
	circle,
	length,
	outputCamera,
	origin,
	plus,
	radians,
	scale,
	type V2,
	type V3
} from './geometry';

export const sceneType = 'mapgyver.particle.scene';
export const particleFolderType = 'mapgyver.particle.folder';
export const particleSettingsType = 'mapgyver.particle.particles';
export const fieldForceType = 'mapgyver.particle.field_force';
export const behaviorDefinitionType = 'mapgyver.particle.behavior_definition';
export const behaviorInstanceType = 'mapgyver.particle.behavior_instance';
export const patternType = 'mapgyver.particle.group_pattern';
const kinds = {
	'mapgyver.particle.emitter': 'emitter',
	'mapgyver.particle.directional_force': 'directional',
	'mapgyver.particle.vortex': 'vortex',
	[fieldForceType]: 'field',
	'mapgyver.particle.emitter_group': 'group',
	'mapgyver.particle.force_group': 'group',
	'mapgyver.particle.camera': 'camera'
} as const;
export type Kind = (typeof kinds)[keyof typeof kinds] | 'spatial';
const roleKinds = {
	translation: 'vec3',
	cameraTarget: 'vec3',
	rotation: 'vec3',
	extent: 'vec3',
	radius: 'float',
	plane: 'vec2',
	torusInner: 'float',
	torusTube: 'float',
	patternSize: 'float'
} as const;
export type Role = keyof typeof roleKinds;
const roles = Object.keys(roleKinds) as Role[];
const prefix = 'mapgyver.spatial.';
export const children = (session: WorkbenchSession, node: UiNodeDto) =>
	node.children.map((id) => session.getNodeData(id)).filter((child): child is UiNodeDto => !!child);
export const particleParameterChildren = (session: WorkbenchSession, node: UiNodeDto) =>
	children(session, node).flatMap((child) =>
		child.node_type === 'folder' ? children(session, child) : [child]
	);
export function particleSceneObjects(session: WorkbenchSession, scene: UiNodeDto): UiNodeDto[] {
	const pending = children(session, scene).reverse();
	const result: UiNodeDto[] = [];
	while (pending.length) {
		const node = pending.pop()!;
		if (node.node_type === particleFolderType) pending.push(...children(session, node).reverse());
		else if (node.node_type !== particleSettingsType) result.push(node);
	}
	return result;
}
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

type ParameterNode = UiNodeDto & { data: Extract<UiNodeDto['data'], { kind: 'parameter' }> };
export interface SpatialObject {
	node: UiNodeDto;
	kind: Kind;
	shape: 'Point' | 'Directional' | 'Box' | 'Omni' | 'Plane' | 'Torus';
	params: Partial<Record<Role, ParameterNode>>;
	position: V3;
	rotation: V3;
	extent: V3;
	planeSize: V2;
	torusInner: number;
	torusTube: number;
	radius: number;
	globalForce: boolean;
	outerFade: boolean;
	spread: number;
	field: number;
	ortho: number;
	cameraPose?: ReturnType<typeof outputCamera>;
	cameraTarget?: V3;
	fieldKind?: string;
	pattern?: { shape: 'Circle' | 'Line'; count: number; size: number; phase: number };
}

export function objectFor(
	session: WorkbenchSession,
	node: UiNodeDto,
	directionIndex: number
): SpatialObject | null {
	if (node.node_type === behaviorDefinitionType) return null;
	const declaredKind = kinds[node.node_type as keyof typeof kinds];
	const items = children(session, node);
	const template = items.find((child) => child.decl_id === 'template');
	const pattern = items.find((child) => child.node_type === patternType);
	const groupParams =
		declaredKind === 'group' && pattern && template
			? [
					...children(session, pattern),
					...particleParameterChildren(session, template).filter((p) =>
						['position', 'local_force'].includes(p.decl_id.split('/').at(-1) ?? '')
					)
				]
			: null;
	const params: SpatialObject['params'] = {};
	const values = new Map<string, ParamValue>();
	for (const child of groupParams ?? particleParameterChildren(session, node)) {
		if (child.data.kind !== 'parameter') continue;
		values.set(child.decl_id.split('/').at(-1)!, child.data.param.value);
		for (const role of roles)
			if (child.meta.tags?.includes(prefix + role)) {
				// Role metadata, rather than a node-kind/field switch, is the gizmo contract.
				const kind = child.data.param.value.kind;
				if (kind === roleKinds[role]) params[role] = child as ParameterNode;
			}
	}
	const kind = declaredKind ?? (Object.keys(params).length ? 'spatial' : null);
	if (!kind) return null;
	const vec = (role: Role, fallback: V3 = origin): V3 => {
		const value = params[role]?.data.param.value;
		return value?.kind === 'vec3' ? value.value : fallback;
	};
	const num = (value: ParamValue | undefined, fallback: number) =>
		value?.kind === 'float' ? value.value : fallback;
	const shape = values.get('shape');
	const planeSize = values.get('plane_size');
	const projection = values.get('projection');
	const fieldKind = values.get('field');
	const count = values.get('count');
	const local = values.get('local_force');
	const globalForce = local?.kind === 'bool' && !local.value;
	const target = values.get('target_position');
	const cameraTarget: V3 | undefined =
		kind === 'camera' ? (target?.kind === 'vec3' ? target.value : [0, 0.5, 0]) : undefined;
	return {
		node,
		kind,
		shape:
			shape?.kind === 'enum' &&
			(shape.value === 'Directional' ||
				shape.value === 'Box' ||
				shape.value === 'Omni' ||
				shape.value === 'Plane' ||
				shape.value === 'Torus')
				? shape.value
				: 'Point',
		params,
		position: globalForce
			? origin
			: vec(
					'translation',
					kind === 'directional'
						? [-1.6 + (directionIndex % 4) * 1.05, 2.4 + Math.floor(directionIndex / 4) * 0.75, 0]
						: origin
				),
		rotation: vec('rotation'),
		cameraTarget,
		cameraPose: cameraTarget
			? outputCamera(
					vec('translation'),
					cameraTarget,
					num(values.get('pan'), 0),
					num(values.get('tilt'), 0)
				)
			: undefined,
		extent: vec('extent', [1, 1, 1]),
		planeSize: planeSize?.kind === 'vec2' ? planeSize.value : [2, 2],
		torusInner: num(values.get('torus_inner_radius'), 0.75),
		torusTube: num(values.get('torus_tube_radius'), 0.25),
		radius: num(params.radius?.data.param.value, 1),
		globalForce,
		outerFade: num(values.get('weight_fade'), 0) > 0 && num(values.get('outside_factor'), 0) > 0,
		spread: num(values.get('spread'), 0),
		field: num(values.get('field_of_view'), 48),
		fieldKind: fieldKind?.kind === 'enum' ? fieldKind.value : undefined,
		pattern:
			groupParams && !globalForce
				? {
						shape: shape?.kind === 'enum' && shape.value === 'Line' ? 'Line' : 'Circle',
						count: count?.kind === 'int' ? clampCount(count.value) : 2,
						size: num(values.get('size'), 2),
						phase: num(values.get('phase'), 0)
					}
				: undefined,
		ortho:
			projection?.kind === 'enum' && projection.value === 'Orthographic'
				? num(values.get('view_height'), 5.34) / 2
				: 0
	};
}

const clampCount = (value: number) => Math.min(8, Math.max(2, value));
export const fieldHasAxis = (kind?: string) =>
	kind != null && !['Radial', 'Perlin', 'Curl', 'Drag'].includes(kind);

export const roleEnabled = (object: SpatialObject, role: Role) => {
	if (role === 'cameraTarget' && !object.cameraTarget) return false;
	if (object.globalForce && (role === 'translation' || role === 'radius' || role === 'patternSize'))
		return false;
	const param = object.params[role];
	if (
		!param ||
		param.data.param.read_only ||
		(param.data.param.control?.mode && param.data.param.control.mode !== 'manual')
	)
		return false;
	if (object.kind === 'emitter') {
		if (role === 'rotation' && !orientedEmitter(object.shape)) return false;
		if (role === 'extent' && object.shape !== 'Box') return false;
		if (role === 'plane' && object.shape !== 'Plane') return false;
		if ((role === 'torusInner' || role === 'torusTube') && object.shape !== 'Torus') return false;
	}
	if (object.kind === 'field' && role === 'rotation' && !fieldHasAxis(object.fieldKind))
		return false;
	return true;
};

export type Wire = [V3, V3];
export const colorFor: Record<Kind, string> = {
	emitter: '#7de4cd',
	directional: '#f4c27e',
	vortex: '#c3a6ff',
	field: '#c3a6ff',
	group: '#ffcb85',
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
const orientedEmitter = (shape: SpatialObject['shape']) =>
	shape === 'Directional' || shape === 'Box' || shape === 'Plane' || shape === 'Torus';
const omniRadius = 0.5;

export function shapeWires(object: SpatialObject, aspect: number): Wire[] {
	const { position: at, rotation, extent, kind, shape, radius, spread, field, ortho } = object;
	const [right, up, forward] = basis(rotation);
	const result: Wire[] = [];
	if (object.pattern) {
		const { shape, size, count, phase } = object.pattern;
		if (shape === 'Circle') result.push(...loop(circle(at, right, up, size)));
		else result.push([plus(at, scale(right, -size / 2)), plus(at, scale(right, size / 2))]);
		// The guide shows the authored start layout. Live motion belongs to the GPU simulation.
		for (let member = 0; member < count; member++) {
			const cycle = phase + (shape === 'Circle' ? member / count : (0.5 * member) / (count - 1));
			const angle = 2 * Math.PI * cycle;
			const line = 0.5 - Math.abs(2 * (cycle - Math.floor(cycle)) - 1);
			const offset =
				shape === 'Circle'
					? plus(scale(right, Math.cos(angle) * size), scale(up, Math.sin(angle) * size))
					: scale(right, line * size);
			const memberAt = plus(at, offset);
			for (const axis of [right, up]) {
				const arm = scale(axis, Math.max(0.03, Math.min(0.13, size * 0.1)));
				result.push([plus(memberAt, scale(arm, -1)), plus(memberAt, arm)]);
			}
		}
		return result;
	}
	if (object.cameraPose) {
		const {
			eye,
			target,
			basis: [right, up, forward]
		} = object.cameraPose;
		const rectangle = (depth: number) => {
			const half = ortho || Math.tan((field / 2) * radians) * depth;
			return corners(
				plus(eye, scale(forward, depth)),
				scale(right, half * aspect),
				scale(up, half)
			);
		};
		const near = rectangle(0.1),
			far = rectangle(1.75);
		const crosshair = [right, up].map((axis): Wire => [
			plus(target, scale(axis, -0.14)),
			plus(target, scale(axis, 0.14))
		]);
		return [
			...loop(near),
			...loop(far),
			...far.map((p, i): Wire => [p, ortho ? near[i] : eye]),
			[eye, target],
			...crosshair
		];
	}
	if (object.params.radius && !object.globalForce) {
		for (const r of object.outerFade ? [radius, 2 * radius] : [radius]) {
			result.push(
				...loop(circle(at, right, up, r)),
				...loop(circle(at, right, forward, r)),
				...loop(circle(at, up, forward, r))
			);
		}
	}
	if (
		kind === 'directional' ||
		kind === 'vortex' ||
		fieldHasAxis(object.fieldKind) ||
		(kind === 'emitter' && orientedEmitter(shape))
	) {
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
	if (kind === 'emitter' && shape === 'Plane') {
		const [width, height] = object.planeSize;
		result.push(...loop(corners(at, scale(right, width / 2), scale(up, height / 2))));
	}
	if (kind === 'emitter' && shape === 'Torus') {
		const { torusInner: inner, torusTube: tube } = object;
		const major = inner + tube;
		result.push(...loop(circle(at, right, up, inner + 2 * tube)));
		if (inner > 0 && tube > 0) result.push(...loop(circle(at, right, up, inner)));
		if (tube > 0) {
			for (const sign of [-1, 1]) {
				result.push(...loop(circle(plus(at, scale(forward, sign * tube)), right, up, major)));
			}
			for (let i = 0; i < 8; i++) {
				const angle = (i * Math.PI) / 4;
				const radial = plus(scale(right, Math.cos(angle)), scale(up, Math.sin(angle)));
				result.push(...loop(circle(plus(at, scale(radial, major)), radial, forward, tube, 16)));
			}
		}
	}
	if (kind === 'emitter' && shape === 'Point') {
		for (const axis of axes)
			result.push([plus(at, scale(axis, -0.13)), plus(at, scale(axis, 0.13))]);
	}
	if (kind === 'emitter' && shape === 'Omni') {
		result.push(
			...loop(circle(at, axes[0], axes[1], omniRadius)),
			...loop(circle(at, axes[0], axes[2], omniRadius)),
			...loop(circle(at, axes[1], axes[2], omniRadius))
		);
	}
	if (kind === 'emitter' && (shape === 'Point' || shape === 'Directional') && spread > 0) {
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

export function framingRadius(object: SpatialObject) {
	if (object.pattern)
		return object.pattern.shape === 'Circle' ? object.pattern.size : object.pattern.size / 2;
	if (object.params.radius && !object.globalForce)
		return object.radius * (object.outerFade ? 2 : 1);
	if (object.params.extent && (object.kind !== 'emitter' || object.shape === 'Box'))
		return length(object.extent) / 2;
	if (object.kind === 'camera') return Math.max(1.7, object.ortho * 1.78);
	if (object.kind === 'emitter' && object.shape === 'Omni') return omniRadius;
	if (object.kind === 'emitter' && object.shape === 'Plane')
		return Math.hypot(...object.planeSize) / 2;
	if (object.kind === 'emitter' && object.shape === 'Torus')
		return object.torusInner + 2 * object.torusTube;
	return object.kind === 'emitter' && object.shape === 'Point' ? 0.5 : 1;
}
