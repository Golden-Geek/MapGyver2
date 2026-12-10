export type V3 = [number, number, number];
export type V2 = [number, number];
export type V4 = [number, number, number, number];
export type Axis = 0 | 1 | 2;
export type Basis = [right: V3, up: V3, forward: V3];
export const origin: V3 = [0, 0, 0];
export const axes: [V3, V3, V3] = [
	[1, 0, 0],
	[0, 1, 0],
	[0, 0, 1]
];
export const width = 800;
export const height = 450;
export const radians = Math.PI / 180;
const tan = Math.tan(24 * radians);
const near = 0.05;
export const clamp = (x: number, min: number, max: number) => Math.max(min, Math.min(max, x));
export const plus = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const minus = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const scale = (a: V3, s: number): V3 => [a[0] * s, a[1] * s, a[2] * s];
export const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: V3, b: V3): V3 => [
	a[1] * b[2] - a[2] * b[1],
	a[2] * b[0] - a[0] * b[2],
	a[0] * b[1] - a[1] * b[0]
];
export const length = (a: V3) => Math.hypot(...a);
export const normalize = (a: V3) => scale(a, 1 / (length(a) || 1));

/** Local axes agree with the particle shader: Euler X, then Y, then Z; forward is −Z. */
export function basis(rotation: V3): Basis {
	const [x, y, z] = rotation.map((v) => v * radians);
	const [sx, cx, sy, cy, sz, cz] = [
		Math.sin(x),
		Math.cos(x),
		Math.sin(y),
		Math.cos(y),
		Math.sin(z),
		Math.cos(z)
	];
	return [
		[cy * cz, cy * sz, -sy],
		[sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy],
		[-cx * sy * cz - sx * sz, -cx * sy * sz + sx * cz, -cx * cy]
	];
}

/** Instantaneous world axes of the actual authored Euler components, not three arbitrary local axes. */
export function rotationAxes(rotation: V3): Basis {
	const [, y, z] = rotation.map((v) => v * radians);
	return [
		[Math.cos(y) * Math.cos(z), Math.cos(y) * Math.sin(z), -Math.sin(y)],
		[-Math.sin(z), Math.cos(z), 0],
		axes[2]
	];
}

export interface Orbit {
	target: V3;
	yaw: number;
	pitch: number;
	distance: number;
}
export const home = (): Orbit => ({ target: [0, 0.45, 0], yaw: 0.34, pitch: 0.29, distance: 8 });
export interface View {
	eye: V3;
	basis: Basis;
}
export function camera(orbit: Orbit): View {
	const { pitch, yaw, distance, target } = orbit;
	const direction: V3 = [
		Math.sin(yaw) * Math.cos(pitch),
		Math.sin(pitch),
		Math.cos(yaw) * Math.cos(pitch)
	];
	const eye = plus(target, scale(direction, distance));
	const forward = scale(direction, -1);
	const right = normalize(cross(forward, axes[1]));
	return { eye, basis: [right, cross(right, forward), forward] };
}

export function rasterParameters({ eye, basis: [right, up, forward] }: View): [V4, V4, V4, V4] {
	return [
		[...eye, tan],
		[...right, 0],
		[...up, 0],
		[...forward, 0]
	];
}

export function project(view: View, point: V3): V2 | null {
	const relative = minus(point, view.eye);
	const depth = dot(relative, view.basis[2]);
	if (depth < near - 1e-8) return null;
	const factor = height / (2 * tan * depth);
	return [
		width / 2 + dot(relative, view.basis[0]) * factor,
		height / 2 - dot(relative, view.basis[1]) * factor
	];
}

export function segment(view: View, a: V3, b: V3): [V2, V2] | null {
	const da = dot(minus(a, view.eye), view.basis[2]);
	const db = dot(minus(b, view.eye), view.basis[2]);
	if (da < near && db < near) return null;
	if (da < near) a = plus(a, scale(minus(b, a), (near - da) / (db - da)));
	else if (db < near) b = plus(b, scale(minus(a, b), (near - db) / (da - db)));
	const start = project(view, a),
		end = project(view, b);
	return start && end ? [start, end] : null;
}

const ray = (view: View, [x, y]: V2) =>
	plus(
		view.basis[2],
		plus(
			scale(view.basis[0], ((x - width / 2) * 2 * tan) / height),
			scale(view.basis[1], ((height / 2 - y) * 2 * tan) / height)
		)
	);

/** Solve the closest point of the pointer ray on the handle axis in world units. */
export function axisCoordinate(view: View, pointer: V2, anchor: V3, axis: V3): number | null {
	const direction = normalize(ray(view, pointer));
	const delta = minus(view.eye, anchor);
	const along = dot(direction, axis);
	const divisor = 1 - along * along;
	return divisor > 0.025 ? (dot(axis, delta) - along * dot(direction, delta)) / divisor : null;
}

export function ringVector(view: View, pointer: V2, anchor: V3, axis: V3): V3 | null {
	const direction = ray(view, pointer);
	const denom = dot(direction, axis);
	if (Math.abs(denom) < 0.08) return null;
	const relative = plus(
		minus(view.eye, anchor),
		scale(direction, dot(minus(anchor, view.eye), axis) / denom)
	);
	return length(relative) > 0.001 ? normalize(relative) : null;
}

export const ringDelta = (a: V3, b: V3, axis: V3) =>
	Math.atan2(dot(cross(a, b), axis), dot(a, b)) / radians;

export function worldPerPixel(view: View, point: V3) {
	return (Math.max(near, dot(minus(point, view.eye), view.basis[2])) * 2 * tan) / height;
}

export function frame(orbit: Orbit, target: V3, radius: number): Orbit {
	return { ...orbit, target, distance: clamp((Math.max(0.35, radius) / tan) * 1.65, 1.8, 1500) };
}
