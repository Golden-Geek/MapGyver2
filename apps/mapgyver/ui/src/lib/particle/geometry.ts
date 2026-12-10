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
const turn = (v: V3, axis: V3, c: number, s: number) =>
	plus(plus(scale(v, c), scale(cross(axis, v), s)), scale(axis, dot(axis, v) * (1 - c)));

const physicalEuler = ([x, y, z]: V3): V3 => [-x, -y, z];

/** +X right, +Y up, +Z forward. Match the engine's authored Euler angles. */
export function basis(rotation: V3): Basis {
	const [x, y, z] = physicalEuler(rotation).map((v) => v * radians);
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
		[cx * sy * cz + sx * sz, cx * sy * sz - sx * cz, cx * cy]
	];
}

/** Output camera pose at the authored start of its optional continuous orbit. */
export function outputCamera(eye: V3, target: V3, pan: number, tilt: number) {
	const [x, y, z] = minus(target, eye);
	const horizontal = Math.hypot(x, z);
	const distance = Math.hypot(horizontal, y);
	const yaw = horizontal > 0 ? Math.atan2(x, z) : 0;
	const pitch = distance > 0 ? Math.atan2(y, horizontal) : 0;
	const [sy, cy, sp, cp] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
	const frame: Basis = [
		[cy, 0, -sy],
		[-sy * sp, cp, -cy * sp],
		[sy * cp, sp, cy * cp]
	];
	const angle = (pan % 360) * radians;
	const [s, c] = [Math.sin(angle), Math.cos(angle)];
	const [right, up, forward] = frame.map((v) => turn(v, axes[1], c, s));
	const tiltAngle = (tilt % 360) * radians;
	const [st, ct] = [Math.sin(tiltAngle), Math.cos(tiltAngle)];
	const aimed = plus(scale(forward, ct), scale(up, st));
	return {
		eye: plus(eye, scale(minus(frame[2], aimed), distance)),
		basis: [right, plus(scale(up, ct), scale(forward, -st)), aimed] as Basis,
		target
	};
}

export function localAxes(rotation: V3): Basis {
	return basis(rotation);
}

const wrap = (delta: number, turn: number) => delta - turn * Math.round(delta / turn);

/** Compose a right-handed world-space rotation and return the nearest equivalent authored Euler triple. */
export function rotate(rotation: V3, axis: V3, angle: number, previous = rotation): V3 {
	if (Math.abs(angle) < 1e-10) return [...rotation];
	const c = Math.cos(angle * radians);
	const s = Math.sin(angle * radians);
	const [x, y, z] = localAxes(rotation).map((v) => turn(v, axis, c, s));
	const reference = physicalEuler(previous);
	const horizontal = Math.hypot(x[0], x[1]);
	const pitch = Math.atan2(-x[2], horizontal) / radians;
	const nearPrevious = (v: V3) => v.map((a, i) => reference[i] + wrap(a - reference[i], 360)) as V3;
	if (horizontal < 1e-8) {
		const coupled = Math.atan2(-y[0], y[1]) / radians;
		return physicalEuler(
			nearPrevious([reference[0], pitch, coupled + Math.sign(pitch) * reference[0]])
		);
	}
	const roll = Math.atan2(y[2], z[2]) / radians;
	const yaw = Math.atan2(x[1], x[0]) / radians;
	const a = nearPrevious([roll, pitch, yaw]);
	const b = nearPrevious([roll + 180, 180 - pitch, yaw + 180]);
	return physicalEuler(length(minus(a, reference)) <= length(minus(b, reference)) ? a : b);
}

export interface Orbit {
	target: V3;
	yaw: number;
	pitch: number;
	distance: number;
	orthographic: number;
}
// The editor looks into +Z from the front. Authored cameras have their own local forward.
const frontYaw = Math.PI;
export const home = (): Orbit => ({
	target: [0, 0.45, 0],
	yaw: frontYaw - 0.34,
	pitch: 0.29,
	distance: 8,
	orthographic: 0
});
export const cubeFaces = [
	{ name: 'Right', axis: [1, 0, 0], yaw: Math.PI / 2, pitch: 0, color: 0 },
	{ name: 'Left', axis: [-1, 0, 0], yaw: -Math.PI / 2, pitch: 0, color: 0 },
	{ name: 'Top', axis: [0, 1, 0], yaw: frontYaw, pitch: Math.PI / 2, color: 1 },
	{ name: 'Bottom', axis: [0, -1, 0], yaw: frontYaw, pitch: -Math.PI / 2, color: 1 },
	{ name: 'Front', axis: [0, 0, -1], yaw: frontYaw, pitch: 0, color: 2 },
	{ name: 'Back', axis: [0, 0, 1], yaw: 0, pitch: 0, color: 2 }
] satisfies { name: string; axis: V3; yaw: number; pitch: number; color: Axis }[];
export type CubeFace = (typeof cubeFaces)[number];
export const oppositeFace = (face: CubeFace) =>
	cubeFaces.find(({ axis }) => dot(axis, face.axis) < -0.5)!;
