import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
	axisCoordinate,
	axes,
	basis,
	camera,
	home,
	origin,
	plus,
	project,
	rasterParameters,
	ringDelta,
	ringVector,
	scale
} from '../../ui/src/lib/particle/geometry.ts';

const close = (a, b) => assert(Math.abs(a - b) < 1e-8, `${a} != ${b}`);

test('editor guides use the same camera registers and pixel coordinates as the GPU projection', () => {
	const view = camera(home());
	const [eye, right, up, forward] = rasterParameters(view);
	const point = [1.1, 0.3, -1.5];
	const rel = point.map((n, i) => n - eye[i]);
	const inner = (axis) => rel.reduce((sum, n, i) => sum + n * axis[i], 0);
	const factor = 450 / (2 * inner(forward) * eye[3]);
	const [x, y] = project(view, point);
	close(x, 400 + inner(right) * factor);
	close(y, 225 - inner(up) * factor);
});

test('pointer projection returns the authored world or rotated-local axis distance', () => {
	const view = camera(home());
	for (const axis of [axes[0], basis([18, -25, 39])[0]]) {
		const at = [0.2, -0.75, 0.4];
		for (const distance of [0.35, 1.65]) {
			const pointer = project(view, plus(at, scale(axis, distance)));
			close(axisCoordinate(view, pointer, at, axis), distance);
		}
	}
});

test('ring solve changes the intended signed Euler component', () => {
	const view = camera(home());
	const a = ringVector(view, project(view, axes[0]), origin, axes[1]);
	const b = ringVector(view, project(view, scale(axes[2], -1)), origin, axes[1]);
	close(ringDelta(a, b, axes[1]), 90);
});
