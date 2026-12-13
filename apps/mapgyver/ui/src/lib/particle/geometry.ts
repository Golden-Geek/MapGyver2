import {
	axes,
	camera as orbitCamera,
	clamp,
	cross,
	dot,
	eulerBasis,
	frame as frameOrbit,
	frameAll as frameOrbitBounds,
	length,
	minus,
	plus,
	project,
	projectionRows,
	radians,
	rotateEuler,
	scale,
	smooth,
	turn,
	visibleSegment,
	type Axis,
	type Basis,
	type Orbit,
	type V2,
	type V3,
	type V4,
	type View
} from 'golden_ui/viewport-3d';

export {
	axes,
	origin,
	radians,
	clamp,
	plus,
	minus,
	scale,
	dot,
	cross,
	length,
	normalize,
	cameraTransition,
	project,
	segment,
	axisCoordinate,
	planePoint,
	ringVector,
	ringDelta,
	circle,
	worldPerPixel,
	rotationRings,
	wheelZoom,
	axisHandle,
	axisDrag,
	planeDrag,
	ringDrag,
	orbitByPixels,
	panByPixels,
	zoomLogDistance,
	smooth,
	type Axis,
	type Basis,
	type Orbit,
	type View,
	type V2,
	type V3,
	type V4
} from 'golden_ui/viewport-3d';

export const width = 800;
export const height = 450;
const physicalEuler = ([x, y, z]: V3): V3 => [-x, -y, z];

/** Match the engine's authored Euler angles. */
export const basis = (rotation: V3): Basis => eulerBasis(physicalEuler(rotation));
export const localAxes = basis;

export function rotate(rotation: V3, axis: V3, angle: number, previous = rotation): V3 {
	return physicalEuler(rotateEuler(physicalEuler(rotation), axis, angle, physicalEuler(previous)));
}

export function camera(orbit: Orbit, viewport: V2 = [width, height]): View {
	return orbitCamera(orbit, viewport);
}

export function frame(orbit: Orbit, target: V3, radius: number, aspect = width / height): Orbit {
	return frameOrbit(orbit, target, radius, aspect);
}

export function frameAll(
	orbit: Orbit,
	bounds: { center: V3; radius: number }[],
	aspect = width / height
): Orbit {
	return frameOrbitBounds(orbit, bounds, aspect);
}

/** Encode the Particle shader's editor view markers. */
export function rasterParameters(view: View): [V4, V4, V4, V4] {
	const rows = projectionRows(view);
	rows[1][3] = -rows[1][3];
	rows[2][3] = -rows[2][3];
	return rows;
}

/** Output camera pose at the authored start of its optional continuous orbit. */
export function outputCamera(eye: V3, target: V3, pan: number, tilt: number, roll = 0) {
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
	const pitchedUp = plus(scale(up, ct), scale(forward, -st));
	const rollAngle = (roll % 360) * radians;
	const [sr, cr] = [Math.sin(rollAngle), Math.cos(rollAngle)];
	return {
		eye: plus(eye, scale(minus(frame[2], aimed), distance)),
		basis: [
			plus(scale(right, cr), scale(pitchedUp, sr)),
			plus(scale(pitchedUp, cr), scale(right, -sr)),
			aimed
		] as Basis,
		target
	};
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