export const faceOrbit = (orbit: Orbit, { yaw, pitch }: CubeFace): Orbit => ({
	...orbit,
	yaw,
	pitch,
	orthographic: 1
});
export const smooth = (t: number) => t * t * (3 - 2 * t);

export function cameraTransition(from: Orbit, to: Orbit, progress: number): Orbit {
	if (progress >= 1) return to;
	const mix = (a: number, b: number, t: number) => a + (b - a) * t;
	const t = smooth(clamp(progress, 0, 1));
	const yawDelta = wrap(to.yaw - from.yaw, 2 * Math.PI);
	return {
		target: plus(from.target, scale(minus(to.target, from.target), t)),
		distance: Math.exp(mix(Math.log(from.distance), Math.log(to.distance), t)),
		yaw: from.yaw + yawDelta * t,
		pitch: mix(from.pitch, to.pitch, t),
		orthographic: mix(from.orthographic, to.orthographic, t)
	};
}

export interface View {
	eye: V3;
	basis: Basis;
	slope: number;
	offset: number;
	viewport: V2;
}
export function camera(orbit: Orbit, viewport: V2 = [width, height]): View {
	const { pitch, yaw, distance, target, orthographic } = orbit;
	const direction: V3 = [
		Math.sin(yaw) * Math.cos(pitch),
		Math.sin(pitch),
		Math.cos(yaw) * Math.cos(pitch)
	];
	const forward = scale(direction, -1);
	// Yaw still defines screen right when viewing the exact top or bottom pole.
	const right: V3 = [-Math.cos(yaw), 0, Math.sin(yaw)];
	// Dolly away and narrow the lens together, keeping the target plane at the same size.
	// Once the lens is very long, complete the move to exactly parallel rays without
	// moving the eye infinitely far or changing magnification at the handoff.
	const eyeDistance = distance * 16 ** orthographic;
	const halfHeight = distance * tan;
	const parallel = smooth(clamp(5 * orthographic - 4, 0, 1));
	return {
		eye: plus(target, scale(direction, eyeDistance)),
		basis: [right, cross(forward, right), forward],
		slope: ((1 - parallel) * halfHeight) / eyeDistance,
		offset: parallel * halfHeight,
		viewport
	};
}

/** Tilt the working grid onto the view plane as the lens becomes orthographic. */
export function gridPlane(orbit: Orbit, view: View) {
	const tilt = -orbit.orthographic * (Math.PI / 2 - orbit.pitch);
	const c = Math.cos(tilt);
	const s = Math.sin(tilt);
	const right = turn(axes[0], view.basis[0], c, s);
	const up = turn(scale(axes[2], -1), view.basis[0], c, s);
	const normal = cross(right, up);
	return { right, up, origin: scale(normal, dot(orbit.target, normal) * orbit.orthographic) };
}

/**
 * Wheel notches often arrive as pixel-mode events on Chromium. Where available, the
 * legacy delta reports ?120 for a hardware notch. Fractional/small precision input
 * keeps its existing immediate behavior, including touchpad pinch (Ctrl+wheel).
 */
export function wheelZoom(
	event: Pick<WheelEvent, 'deltaMode' | 'deltaY' | 'ctrlKey'> & { wheelDeltaY?: number },
	height: number
) {
	const { deltaMode, deltaY, wheelDeltaY, ctrlKey } = event;
	const units = deltaMode === 1 ? 18 : deltaMode === 2 ? height : 1;
	const pixels = clamp(deltaY * units, -400, 400);
	const notched =
		!ctrlKey &&
		(deltaMode !== 0 ||
			(Number.isInteger(deltaY) &&
				Math.abs(deltaY) >= 48 &&
				(wheelDeltaY == null || (wheelDeltaY !== 0 && wheelDeltaY % 120 === 0))));
	return { logDelta: pixels * 0.0016, notched };
}

