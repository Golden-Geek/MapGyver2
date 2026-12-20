import assert from 'node:assert/strict';
import { readFileSync, openSync, closeSync, readSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const module = await WebAssembly.compile(readFileSync(new URL('../cloud.wasm', import.meta.url)));
const spec = JSON.parse(readFileSync(new URL('../scene.json', import.meta.url)));

async function guest(files) {
	let status = '';
	const params = [
		1,
		0,
		0,
		0,
		0,
		1,
		0,
		0,
		0,
		0,
		1,
		0,
		0,
		0,
		-12,
		1,
		0,
		0.52,
		7,
		0.005,
		1000,
		1920,
		1080,
		spec.capacity,
		800000,
		1,
		0,
		0.2
	];
	const outputs = [Buffer.alloc(0), Buffer.alloc(0), Buffer.alloc(0)];
	const bytes = (ptr, len) => Buffer.from(instance.exports.memory.buffer, ptr, len);
	const instance = await WebAssembly.instantiate(module, {
		scene: {
			input: (i) => params[i] ?? 0,
			seconds: () => performance.now() / 1000,
			read(i, offset, dst, len) {
				const f = files[i];
				if (typeof f === 'number') return readSync(f, bytes(dst, len), 0, len, Number(offset));
				const at = Number(offset);
				if (at >= f.length) return 0;
				return f.copy(bytes(dst, len), 0, at, at + len);
			},
			write(i, offset, src, len) {
				const at = Number(offset);
				if (outputs[i].length < at + len) {
					const next = Buffer.alloc(at + len);
					outputs[i].copy(next);
					outputs[i] = next;
				}
				bytes(src, len).copy(outputs[i], at);
				return len;
			},
			report: (ptr, len) => {
				status = bytes(ptr, len).toString();
			}
		}
	});
	const wasm = instance.exports;
	return {
		params,
		outputs,
		wasm,
		frame() {
			const ptr = wasm.update();
			assert(ptr >= -1, status);
			const count = wasm.count();
			assert(count <= params[24]);
			const points = new Float32Array(wasm.memory.buffer, wasm.draft(), wasm.draft_count() * 4);
			assert(points.length > 0 && points.length <= 131072 * 4);
			assert(points.every(Number.isFinite));
			return { count, ptr, status };
		},
		convert(ext) {
			let result = 1;
			for (let i = 0; result === 1 && i < 100; i++)
				result = wasm.convert(spec.imports.indexOf(ext));
			assert.equal(result, 0, status);
			return outputs;
		}
	};
}
const raw = Array.from({ length: 110000 }, (_, i) =>
	[i % 400, Math.trunc(i / 400), Math.sin(i), 255, 64, 0].join(' ')
).join('\n');
if (process.env.SCENE_XYZ) writeFileSync(process.env.SCENE_XYZ, raw);
const las = Buffer.alloc(227 + 26 * 400);
las.write('LASF');
las.writeUInt32LE(227, 96);
las[104] = 2;
las.writeUInt16LE(26, 105);
las.writeUInt32LE(400, 107);
for (let axis = 0; axis < 3; axis++) las.writeDoubleLE(0.001, 131 + axis * 8);
for (let i = 0; i < 400; i++) {
	las.writeInt32LE(i, 227 + i * 26);
	las.writeUInt16LE(65535, 227 + i * 26 + 20);
}
const binary = Buffer.alloc(24);
for (let i = 0; i < 6; i++) binary.writeFloatLE(i, i * 4);
const ply = Buffer.concat([
	Buffer.from(
		'ply\nformat binary_little_endian 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n'
	),
	binary
]);
const pcd = 'VERSION 0.7\nFIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nPOINTS 2\nDATA ';
for (const [ext, data, count] of [
	['ply', ply, 2],
	['pcd', pcd + 'ascii\n0 0 0\n1 1 1\n', 2],
	['pcd', Buffer.concat([Buffer.from(pcd + 'binary\n'), binary]), 2],
	['xyz', raw, 110000],
	['las', las, 400],
	[
		'ply',
		'ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 1 1\n',
		2
	],
	['pts', '2\n0 0 0\n1 1 1\n', 2],
	['csv', 'x,y,z\n0,0,0\n1,1,1\n', 2]
]) {
	const importer = await guest([Buffer.from(data)]);
	const outputs = importer.convert(ext);
	assert.equal(JSON.parse(outputs[0]).points, count);
	assert.equal(outputs[2].length, count * 18);
	const reader = await guest(outputs);
	reader.params[14] = -500;
	reader.params[25] = 0.001;
	const first = reader.frame();
	assert.equal(first.count, count);
	if (ext === 'xyz') {
		const data = new Float32Array(reader.wasm.memory.buffer, first.ptr, count * 4);
		let lo = Infinity,
			hi = -Infinity;
		for (let i = 0; i < data.length; i += 4) {
			lo = Math.min(lo, data[i]);
			hi = Math.max(hi, data[i]);
		}
		assert(Math.abs(hi - lo - 399) < 0.001, 'import preserves source units');
		// Pan a grid under a reduced budget. Follow a patch from the middle
		// to the right of frame, where its blocks still intersect the frustum.
		const grid = await guest(outputs);
		grid.params[24] = 40000;
		const patch = (angle) => {
			const c = Math.cos(angle),
				s = Math.sin(angle);
			const a = grid.params;
			a[0] = a[10] = c;
			a[2] = -s;
			a[8] = s;
			a[12] = -220 * s;
			a[14] = -220 * c;
			const frame = grid.frame();
			if (frame.ptr === -1) return null;
			const points = new Float32Array(grid.wasm.memory.buffer, frame.ptr, frame.count * 4);
			const result = new Set();
			for (let i = 0; i < points.length; i += 4) {
				const x = points[i],
					y = points[i + 1];
				if (Math.abs(x) < 12 && Math.abs(y) < 70)
					result.add(Math.round((x + 200) * 2) * 1000 + Math.round(y + 200));
			}
			return result;
		};
		const center = patch(0);
		assert(center.size > 500);
		const edge = patch(-0.67) ?? center;
		const overlap = [...center].filter((id) => edge.has(id)).length / center.size;
		console.log('center-to-edge retention', overlap);
		assert(overlap > 0.8);
	}
	assert.equal(reader.frame().ptr, -1);
	reader.params[14] = 1000;
	assert.equal(reader.frame().count, 0);
	console.log(ext, first);
}
for (const ext of ['laz', 'e57']) {
	const path = process.env['SCENE_' + ext.toUpperCase()];
	if (!path) continue;
	const source = readFileSync(path);
	const importer = await guest([source]);
	const outputs = importer.convert(ext);
	const reader = await guest(outputs);
	const first = reader.frame();
	assert(first.count > 0);
	console.log(ext, first);
}
for (const scan of process.argv.slice(2)) {
	const files = [scan, ...spec.siblings.map((name) => join(dirname(scan), name))].map((p) =>
		openSync(p, 'r')
	);
	try {
		const reader = await guest(files);
		reader.params[14] = -1300;
		reader.params[20] = 5000;
		const first = reader.frame();
		assert(first.count > 0);
		console.log(scan, first, 'draft', reader.wasm.draft_count());
		// Turn in place, keeping the camera position fixed and the budget tight.
		// Old prefixes retain their birth times even when slots move.
		const pan = await guest(files);
		const a = pan.params;
		a[20] = 5000;
		a[24] = 180000;
		a[25] = 0.2;
		function turn(angle) {
			const c = Math.cos(angle),
				s = Math.sin(angle);
			a[0] = a[10] = c;
			a[2] = -s;
			a[8] = s;
			a[12] = -650 * s;
			a[14] = -650 * c;
			const { count } = pan.frame();
			return Array.from(new Float32Array(pan.wasm.memory.buffer, pan.wasm.birth(), count));
		}
		const start = turn(0);
		const born = start[0];
		assert(start.length === a[24] && start.every((x) => x === born));
		const aged = turn(0.08);
		const retained = aged.filter((x) => x === born).length / start.length;
		console.log('retained after yaw', retained);
		assert(retained > 0.8);
		const opposite = turn(-0.15);
		assert(opposite.some((x) => x >= born));
		a[19] = 4500;
		assert.equal(turn(0).length, 0, 'near rejects the scan');
		a[19] = 0.1;
		a[20] = 1;
		a[14] = -50000;
		assert.equal(pan.frame().count, 0, 'far rejects the scan');
		a[20] = 100000;
		assert(pan.frame().count > 0);
		assert(
			new Float32Array(pan.wasm.memory.buffer, pan.wasm.birth(), pan.wasm.count()).every(
				(x) => x > born
			),
			'new points have fresh birth times'
		);
		const timings = [];
		for (let i = 0; i < 80; i++) {
			reader.params[14] = -1300 + i * 15;
			reader.params[12] = Math.sin(i * 0.05);
			const t = performance.now();
			reader.frame();
			timings.push(performance.now() - t);
		}
		console.log('decoder milliseconds p50 / p95', timings.sort((a, b) => a - b)[40], timings[76]);
	} finally {
		files.forEach((fd) => closeSync(fd));
	}
}
