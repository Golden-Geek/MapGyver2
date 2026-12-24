import type { ParamValue, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { mediaChannels } from '../media/hierarchy';
import type { ChannelReference } from '../media/generated/ChannelReference';
import { noiseOffset, type PatternNoise } from './pattern-noise';
import {
	axes,
	basis,
	circle,
	cross,
	length,
	minus,
	outputCamera,
	origin,
	plus,
	radians,
	scale,
	type Basis,
	type V2,
	type V3
} from './geometry';

export const sceneType = 'mapgyver.particle.scene';
export const particleFolderType = 'mapgyver.particle.folder';
export const particleSettingsType = 'mapgyver.particle.particles';
export const fieldForceType = 'mapgyver.particle.field_force';
export const emitterGroupType = 'mapgyver.particle.emitter_group';
export const forceGroupType = 'mapgyver.particle.force_group';
export const lightGroupType = 'mapgyver.particle.light_group';
export const opticalForceType = 'mapgyver.particle.optical_force';
export const opticalEmitterType = 'mapgyver.particle.optical_emitter';
export const behaviorDefinitionType = 'mapgyver.particle.behavior_definition';
export const behaviorInstanceType = 'mapgyver.particle.behavior_instance';
export const patternType = 'mapgyver.particle.group_pattern';
export const patternLayerType = 'mapgyver.particle.group_pattern_layer';
export const particleLightType = 'mapgyver.particle.light';
const kinds = {
	'mapgyver.particle.emitter': 'emitter',
	[opticalEmitterType]: 'emitter',
	[opticalForceType]: 'opticalForce',
	'mapgyver.particle.directional_force': 'directional',
	'mapgyver.particle.vortex': 'vortex',
	[fieldForceType]: 'field',
	[emitterGroupType]: 'group',
	[forceGroupType]: 'group',
	[lightGroupType]: 'group',
	[particleLightType]: 'light',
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
	meshScale: 'float',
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
interface PatternLayout {
	id: string;
	shape: 'Circle' | 'Line';
	size: number;
	rotation: V3;
	phase: number;
	weight: number;
	blend: 'Add' | 'Mix' | 'Subtract';
	orient: boolean;
	noise?: PatternNoise;
}

function patternNoise(fields: ReadonlyMap<string, ParamValue>): PatternNoise | undefined {
	const shape = fields.get('shape');
	if (shape?.kind !== 'enum' || shape.value !== 'Perlin Noise') return;
	const volume = fields.get('noise_volume');
	const radius = fields.get('noise_radius');
	const extent = fields.get('noise_extent');
	const seed = fields.get('noise_seed');
	const sphere = volume?.kind === 'enum' && volume.value === 'Sphere';
	const r = radius?.kind === 'float' ? radius.value : 2;
	return {
		sphere,
		halfExtent: sphere ? [r, r, r] : extent?.kind === 'vec3' ? scale(extent.value, 0.5) : [2, 2, 2],
		seed: seed?.kind === 'int' ? seed.value : 0
	};
}

function patternOrientation(layers: PatternLayout[]): PatternLayout | undefined {
	let remaining = 1;
	for (const layer of layers.toReversed()) {
		if (
			!layer.noise &&
			layer.shape === 'Circle' &&
			layer.orient &&
			layer.size * (remaining * layer.weight) !== 0
		)
			return layer;
		if (layer.blend === 'Mix') remaining *= 1 - layer.weight;
		if (remaining === 0) break;
	}
}

export interface SpatialObject {
	attachment?: import('./attachment-graph').Attachment;
	node: UiNodeDto;
	kind: Kind;
	shape: 'Point' | 'Directional' | 'Box' | 'Omni' | 'Spot' | 'Plane' | 'Torus' | 'Mesh';
	params: Partial<Record<Role, ParameterNode>>;
	position: V3;
	rotation: V3;
	extent: V3;
	planeSize: V2;
	torusInner: number;
	torusTube: number;
	meshScale: number;
	meshTorus: boolean;
	radius: number;
	globalForce: boolean;
	outerFade: boolean;
	spread: number;
	field: number;
	ortho: number;
	cameraPose?: ReturnType<typeof outputCamera>;
	unitExtent?: V3;
	guideSize?: number;
	external?: boolean;
	cameraTarget?: V3;
	cameraAngles?: V3;
	projectionGuide?: { wires: Wire[]; radius: number };
	fieldKind?: string;
	pattern?: {
		shape: 'Circle' | 'Line';
		count: number;
		size: number;
		noise?: PatternNoise;
		layers: PatternLayout[];
		templates: SpatialObject[];
	};
}

export function objectFor(
	session: WorkbenchSession,
	node: UiNodeDto,
	directionIndex: number,
	external?: {
		kind: Kind;
		roles: Partial<Record<Role, UiNodeDto | null | undefined>>;
		fields?: Record<string, UiNodeDto | null | undefined>;
		unitExtent?: V3;
		guideSize?: number;
	},
	preview?: ReadonlyMap<number, ParamValue>
): SpatialObject | null {
	if (node.node_type === behaviorDefinitionType) return null;
	const declaredKind = external?.kind ?? kinds[node.node_type as keyof typeof kinds];
	const items = children(session, node);
	const projectionNode = items.find((child) => child.decl_id === 'projection');
	const projection =
		projectionNode?.data.kind === 'parameter' ? projectionNode.data.param.value : null;
	const mode = projection?.kind === 'enum' ? projection.value : null;
	const immersiveMode =
		declaredKind === 'camera' && (mode === 'Room' || mode === 'Cylinder' || mode === 'Dome')
			? mode
			: null;
	const pattern = items.find((child) => child.node_type === patternType);
	const patternNodes = items.filter(
		(child) => child.node_type === patternType || child.node_type === patternLayerType
	);
	let selectedPattern = pattern;
	for (let id = session.selectedNodeId; pattern && id != null && id !== node.node_id;) {
		const selected = patternNodes.find((pattern) => pattern.node_id === id);
		if (selected) {
			selectedPattern = selected;
			break;
		}
		id = session.graph.state.parentById.get(id) ?? null;
	}
	const isForceGroup = node.node_type === forceGroupType;
	const layouts = patternNodes
		.filter(({ meta }) => meta.enabled)
		.map((layer): PatternLayout => {
			const fields = new Map(
				children(session, layer).flatMap((child) =>
					child.data.kind === 'parameter' ? [[child.decl_id, child.data.param.value] as const] : []
				)
			);
			const shape = fields.get('shape');
			const blend = fields.get('blend_mode');
			const rotation = fields.get('rotation');
			const orient = fields.get('orient_along_path');
			const number = (key: string, fallback: number) => {
				const value = fields.get(key);
				return value?.kind === 'float' ? value.value : fallback;
			};
			return {
				id: layer.uuid,
				shape: shape?.kind === 'enum' && shape.value === 'Line' ? 'Line' : 'Circle',
				size: number('size', 2),
				rotation: rotation?.kind === 'vec3' ? rotation.value : origin,
				phase: number('phase', 0),
				weight: number('weight', 1),
				blend:
					blend?.kind === 'enum' && (blend.value === 'Mix' || blend.value === 'Subtract')
						? blend.value
						: 'Add',
				orient: orient?.kind === 'bool' && orient.value,
				noise: patternNoise(fields)
			};
		});
	const oriented = !!patternOrientation(layouts);
	const templates = pattern
		? items
				.filter((child) =>
					isForceGroup ? child.node_type === fieldForceType : child.decl_id === 'template'
				)
				.map((child) => objectFor(session, child, directionIndex))
				.filter(
					(object): object is SpatialObject =>
						!!object && (!object.globalForce || (oriented && fieldHasAxis(object.fieldKind)))
				)
		: [];
	const center =
		templates.find(({ node }) => session.isNodeEnabledInHierarchy(node.node_id)) ?? templates[0];
	const groupParams =
		declaredKind === 'group' && selectedPattern
			? [
					...children(session, selectedPattern),
					...(center?.params.translation ? [center.params.translation] : [])
				]
			: null;
	const params: SpatialObject['params'] = {};
	const values = new Map<string, ParamValue>();
	function sampled(child: UiNodeDto): UiNodeDto {
		const value = preview?.get(child.node_id);
		return value && child.data.kind === 'parameter'
			? { ...child, data: { ...child.data, param: { ...child.data.param, value } } }
			: child;
	}
	for (const parameter of groupParams ?? particleParameterChildren(session, node)) {
		const child = sampled(parameter);
		if (child.data.kind !== 'parameter') continue;
		// Older hosts use lens/projection for the lens, not the camera's projection mode.
		const field =
			child.decl_id === 'lens/projection' ? 'lens_type' : child.decl_id.split('/').at(-1)!;
		values.set(field, child.data.param.value);
		if (declaredKind === 'camera') {
			const folder = child.decl_id.split('/')[0];
			if (immersiveMode ? folder !== 'projection_transform' : folder === 'projection_transform')
				continue;
		}
		for (const role of roles)
			if (child.meta.tags?.includes(prefix + role)) {
				// Role metadata, rather than a node-kind/field switch, is the gizmo contract.
				const kind = child.data.param.value.kind;
				if (kind === roleKinds[role]) params[role] = child as ParameterNode;
			}
	}
	if (external) {
		for (const role of roles) {
			const field = external.roles[role];
			const child = field && sampled(field);
			if (child?.data.kind === 'parameter' && child.data.param.value.kind === roleKinds[role])
				params[role] = child as ParameterNode;
		}
		for (const [name, child] of Object.entries(external.fields ?? {}))
			if (child?.data.kind === 'parameter')
				values.set(name, preview?.get(child.node_id) ?? child.data.param.value);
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
	const meshType = values.get('mesh_type');
	const planeSize = values.get('plane_size');
	const lens = values.get('lens_type') ?? values.get('projection');
	const immersive = immersiveMode
		? immersiveGuide(immersiveMode, values, vec('translation'), vec('rotation'))
		: null;
	const fieldKind = values.get('field');
	const local = values.get('local_force');
	const globalScope = values.get('global');
	const globalForce =
		(external && globalScope?.kind === 'bool' && globalScope.value) ||
		(isForceGroup && !templates.length) ||
		(declaredKind !== 'opticalForce' && local?.kind === 'bool' && !local.value);
	const target = values.get('target_position');
	const cameraTarget: V3 | undefined =
		kind === 'camera' && !immersive
			? target?.kind === 'vec3'
				? target.value
				: [0, 0.5, 0]
			: undefined;
	const cameraAngles: V3 = [
		num(values.get('pan'), 0),
		num(values.get('tilt'), 0),
		num(values.get('roll'), 0)
	];
	const count = pattern && children(session, pattern).find((child) => child.decl_id === 'count');
	const members = count?.data.kind === 'parameter' ? count.data.param.value : null;
	return {
		node,
		kind,
		shape:
			node.node_type === opticalEmitterType
				? 'Plane'
				: shape?.kind === 'enum' &&
					  (shape.value === 'Directional' ||
							shape.value === 'Box' ||
							shape.value === 'Omni' ||
							shape.value === 'Spot' ||
							shape.value === 'Plane' ||
							shape.value === 'Torus' ||
							shape.value === 'Mesh')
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
		rotation: external
			? (vec('rotation').map((v, i) => (i === 2 ? v : -v)) as V3)
			: vec('rotation'),
		external: !!external,
		unitExtent: external?.unitExtent,
		guideSize: external?.guideSize,
		cameraTarget,
		cameraAngles: cameraTarget ? cameraAngles : undefined,
		projectionGuide: immersive ?? undefined,
		cameraPose: cameraTarget
			? outputCamera(vec('translation'), cameraTarget, ...cameraAngles)
			: undefined,
		extent: vec('extent', [1, 1, 1]).map((v, i) => v * (external?.unitExtent?.[i] ?? 1)) as V3,
		planeSize: planeSize?.kind === 'vec2' ? planeSize.value : [2, 2],
		torusInner: num(values.get('torus_inner_radius'), 0.75),
		torusTube: num(values.get('torus_tube_radius'), 0.25),
		meshScale: num(values.get('mesh_scale'), 1),
		meshTorus: meshType?.kind === 'enum' && meshType.value === 'Torus',
		radius: num(params.radius?.data.param.value, 1),
		globalForce,
		outerFade: num(values.get('weight_fade'), 0) > 0 && num(values.get('outside_factor'), 0) > 0,
		spread: num(values.get(kind === 'light' ? 'cone_angle' : 'spread'), 0),
		field: num(values.get('field_of_view'), 48),
		fieldKind: fieldKind?.kind === 'enum' ? fieldKind.value : undefined,
		pattern:
			groupParams && templates.length
				? {
						shape: shape?.kind === 'enum' && shape.value === 'Line' ? 'Line' : 'Circle',
						count: members?.kind === 'int' ? clampCount(members.value) : 2,
						size: num(values.get('size'), 2),
						noise: patternNoise(values),
						layers: layouts,
						templates
					}
				: undefined,
		ortho:
			lens?.kind === 'enum' && lens.value === 'Orthographic'
				? num(values.get('view_height'), 5.34) / 2
				: 0
	};
}

function immersiveGuide(
	mode: 'Room' | 'Cylinder' | 'Dome',
	fields: Map<string, ParamValue>,
	position: V3,
	rotation: V3
) {
	const read = (key: string) => fields.get(key);
	const num = (key: string, fallback: number) => {
		const value = read(key);
		return value?.kind === 'float' ? value.value : fallback;
	};
	const vec = (key: string, fallback: V3): V3 => {
		const value = read(key);
		return value?.kind === 'vec3' ? value.value : fallback;
	};
	const wires: Wire[] = [];
	const dim = (v: number) => Math.min(1e15, Math.max(0.0001, Math.abs(v)));
	const [right, up, forward] = basis(rotation);
	const world = ([x, y, z]: V3) =>
		plus(position, plus(scale(right, x), plus(scale(up, y), scale(forward, z))));
	const line = (points: V3[]) => {
		for (let i = 1; i < points.length; i++) wires.push([world(points[i - 1]), world(points[i])]);
	};
	const showEye = (center: V3, direction: V3) => {
		line([center, plus(center, scale(direction, 0.6))]);
	};
	if (mode === 'Room') {
		const [w, h, d] = vec('room_size', [8, 4, 8]).map(dim);
		const anchor = read('room_anchor');
		const at = anchor?.kind === 'enum' ? anchor.value : 'Center';
		const x = w / 2,
			z = d / 2;
		const [a, b, c, e]: V3[] = [
			[-x, 0, z],
			[x, 0, z],
			[x, 0, -z],
			[-x, 0, -z]
		];
		const top = ([x, , z]: V3): V3 => [x, h, z];
		for (const [name, corners] of [
			['front', [a, b, top(b), top(a), a]],
			['right', [b, c, top(c), top(b), b]],
			['back', [c, e, top(e), top(c), c]],
			['left', [e, a, top(a), top(e), e]],
			['floor', [a, b, c, e, a]],
			['ceiling', [top(a), top(b), top(c), top(e), top(a)]]
		] as const) {
			const enabled = read(`${name}_enabled`);
			if (enabled?.kind !== 'bool' || enabled.value) line([...corners]);
		}
		const eye = plus(
			[at === 'Right' ? x : at === 'Left' ? -x : 0, 0, at === 'Front' ? z : at === 'Back' ? -z : 0],
			vec('room_offset', [0, 1.6, 0])
		);
		showEye(eye, axes[2]);
		return {
			wires,
			radius: Math.max(length([x, h, z]), length(eye))
		};
	}
	if (mode === 'Cylinder') {
		const r = dim(num('cylinder_radius', 4)),
			h = dim(num('cylinder_height', 4)),
			ground = num('cylinder_ground', 0);
		const spread = num('cylinder_spread', 360) * radians,
			offset = num('cylinder_angle', 0) * radians;
		const point = (fraction: number, y: number): V3 => {
			const angle = offset + spread * (fraction - 0.5);
			return [r * Math.sin(angle), y, r * Math.cos(angle)];
		};
		for (const y of [ground, ground + h])
			line(Array.from({ length: 49 }, (_, i) => point(i / 48, y)));
		for (let i = 0; i <= 8; i++) line([point(i / 8, ground), point(i / 8, ground + h)]);
		const eye = plus([0, ground, 0], vec('cylinder_eye', [0, 1.6, 0]));
		showEye(eye, [Math.sin(offset), 0, Math.cos(offset)]);
		return {
			wires,
			radius: Math.max(Math.hypot(r, Math.max(Math.abs(ground), Math.abs(ground + h))), length(eye))
		};
	}
	const r = dim(num('dome_radius', 4)),
		h = dim(num('dome_height', 4));
	const format = read('dome_mode');
	const rim =
		format?.kind === 'enum' && format.value === 'Dome Master 210°' ? 105 * radians : Math.PI / 2;
	const point = (azimuth: number, polar: number): V3 => [
		r * Math.sin(polar) * Math.sin(azimuth),
		h * Math.cos(polar),
		r * Math.sin(polar) * Math.cos(azimuth)
	];
	for (const polar of [rim / 3, (2 * rim) / 3, rim])
		line(Array.from({ length: 49 }, (_, i) => point((i * Math.PI) / 24, polar)));
	for (let i = 0; i < 8; i++)
		line(Array.from({ length: 13 }, (_, j) => point((i * Math.PI) / 4, (j * rim) / 12)));
	showEye(origin, axes[2]);
	return { wires, radius: Math.max(r, h) };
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
		if (role === 'meshScale' && object.shape !== 'Mesh') return false;
	}
	if (object.kind === 'field' && role === 'rotation' && !fieldHasAxis(object.fieldKind))
		return false;
	if (object.kind === 'light' && object.shape === 'Omni' && role === 'rotation') return false;
	if (object.pattern) {
		if (role === 'extent') return object.pattern.noise?.sphere === false;
		if (role === 'radius') return object.pattern.noise?.sphere === true;
		if (role === 'patternSize') return !object.pattern.noise;
	}
	return true;
};

export type Wire = [V3, V3];
export const colorFor: Record<Kind, string> = {
	emitter: '#7de4cd',
	directional: '#f4c27e',
	vortex: '#c3a6ff',
	field: '#c3a6ff',
	opticalForce: '#c3a6ff',
	group: '#ffcb85',
	camera: '#9abaff',
	light: '#ffe5a7',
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
	shape === 'Directional' ||
	shape === 'Box' ||
	shape === 'Plane' ||
	shape === 'Torus' ||
	shape === 'Mesh';
const omniRadius = 0.5;

function sphereWires(at: V3, [right, up, forward]: Basis, radius: number): Wire[] {
	return [
		...loop(circle(at, right, up, radius)),
		...loop(circle(at, right, forward, radius)),
		...loop(circle(at, up, forward, radius))
	];
}

function boxWires(at: V3, [right, up, forward]: Basis, half: V3): Wire[] {
	const face = (sign: number) =>
		corners(plus(at, scale(forward, sign * half[2])), scale(right, half[0]), scale(up, half[1]));
	const front = face(1),
		back = face(-1);
	return [...loop(front), ...loop(back), ...front.map((p, i): Wire => [p, back[i]])];
}

export function outerFadeWires(object: SpatialObject, frame = basis(object.rotation)): Wire[] {
	return object.outerFade && object.params.radius && !object.globalForce
		? sphereWires(object.position, frame, 2 * object.radius)
		: [];
}

export function shapeWires(object: SpatialObject, aspect: number, memberFrame?: Basis): Wire[] {
	const { position: at, rotation, extent, kind, shape, radius, spread, field, ortho } = object;
	const orientation = memberFrame ?? basis(rotation);
	const [right, up, forward] = orientation;
	if (object.attachment) {
		const { guide } = object.attachment;
		return guide ? boxWires(guide.center, orientation, scale(guide.size, 0.5)) : [];
	}
	const result: Wire[] = [];
	if (object.pattern) {
		const { shape, size, noise } = object.pattern;
		if (noise) {
			return noise.sphere
				? sphereWires(at, orientation, noise.halfExtent[0])
				: boxWires(at, orientation, noise.halfExtent);
		}
		if (shape === 'Circle') return loop(circle(at, right, up, size));
		return [[plus(at, scale(right, -size / 2)), plus(at, scale(right, size / 2))]];
	}
	if (object.projectionGuide) return object.projectionGuide.wires;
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
		const size = object.guideSize ?? 1;
		const near = rectangle(0.1 * size),
			far = rectangle(1.75 * size);
		const crosshair = [right, up].map((axis): Wire => [
			plus(target, scale(axis, -0.14 * size)),
			plus(target, scale(axis, 0.14 * size))
		]);
		return [
			...loop(near),
			...loop(far),
			...far.map((p, i): Wire => [p, ortho ? near[i] : eye]),
			[eye, target],
			...crosshair
		];
	}
	if (object.params.radius && !object.globalForce)
		result.push(...sphereWires(at, orientation, radius));
	if (kind === 'light') {
		if (shape === 'Omni') return sphereWires(at, orientation, 0.36);
		if (shape === 'Spot') {
			const radiusAtOne = Math.tan((spread * radians) / 2);
			const depth = 1 / Math.max(1, radiusAtOne);
			const tip = plus(at, scale(forward, depth));
			const rim = circle(tip, right, up, depth * radiusAtOne, 32);
			return [...loop(rim), ...rim.filter((_, i) => i % 8 === 0).map((p): Wire => [at, p])];
		}
	}
	if (
		kind === 'directional' ||
		kind === 'light' ||
		kind === 'vortex' ||
		fieldHasAxis(object.fieldKind) ||
		(kind === 'emitter' && (orientedEmitter(shape) || (shape === 'Point' && memberFrame)))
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
		result.push(...boxWires(at, orientation, scale(extent, 0.5)));
	}
	if ((kind === 'emitter' && shape === 'Plane') || kind === 'opticalForce') {
		const [width, height] = object.planeSize;
		result.push(...loop(corners(at, scale(right, width / 2), scale(up, height / 2))));
	}
	if (kind === 'emitter' && (shape === 'Torus' || (shape === 'Mesh' && object.meshTorus))) {
		const meshScale = shape === 'Mesh' ? object.meshScale : 1;
		const inner = object.torusInner * meshScale;
		const tube = object.torusTube * meshScale;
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
		const [r, u, f] = shape === 'Point' && !memberFrame ? basis([90, 0, 0]) : [right, up, forward];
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

/** Generated guides never enter the editor's object/selection/transform list. */
export function memberGuides(
	object: SpatialObject,
	template: SpatialObject,
	phaseOffsets: ReadonlyMap<string, number> | null,
	aspect: number
) {
	const pattern = object.pattern;
	if (!pattern) return [];
	const { count } = pattern;
	const wrap = (cycle: number) => cycle - Math.floor(cycle);
	const layers = pattern.layers.map((layout) => ({
		...layout,
		axes: basis(layout.rotation),
		time: wrap(layout.phase) + (phaseOffsets?.get(layout.id) ?? 0)
	}));
	const sourceId = patternOrientation(pattern.layers)?.id;
	const source = layers.find((layer) => layer.id === sourceId);
	return Array.from({ length: count }, (_, index) => {
		const offset = layers.reduce(
			(combined, { shape, size, time, axes: [right, up, forward], weight, blend, noise }) => {
				let delta: V3;
				if (noise) {
					const [x, y, z] = noiseOffset(noise, time, index);
					delta = plus(plus(scale(right, x), scale(up, y)), scale(forward, z));
				} else {
					const cycle = wrap(
						time + (shape === 'Circle' ? index / count : (0.5 * index) / (count - 1))
					);
					const angle = 2 * Math.PI * cycle;
					delta =
						shape === 'Circle'
							? plus(scale(right, Math.cos(angle) * size), scale(up, Math.sin(angle) * size))
							: scale(right, (0.5 - Math.abs(2 * cycle - 1)) * size);
				}
				return plus(
					blend === 'Mix' ? scale(combined, 1 - weight) : combined,
					scale(delta, blend === 'Subtract' ? -weight : weight)
				);
			},
			origin
		);
		const position = plus(template.position, offset);
		const member = { ...template, position };
		let frame: Basis | undefined;
		if (source) {
			const angle = 2 * Math.PI * wrap(source.time + index / count);
			const [right, up] = source.axes;
			const sign = source.blend === 'Subtract' ? -1 : 1;
			const forward = scale(plus(scale(right, -Math.sin(angle)), scale(up, Math.cos(angle))), sign);
			const normal = cross(right, up);
			const side = cross(normal, forward);
			const rotate = ([x, y, z]: V3) =>
				plus(plus(scale(side, x), scale(normal, y)), scale(forward, z));
			const [x, y, z] = basis(template.rotation);
			frame = [rotate(x), rotate(y), rotate(z)];
		}
		return {
			index,
			position,
			wires: shapeWires(member, aspect, frame),
			outerWires: outerFadeWires(member, frame)
		};
	});
}

export function framingRadius(object: SpatialObject): number {
	if (object.pattern)
		return (
			object.pattern.layers.reduce(
				(radius, { shape, size, weight, blend, noise }) =>
					radius * (blend === 'Mix' ? 1 - weight : 1) +
					weight *
						(noise
							? noise.sphere
								? noise.halfExtent[0]
								: length(noise.halfExtent)
							: shape === 'Circle'
								? size
								: size / 2),
				0
			) +
			Math.max(
				...object.pattern.templates.map(
					(template) => length(minus(template.position, object.position)) + framingRadius(template)
				)
			)
		);
	if (object.params.radius && !object.globalForce)
		return object.radius * (object.outerFade ? 2 : 1);
	if (object.params.extent && (object.kind !== 'emitter' || object.shape === 'Box'))
		return length(object.extent) / 2;
	if (object.kind === 'camera')
		return object.projectionGuide?.radius ?? Math.max(1.7, object.ortho * 1.78);
	if (object.kind === 'emitter' && object.shape === 'Omni') return omniRadius;
	if ((object.kind === 'emitter' && object.shape === 'Plane') || object.kind === 'opticalForce')
		return Math.hypot(...object.planeSize) / 2;
	if (object.kind === 'emitter' && object.shape === 'Torus')
		return object.torusInner + 2 * object.torusTube;
	if (object.kind === 'emitter' && object.shape === 'Mesh')
		return object.meshScale * (object.meshTorus ? object.torusInner + 2 * object.torusTube : 1.5);
	return object.kind === 'emitter' && object.shape === 'Point' ? 0.5 : 1;
}
