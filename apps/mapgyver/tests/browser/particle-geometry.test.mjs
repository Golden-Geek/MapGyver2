import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assemblyRows, pickAttachment } from '../../ui/src/lib/particle/attachment-graph.ts';
import { spatialDrag, spatialEdit } from '../../ui/src/lib/particle/drag.ts';
import {
	axisCoordinate,
	axes,
	basis,
	camera,
	cameraTransition,
	cubeFaces,
	dot,
	faceOrbit,
	frameAll,
	gridLines,
	gridPlane,
	home,
	localAxes,
	minus,
	origin,
	outputCamera,
	planePoint,
	plus,
	project,
	projectGridLine,
	projectViewCube,
	rasterParameters,
	ringDelta,
	ringVector,
	rotate,
	rotationRings,
	scale,
	wheelZoom
} from '../../ui/src/lib/particle/geometry.ts';

const close = (a, b) => assert(Math.abs(a - b) < 1e-8, `${a} != ${b}`);

test('picking resolves the nearest active oriented guide independently of draw and folder order', () => {
	for (const orthographic of [0, 0.6, 1]) {
		const view = camera({ ...home(), orthographic }, [1024, 640]);
		const center = [1, 0, 0];
		const pointer = project(view, center);
		const guide = (center) => ({
			attachment: {
				active: true,
				drawable: true,
				angles: [20, 45, -70],
				guide: { center, size: [1, 1, 0.05] }
			}
		});
		const near = guide(center);
		const far = guide(plus(center, scale(view.basis[2], 1)));
		const inactive = guide(center);
		inactive.attachment.active = false;
		const empty = guide(center);
		empty.attachment.drawable = false;
		for (const objects of [
			[inactive, empty, near, far],
			[far, near, inactive, empty]
		]) {
			assert.equal(pickAttachment(view, pointer, objects), near);
			assert.equal(pickAttachment(view, [0, 0], objects), undefined);
		}
		assert.equal(pickAttachment(view, pointer, [empty, inactive]), undefined);
	}
});

test('attachment search keeps ancestors and expansion follows the row identity', () => {
	const member = (label, node_id, parent = null) => ({
		node: { uuid: label, node_id, meta: { label } },
		attachment: { parent }
	});
	const rows = [
		member('Hand', 1, 'Arm'),
		member('Rig', 2),
		member('Arm', 3, 'Rig'),
		member('Other', 4)
	];
	const labels = (term, open) =>
		assemblyRows(rows, term, open).map(({ node, level }) => [node.uuid, level]);
	assert.deepEqual(labels('', { 3: false }), [
		['Rig', 0],
		['Arm', 1],
		['Other', 0]
	]);
	assert.deepEqual(labels('hand', { 2: false }), [
		['Rig', 0],
		['Arm', 1],
		['Hand', 2]
	]);
});

test('editor guides use the same camera registers and pixel coordinates as the GPU projection', () => {
	const point = [1.1, 0.3, -1.5];
	for (const viewport of [
		[240, 680],
		[800, 450],
		[1460, 390]
	]) {
		const view = camera(home(), viewport);
		const [eye, right, up, forward] = rasterParameters(view);
		const w = -up[3];
		const h = forward[3];
		assert.deepEqual([w, h], viewport);
		const rel = minus(point, eye);
		const denominator = dot(rel, forward) * eye[3] - right[3];
		const clipX = (dot(rel, right) / denominator) * (h / w);
		const clipY = dot(rel, up) / denominator;
		const [x, y] = project(view, point);
		close(x, ((1 + clipX) * w) / 2);
		close(y, ((1 - clipY) * h) / 2);
		close(axisCoordinate(view, project(view, plus(point, axes[0])), point, axes[0]), 1);
	}
});

