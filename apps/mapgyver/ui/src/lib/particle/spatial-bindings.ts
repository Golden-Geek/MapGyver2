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
type Pose = Motion['pose'];
type Sample = Pose[number];
type Field = UiNodeDto | undefined;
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
export function bindSpatialObjects(
	session: WorkbenchSession,
	settings: UiNodeDto,
	bindings: SpatialBindings,
	collection?: Path | null
) {
	const objects: SpatialObject[] = [];
	const sampleObjects: ((pose: Pose) => SpatialObject)[] = [];
	const fieldIds = new Set<number>();
	function at(parent: UiNodeDto, path: Path | null) {
		return path?.reduce<UiNodeDto | undefined>(
			(node, id) => node && children(session, node).find((child) => child.decl_id === id),
			parent
		);
	}
	function sampled(field: Field, pose: Pose): Field {
		if (!field || field.data.kind !== 'parameter') return field;
		const sample = pose[field.node_id];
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
	function same(a: Sample | undefined, b: Sample | undefined) {
		return (
			a === b ||
			(a != null &&
				b != null &&
				a.Float === b.Float &&
				a.Vec3?.[0] === b.Vec3?.[0] &&
				a.Vec3?.[1] === b.Vec3?.[1] &&
				a.Vec3?.[2] === b.Vec3?.[2])
		);
	}
	function bind(fields: Field[], build: (read: (field: Field) => Field) => SpatialObject | null) {
		const authored = build((field) => field);
		if (!authored) return;
		objects.push(authored);
		const ids = [...new Set(fields.flatMap((field) => (field ? [field.node_id] : [])))];
		for (const id of ids) fieldIds.add(id);
		let previousSamples: (Sample | undefined)[] = [];
		let previousObject = authored;
		sampleObjects.push((pose) => {
			const samples = ids.map((id) => pose[id]);
			if (
				samples.length === previousSamples.length &&
				samples.every((sample, i) => same(sample, previousSamples[i]))
			)
				return previousObject;
			previousSamples = samples;
			previousObject = samples.some(Boolean)
				? (build((field) => sampled(field, pose)) ?? authored)
				: authored;
			return previousObject;
		});
	}
	const root = session.getNodeData(settings.node_id);
	let previous = objects;
	const scene = {
		objects,
		fieldIds,
		sample(pose?: Pose) {
			if (!pose) return objects;
			const next = sampleObjects.map((sample) => sample(pose));
			if (next.some((object, i) => object !== previous[i])) previous = next;
			return previous;
		}
	};
	if (!root || root.uuid !== settings.uuid) return scene;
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
			const rotation = at(node, binding.rotation);
			const scale = at(node, binding.scale);
			bind([position, rotation, scale], (read) =>
				objectFor(session, node, 0, {
					kind: 'spatial',
					roles: { translation: read(position), rotation: read(rotation), extent: read(scale) }
				})
			);
		}
	}
	const camera = bindings.camera;
	if (camera) {
		const owner = at(root, camera.path);
		if (!owner) return scene;
		const eye = at(owner, camera.eye);
		const target = at(owner, camera.target);
		if (!eye || !target) return scene;
		const fov = at(owner, camera.fov);
		const roll = at(owner, camera.roll);
		bind([eye, target, fov, roll], (read) => {
			const aim = read(target);
			return objectFor(session, owner, 0, {
				kind: 'camera',
				roles: { translation: read(eye), cameraTarget: aim },
				fields: { target_position: aim, field_of_view: read(fov), roll: read(roll) }
			});
		});
	}
	return scene;
}