export function gridLines(orbit: Orbit, view: View) {
	const { right, up, origin } = gridPlane(orbit, view);
	const level = Math.log2(orbit.distance / 8);
	const lower = Math.floor(level);
	const step = 2 ** lower;
	// Each coarser grid shares every other line with the finer one. Fade only the
	// lines between them so the shared lines never move or get drawn twice.
	const detail = 1 - smooth(level - lower);
	const radius = orbit.distance * 0.65;
	const count = Math.floor(radius / step);
	const at = (u: number, v: number) => plus(origin, plus(scale(right, u), scale(up, v)));
	const lines: { key: string; wire: [V3, V3]; opacity: number }[] = [];
	for (const axis of [0, 1]) {
		for (let i = -count; i <= count; i++) {
			const coordinate = i * step;
			const opacity = i % 2 === 0 ? 1 : detail;
			if (opacity <= 0 || Math.abs(coordinate) >= radius) continue;
			const half = Math.sqrt((radius - coordinate) * (radius + coordinate));
			const wire: [V3, V3] =
				axis === 0
					? [at(coordinate, -half), at(coordinate, half)]
					: [at(-half, coordinate), at(half, coordinate)];
			lines.push({ key: `${axis}:${coordinate}`, wire, opacity });
		}
	}
	return { origin, radius, lines };
}

export function rasterParameters({
	eye,
	basis: [right, up, forward],
	slope,
	offset,
	viewport
}: View): [V4, V4, V4, V4] {
	return [
		[...eye, slope],
		// Negative half-height adds an offset to perspective; positive is the output camera's fixed ortho.
		[...right, -offset],
		// The editor raster is stretched to its live aperture. A negative width
		// marks the editor dimensions so authored output keeps using its own frame.
		[...up, -viewport[0]],
		[...forward, viewport[1]]
	];
}

export function project(view: View, point: V3): V2 | null {
	const [w, h] = view.viewport;
	const relative = minus(point, view.eye);
	const depth = dot(relative, view.basis[2]);
	if (depth < near - 1e-8) return null;
	const factor = h / (2 * (view.slope * depth + view.offset));
	return [
		w / 2 + dot(relative, view.basis[0]) * factor,
		h / 2 - dot(relative, view.basis[1]) * factor
	];
}

function visibleSegment(view: View, a: V3, b: V3): [V3, V3] | null {
	const da = dot(minus(a, view.eye), view.basis[2]);
	const db = dot(minus(b, view.eye), view.basis[2]);
	if (da < near && db < near) return null;
	if (da < near) a = plus(a, scale(minus(b, a), (near - da) / (db - da)));
	else if (db < near) b = plus(b, scale(minus(a, b), (near - db) / (da - db)));
	return [a, b];
}

export function segment(view: View, a: V3, b: V3): [V2, V2] | null {
	const visible = visibleSegment(view, a, b);
	if (!visible) return null;
	const start = project(view, visible[0]),
		end = project(view, visible[1]);
	return start && end ? [start, end] : null;
}

export function projectGridLine(view: View, wire: [V3, V3], origin: V3, radius: number) {
	const visible = visibleSegment(view, ...wire);
	if (!visible) return null;
	const [a, b] = visible;
	const start = project(view, a);
	const end = project(view, b);
	if (!start || !end) return null;
	const line: [V2, V2] = [start, end];
	const from = minus(a, origin);
	const along = minus(b, a);
	const weight = (p: V3) => view.slope * dot(minus(p, view.eye), view.basis[2]) + view.offset;
	const w0 = weight(a);
	const w1 = weight(b);
	const stops = Array.from({ length: 9 }, (_, i) => {
		const t = i / 8;
		const r = length(plus(from, scale(along, t))) / radius;
		// SVG interpolates along the screen line, so project each world-space stop.
		return { offset: (t * w1) / ((1 - t) * w0 + t * w1), alpha: 1 - smooth(clamp(r, 0, 1)) };
	});
	return { line, stops };
}

const ray = (view: View, [x, y]: V2) => {
	const [w, h] = view.viewport;
	const screen = plus(
		scale(view.basis[0], ((x - w / 2) * 2) / h),
		scale(view.basis[1], ((h / 2 - y) * 2) / h)
	);
	return {
		origin: plus(view.eye, scale(screen, view.offset)),
		direction: plus(view.basis[2], scale(screen, view.slope))
	};
};

/** Solve the closest point of the pointer ray on the handle axis in world units. */
export function axisCoordinate(view: View, pointer: V2, anchor: V3, axis: V3): number | null {
	const hit = ray(view, pointer);
	const direction = normalize(hit.direction);
	const delta = minus(hit.origin, anchor);
	const along = dot(direction, axis);
	const divisor = 1 - along * along;
	return divisor > 0.025 ? (dot(axis, delta) - along * dot(direction, delta)) / divisor : null;
}

export function planePoint(view: View, pointer: V2, anchor: V3, axis: V3): V3 | null {
	const { origin, direction } = ray(view, pointer);
	const denom = dot(direction, axis);
	if (Math.abs(denom) < 0.08) return null;
	return plus(origin, scale(direction, dot(minus(anchor, origin), axis) / denom));
}