test('the view cube uses vanishing lines and follows camera orientation without inheriting dolly or pan', () => {
	const orbit = home();
	const cube = projectViewCube(camera(orbit));
	assert.deepEqual(
		cube.map(({ face }) => face.name),
		['Right', 'Top', 'Front']
	);
	const {
		corners: [a, b, c, d]
	} = cube.find(({ face }) => face.name === 'Front');
	const length = (p, q) => Math.hypot(p[0] - q[0], p[1] - q[1]);
	assert(Math.abs(length(a, b) - length(d, c)) > 1, 'nearer parallel edge projects longer');
	assert.deepEqual(projectViewCube(camera({ ...orbit, target: [5, 6, 7], distance: 18 })), cube);
	for (const face of cubeFaces)
		assert.deepEqual(
			projectViewCube(camera(faceOrbit(orbit, face))).map(({ face }) => face.name),
			[face.name]
		);
	for (const { corners, labelTransform: m } of cube)
		[
			[0, 0],
			[48, 0],
			[48, 48],
			[0, 48]
		].forEach(([x, y], i) => {
			const w = m[3] * x + m[7] * y + m[15];
			close((m[0] * x + m[4] * y + m[12]) / w, corners[i][0]);
			close((m[1] * x + m[5] * y + m[13]) / w, corners[i][1]);
		});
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

test('positive Z points forward in the engine basis and the editor keeps positive X right', () => {
	assert.deepEqual(
		basis([0, 0, 0]).map((v) => v.map((n) => n || 0)),
		axes
	);
	const orbit = home();
	const view = camera(orbit);
	const front = camera(
		faceOrbit(
			orbit,
			cubeFaces.find(({ name }) => name === 'Front')
		)
	);
	const [x, y] = project(view, orbit.target);
	const [zx, zy] = project(view, plus(orbit.target, axes[2]));
	assert(zx > x && zy < y, 'the home Z arrow leads away from the viewer');
	assert(dot(view.basis[2], axes[2]) > 0);
	close(dot(front.basis[2], axes[2]), 1);
	close(dot(front.basis[0], axes[0]), 1);
	close(dot(camera(faceOrbit(orbit, cubeFaces[2])).basis[1], axes[2]), 1);
	close(axisCoordinate(view, [zx, zy], orbit.target, axes[2]), 1);
});

test('ring solve changes the intended signed Euler component', () => {
	const view = camera(home());
	const a = ringVector(view, project(view, axes[0]), origin, axes[1]);
	const b = ringVector(view, project(view, scale(axes[2], -1)), origin, axes[1]);
	close(ringDelta(a, b, axes[1]), 90);
});

test('the camera ring stays outside the projected axis rings in both rotation spaces', () => {
	const pose = [22, -35, 40];
	const pivot = [0.8, -0.3, 0.9];
	const point = {
		position: pivot,
		rotation: pose,
		params: {
			rotation: { data: { param: { value: { kind: 'vec3', value: pose } } } }
		}
	};
	for (const orbit of [home(), faceOrbit(home(), cubeFaces[0])]) {
		const view = camera(orbit, [480, 710]);
		const center = project(view, pivot);
		const radius = (point) =>
			Math.hypot(...project(view, point).map((value, i) => value - center[i]));
		const axis = view.basis[2];
		for (const directions of [axes, localAxes(pose)]) {
			const { inner, outer } = rotationRings(view, pivot, directions);
			inner.forEach((ring, i) =>
				ring.forEach((point) => close(dot(minus(point, pivot), directions[i]), 0))
			);
			outer.forEach((point) => close(dot(minus(point, pivot), axis), 0));
			assert(Math.min(...outer.map(radius)) - Math.max(...inner.flat().map(radius)) >= 13.99);
			const drag = spatialDrag(
				view,
				point,
				{
					role: 'rotation',
					index: 0,
					style: 'ring',
					axis,
					point: outer[0],
					wire: []
				},
				project(view, outer[0])
			);
			const value = drag.value(project(view, outer[16])).value;
			const expected = localAxes(rotate(pose, axis, 90));
			localAxes(value).forEach((vector, i) => vector.forEach((n, j) => close(n, expected[i][j])));
		}
	}
});

test('all six cube faces snap exactly, with a continuous projection shared by the GPU and drag ray', () => {
	const from = home();
	const anchor = [0.2, -0.75, 0.4];
	const point = plus(anchor, scale(axes[0], 1.65));
	for (const face of cubeFaces) {
		const to = faceOrbit(from, face);
		const final = camera(to);
		close(dot(final.basis[2], face.axis), -1);
		close(dot(final.basis[0], final.basis[1]), 0);
		close(Math.hypot(...final.basis[0]), 1);
		const near = project(final, point);
		project(final, plus(point, scale(final.basis[2], 2))).forEach((value, i) =>
			close(value, near[i])
		);
		for (const t of [0, 0.25, 0.5, 0.75, 1]) {
			const view = camera(cameraTransition(from, to, t));
			const [eye, right, up, forward] = rasterParameters(view);
			const relative = minus(point, eye);
			const denominator = dot(relative, forward) * eye[3] - right[3];
			const pixel = project(view, point);
			close(pixel[0], 400 + (225 * dot(relative, right)) / denominator);
			close(pixel[1], 225 - (225 * dot(relative, up)) / denominator);
			const planar = plus(anchor, plus(scale(view.basis[0], 0.6), scale(view.basis[1], 0.35)));
			planePoint(view, project(view, planar), anchor, view.basis[2]).forEach((n, i) =>
				close(n, planar[i])
			);
		}
	}
	const top = faceOrbit(from, cubeFaces[2]);
	const right = faceOrbit(from, cubeFaces[0]);
	close(cameraTransition(top, right, 0.5).orthographic, 1);
	close(axisCoordinate(camera(top), project(camera(top), point), anchor, axes[0]), 1.65);
});

test('projection changes dolly the eye and lens together without resizing the target plane', () => {
	const from = home();
	const to = { ...from, orthographic: 1 };
	const start = camera(from);
	const reference = plus(from.target, scale(start.basis[0], 1));
	const expected = project(start, reference);
	let previous = from.distance;
	for (const progress of [0.1, 0.25, 0.5, 0.75, 0.9, 0.98, 1]) {
		const orbit = cameraTransition(from, to, progress);
		const view = camera(orbit);
		const distance = dot(minus(orbit.target, view.eye), view.basis[2]);
		assert(distance > previous);
		previous = distance;
		project(view, reference).forEach((value, i) => close(value, expected[i]));
		const reversed = camera(cameraTransition(to, from, 1 - progress));
		close(reversed.slope, view.slope);
		close(reversed.offset, view.offset);
	}
	close(camera(to).slope, 0);
	assert(
		camera(cameraTransition(from, to, 0.5)).offset === 0,
		'most of the change uses a perspective lens'
	);
});

test('a single grid tilts from the ground to the orthographic working plane', () => {
	const from = home();
	const flat = gridPlane(from, camera(from));
	close(flat.right[1], 0);
	close(flat.up[1], 0);
	for (const face of cubeFaces) {
		const to = faceOrbit(from, face);
		const view = camera(to);
		const aligned = gridPlane(to, view);
		close(dot(aligned.right, view.basis[2]), 0);
		close(dot(aligned.up, view.basis[2]), 0);
		close(dot(minus(aligned.origin, to.target), view.basis[2]), 0);
	}
});

test('particle grid fades subdivisions without moving shared lines at zoom handoffs', () => {
	const grid = (distance) => {
		const orbit = { ...home(), distance };
		const { lines } = gridLines(orbit, camera(orbit));
		return new Map(lines.map((line) => [line.key, line]));
	};
	const distances = [8, 8 * 2 ** 0.25, 8 * Math.SQRT2, 8 * 2 ** 0.75];
	const detail = distances.map((distance) => grid(distance).get('0:1').opacity);
	close(detail[0], 1);
	close(detail[2], 0.5);
	assert(detail.every((opacity, i) => i === 0 || opacity < detail[i - 1]));
	for (const threshold of [0.5, 5, 8, 16, 50, 128, 1024]) {
		const near = grid(threshold * (1 - 1e-7));
		const far = grid(threshold * (1 + 1e-7));
		for (const key of new Set([...near.keys(), ...far.keys()])) {
			// The outermost chords can enter at the rim, where their radial opacity is zero.
			if (Math.abs(Number(key.split(':')[1])) > threshold / 2) continue;
			const a = near.get(key);
			const b = far.get(key);
			assert(Math.abs((a?.opacity ?? 0) - (b?.opacity ?? 0)) < 1e-5, key);
			if (a && b)
				for (let i = 0; i < 2; i++)
					assert(Math.hypot(...minus(a.wire[i], b.wire[i])) < threshold * 1e-6, key);
		}
	}
	assert(!grid(16).has('0:1'));
	close(grid(16).get('0:2').opacity, 1);
});

test('the grid stays world-aligned after panning and bounded across the zoom range', () => {
	const panned = { ...home(), target: [135.25, 3.75, -129.75] };
	for (const base of [panned, faceOrbit(panned, cubeFaces[0])]) {
		for (const distance of [0.35, 8, 15.99, 50, 1600]) {
			const orbit = { ...base, distance };
			const view = camera(orbit);
			const { right, up } = gridPlane(orbit, view);
			const { lines, origin: center, radius } = gridLines(orbit, view);
			assert(lines.length > 0 && lines.length <= 80);
			assert.equal(new Set(lines.map(({ key }) => key)).size, lines.length);
			for (const { key, wire, opacity } of lines) {
				const [axis, coordinate] = key.split(':').map(Number);
				assert(opacity > 0 && opacity <= 1);
				for (const point of wire) {
					const relative = minus(point, center);
					close(dot(relative, axis === 0 ? right : up), coordinate);
					close(Math.hypot(...relative), radius);
				}
			}
		}
	}
});

test('the round grid fade is anchored to the origin and its radius follows the camera zoom', () => {
	const base = faceOrbit(
		home(),
		cubeFaces.find(({ name }) => name === 'Front')
	);
	for (const target of [base.target, [1.5, 2, 4]]) {
		for (const distance of [4, 8, 24]) {
			const orbit = { ...base, target, distance };
			const view = camera(orbit);
			const { lines, origin: center, radius } = gridLines(orbit, view);
			close(radius, 0.65 * distance);
			for (const key of ['0:0', '1:0']) {
				const { wire } = lines.find((line) => line.key === key);
				const {
					line: [a, b],
					stops
				} = projectGridLine(view, wire, center, radius);
				const projectedOrigin = project(view, origin);
				projectedOrigin.forEach((value, i) => close((a[i] + b[i]) / 2, value));
				close(stops[0].alpha, 0);
				close(stops[2].alpha, 0.5);
				close(stops[4].alpha, 1);
				close(stops[6].alpha, 0.5);
				close(stops[8].alpha, 0);
			}
		}
	}
});

test('perspective grid fade projects world-space stops and survives near-plane clipping', () => {
	const orbit = home();
	const view = camera(orbit);
	const { lines, origin: center, radius } = gridLines(orbit, view);
	const { wire } = lines.find(({ key }) => key === '1:0');
	const {
		line: [a, b],
		stops
	} = projectGridLine(view, wire, center, radius);
	const projectedOrigin = project(view, origin);
	assert(Math.abs(stops[4].offset - 0.5) > 0.05, 'perspective offsets are nonuniform');
	projectedOrigin.forEach((value, i) => close(a[i] + (b[i] - a[i]) * stops[4].offset, value));
	const nearView = camera({ ...orbit, target: [0, 0.45, 5] });
	const clipped = projectGridLine(
		nearView,
		lines.find(({ key }) => key === '0:0').wire,
		center,
		radius
	);
	assert(clipped);
	assert(clipped.stops[0].alpha > 0 || clipped.stops.at(-1).alpha > 0);
	assert(
		clipped.stops.every(({ offset, alpha }) => Number.isFinite(offset) && Number.isFinite(alpha))
	);
});

test('rotation composes about a local, global or arbitrary camera axis without an Euler jump', () => {
	const rotation = [22, -35, 40];
	const [x, y, z] = localAxes(rotation);
	const local = localAxes(rotate(rotation, x, 90));
	for (let i = 0; i < 3; i++) {
		close(local[0][i], x[i]);
		close(local[1][i], z[i]);
		close(local[2][i], -y[i]);
	}
	const [globalX] = localAxes(rotate(rotation, axes[2], 90));
	[-x[1], x[0], x[2]].forEach((n, i) => close(n, globalX[i]));
	const cameraAxis = camera(home()).basis[2];
	for (const [i, original] of localAxes(rotation).entries())
		close(
			dot(original, cameraAxis),
			dot(localAxes(rotate(rotation, cameraAxis, 50))[i], cameraAxis)
		);
	const crossing = rotate([0, 0, 179], axes[2], 4);
	close(crossing[2], 183);
	const pitched = [18, 83, 39];
	const pitchAxis = scale(localAxes([0, 0, pitched[2]])[1], -1);
	close(rotate(pitched, pitchAxis, 7)[1], 90);
	close(rotate(pitched, pitchAxis, 8, [18, 90, 39])[1], 91);
});

test('home fits distant guide bounds while preserving the default perspective direction', () => {
	const bounds = [
		{ center: [-26, -3, 5], radius: 2 },
		{ center: [14, 8, -9], radius: 4 }
	];
	for (const [w, h] of [
		[800, 450],
		[240, 680]
	]) {
		const framed = frameAll(home(), bounds, w / h);
		const view = camera(framed, [w, h]);
		assert.equal(framed.orthographic, 0);
		assert.equal(framed.yaw, home().yaw);
		for (const { center, radius } of bounds)
			for (const axis of axes)
				for (const sign of [-1, 1]) {
					const [x, y] = project(view, plus(center, scale(axis, radius * sign)));
					assert(x > 0 && x < w && y > 0 && y < h);
				}
	}
});

test('dragging the center moves in camera space and a negative box face changes only its full width', () => {
	const at = [0.2, -0.75, 0.4];
	const object = {
		position: at,
		params: {
			translation: { data: { param: { value: { kind: 'vec3', value: at } } } },
			extent: { data: { param: { value: { kind: 'vec3', value: [1, 2, 3] } } } }
		}
	};
	const view = camera(cameraTransition(home(), faceOrbit(home(), cubeFaces[0]), 0.5));
	const [right, up, forward] = view.basis;
	const delta = plus(scale(right, 0.25), scale(up, -0.4));
	const plane = spatialDrag(
		view,
		object,
		{ role: 'translation', index: 0, style: 'center', axis: forward, point: at },
		project(view, at)
	);
	const moved = plane.value(project(view, plus(at, delta))).value;
	assert.equal(plane.initial.kind, 'vec3');
	moved.forEach((v, i) => close(v, at[i] + delta[i]));
	close(dot(minus(moved, at), forward), 0);

	const boxView = camera(faceOrbit(home(), cubeFaces[4]));
	const negativeX = scale(axes[0], -1);
	const face = plus(at, scale(negativeX, 0.5));
	const resize = spatialDrag(
		boxView,
		object,
		{ role: 'extent', index: 0, style: 'cube', axis: negativeX, point: face, gain: 2 },
		project(boxView, face)
	);
	const resized = resize.value(project(boxView, plus(face, scale(negativeX, 0.65)))).value;
	close(resized[0], 2.3);
	assert.deepEqual(resized.slice(1), [2, 3]);
});

test('targeted output camera orbits about its target and has a finite frame at the poles', () => {
	const eye = [0, 0.5, -6];
	const target = [0, 0.5, 0];
	const pose = outputCamera(eye, target, 90, 30);
	close(Math.hypot(...minus(pose.eye, target)), 6);
	for (let i = 0; i < 3; i++) close(pose.eye[i] + 6 * pose.basis[2][i], target[i]);
	close(pose.eye[0], -6 * Math.cos(Math.PI / 6));
	close(pose.eye[1], 0.5 - 3);
	const rolled = outputCamera(eye, target, 90, 30, 90);
	assert.deepEqual(rolled.eye, pose.eye);
	assert.deepEqual(rolled.basis[2], pose.basis[2]);
	close(dot(rolled.basis[0], pose.basis[1]), 1);
	close(dot(rolled.basis[1], pose.basis[0]), -1);
	const pole = outputCamera(eye, [0, 5, -6], 15, 0);
	close(dot(pole.basis[2], axes[1]), 1);
	close(dot(pole.basis[0], pole.basis[2]), 0);
	assert.deepEqual(outputCamera(eye, eye, 105, 35).eye, eye);
});

test('either camera endpoint can move independently or translate both in the same world direction', () => {
	const position = [0, 0.5, -6];
	const cameraTarget = [0, 0.5, 0];
	const param = (value) => ({ data: { param: { value: { kind: 'vec3', value } } } });
	const object = {
		position,
		cameraTarget,
		params: { translation: param(position), cameraTarget: param(cameraTarget) }
	};
	const view = camera(home());
	const [right, up, forward] = view.basis;
	const delta = plus(scale(right, 0.4), scale(up, 0.3));
	for (const [role, point, other] of [
		['translation', position, cameraTarget],
		['cameraTarget', cameraTarget, position]
	]) {
		const handle = { role, point, index: 0, style: 'center', axis: forward };
		const start = project(view, point);
		const end = project(view, plus(point, delta));
		const independent = spatialEdit(view, object, handle, start, false);
		const linked = spatialEdit(view, object, handle, start, true);
		assert.deepEqual(independent.params, [object.params[role]]);
		assert.deepEqual(
			linked.initial.values.map(({ value }) => value),
			[point, other]
		);
		assert.deepEqual(linked.value(start), linked.initial);
		const [primary, companion] = linked.value(end).values.map(({ value }) => value);
		assert.deepEqual(independent.value(end).values[0].value, primary);
		primary.forEach((value, i) => close(value, point[i] + delta[i]));
		companion.forEach((value, i) => close(value, other[i] + delta[i]));
	}
});

test('viewport zoom distinguishes mouse notches from continuous touchpad input', () => {
	const wheel = (deltaY, deltaMode = 0, extra = {}) =>
		wheelZoom({ deltaY, deltaMode, ctrlKey: false, ...extra }, 450);
	assert.deepEqual(wheel(120, 0, { wheelDeltaY: -120 }), { logDelta: 0.192, notched: true });
	assert(wheel(-3, 1).notched);
	assert(wheel(1, 2).notched);
	assert(!wheel(3.2).notched);
	assert(!wheel(32, 0, { wheelDeltaY: -120 }).notched);
	assert(!wheel(99.25).notched);
	assert(!wheel(120, 0, { ctrlKey: true }).notched);
	assert.equal(wheel(-900).logDelta, -0.64);
});