export function ringVector(view: View, pointer: V2, anchor: V3, axis: V3): V3 | null {
	const at = planePoint(view, pointer, anchor, axis);
	if (!at) return null;
	const relative = minus(at, anchor);
	return length(relative) > 0.001 ? normalize(relative) : null;
}

export const ringDelta = (a: V3, b: V3, axis: V3) =>
	Math.atan2(dot(cross(a, b), axis), dot(a, b)) / radians;

export function circle(at: V3, right: V3, up: V3, radius: number, slices = 40): V3[] {
	return Array.from({ length: slices }, (_, i) => {
		const phase = (i * 2 * Math.PI) / slices;
		return plus(
			at,
			plus(scale(right, radius * Math.cos(phase)), scale(up, radius * Math.sin(phase)))
		);
	});
}

export function worldPerPixel(view: View, point: V3) {
	return (
		(2 * (view.slope * Math.max(near, dot(minus(point, view.eye), view.basis[2])) + view.offset)) /
		view.viewport[1]
	);
}

export function rotationRings(view: View, pivot: V3, directions: Basis) {
	const pixels = 56 * 1.28;
	const pixel = worldPerPixel(view, pivot);
	const center = project(view, pivot);
	let envelope = pixels;
	const inner = directions.map((axis) => {
		const reference = Math.abs(dot(axis, axes[1])) > 0.8 ? axes[0] : axes[1];
		const u = normalize(cross(axis, reference));
		const points = circle(pivot, u, cross(axis, u), pixels * pixel, 64);
		if (center)
			for (const point of points) {
				const at = project(view, point);
				if (at) envelope = Math.max(envelope, Math.hypot(at[0] - center[0], at[1] - center[1]));
			}
		return points;
	});
	// Leave room for both hit regions, even when perspective bulges an axis ring.
	const outer = circle(pivot, view.basis[0], view.basis[1], (envelope + 14) * pixel, 64);
	return { inner, outer };
}

export function frameAll(
	orbit: Orbit,
	bounds: { center: V3; radius: number }[],
	aspect = width / height
): Orbit {
	if (!bounds.length) return orbit;
	const lower = [...bounds[0].center] as V3;
	const upper = [...lower] as V3;
	for (const { center, radius } of bounds)
		for (let i = 0; i < 3; i++) {
			lower[i] = Math.min(lower[i], center[i] - radius);
			upper[i] = Math.max(upper[i], center[i] + radius);
		}
	const target = scale(plus(lower, upper), 0.5);
	const radius = Math.max(
		...bounds.map(({ center, radius }) => length(minus(center, target)) + radius)
	);
	return frame(orbit, target, radius, aspect);
}

export function frame(orbit: Orbit, target: V3, radius: number, aspect = width / height): Orbit {
	const fit = tan * Math.min(1, aspect);
	return { ...orbit, target, distance: clamp((Math.max(0.35, radius) / fit) * 1.65, 1.8, 1500) };
}

/** Project a miniature cube with the scene camera's orientation. Pan and dolly don't move the widget. */
export function projectViewCube({ basis: [right, up, forward] }: View) {
	const center = 44;
	const distance = 5.2;
	const focal = 24 * (distance - 1);
	const eye = scale(forward, -distance);
	const point = (p: V3): V2 => {
		const factor = focal / (distance + dot(p, forward));
		return [center + dot(p, right) * factor, center - dot(p, up) * factor];
	};
	return cubeFaces.flatMap((face) => {
		const facing = dot(face.axis, eye) - 1;
		if (facing <= 0.01) return [];
		const {
			basis: [u, faceUp]
		} = camera(faceOrbit(home(), face));
		const v = scale(faceUp, -1);
		const corners = [
			[-1, -1],
			[1, -1],
			[1, 1],
			[-1, 1]
		].map(([x, y]) => point(plus(plus(face.axis, scale(u, x)), scale(v, y))));
		// Project the entire text plane, not just its center. The homogeneous
		// transform puts the label in the same four corners as the face.
		const transformColumn = (direction: V3, position = false) => {
			const w = dot(direction, forward) + (position ? distance : 0);
			return [
				center * w + focal * dot(direction, right),
				center * w - focal * dot(direction, up),
				0,
				w
			];
		};
		const labelTransform = [
			...transformColumn(scale(u, 1 / 24)),
			...transformColumn(scale(v, 1 / 24)),
			0,
			0,
			1,
			0,
			...transformColumn(minus(minus(face.axis, u), v), true)
		];
		return [{ face, facing: facing / (distance - 1), corners, labelTransform }];
	});
}
