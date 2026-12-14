import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const deferred = process.argv.includes('--deferred');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-particle-solid-'));
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token, reference, nodes;
async function request(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route}: ${response.status} ${response.ok ? '' : await response.text()}`);
	return response;
}
const post = async (route, body) => {
	const result = await (await request(route, body)).json();
	// Project replacement can require a cold renderer for the next image.
	if (route === 'project-load') rendered = false;
	return result;
};
async function intent(body, success = true) {
	const ack = await post('intent', body);
	assert.equal(ack.success, success, JSON.stringify(ack));
	return ack;
}
const snapshot = async () => (nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes);
const find = (uuid) => nodes.find((node) => node.uuid === uuid);
function child(owner, key) {
	const node = particleChild(nodes, owner, key);
	assert(node, `missing ${key} on ${owner.node_type}`);
	return node;
}
const set = (owner, key, value) =>
	intent({
		kind: 'setParam',
		node: child(find(owner.uuid) ?? owner, key).node_id,
		value,
		behaviour: 'Append'
	});
const toggle = (node, enabled) =>
	intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });
async function create(parent, label) {
	const item = parent.creatable_user_items.find((entry) => entry.label === label);
	assert(item, `${label} is missing from the scene creation menu`);
	const { created_node } = await intent({
		kind: 'createUserItem',
		parent: parent.node_id,
		node_type: item.node_type,
		label,
		initial_params: item.initial_params ?? []
	});
	await snapshot();
	return find(created_node.uuid);
}

const width = 320;
const height = 180;
function measure(jpeg) {
	const image = spawnSync(
		process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
		[
			'-v',
			'error',
			'-threads',
			'1',
			'-i',
			'pipe:0',
			'-vf',
			`scale=${width}:${height}`,
			'-f',
			'rawvideo',
			'-pix_fmt',
			'rgb24',
			'-threads',
			'1',
			'pipe:1'
		],
		{ input: jpeg, timeout: 5000 }
	);
	assert.ifError(image.error);
	assert.equal(image.status, 0, String(image.stderr));
	assert.equal(image.stdout.length, width * height * 3);
	let coverage = 0,
		receiver = 0,
		highlight = 0,
		xSum = 0,
		ySum = 0;
	for (let y = 0; y < height; y++) {
		for (let x = 0; x < width; x++) {
			const index = (y * width + x) * 3;
			const [r, g, b] = image.stdout.subarray(index, index + 3);
			if (Math.max(r, g, b) > 24) {
				coverage++;
				xSum += x;
				ySum += y;
			}
			if (x > width / 2 + 5 && g > r + 18) receiver += g;
			highlight = Math.max(highlight, r, g, b);
		}
	}
	const center = (Math.floor(height / 2) * width + Math.floor(width / 2)) * 3;
	// Largest step across either silhouette on the horizontal center line.
	const profiles = [0, 1].map((channel) => {
		const first = (channel * width) / 2;
		let edge = 0,
			total = 0,
			xSum = 0;
		for (let x = first + 1; x < first + width / 2; x++) {
			const index = (Math.floor(height / 2) * width + x) * 3 + channel;
			const color = image.stdout[index];
			edge = Math.max(edge, Math.abs(color - image.stdout[index - 3]));
			total += color;
			xSum += x * color;
		}
		return { edge, x: xSum / total };
	});
	const verticalRgb = [-16, 16].map((y) => [
		...image.stdout.subarray(center + 3 * y * width, center + 3 * y * width + 3)
	]);
	const red = [];
	for (let y = -5; y < 5; y++) {
		for (let x = -5; x < 5; x++) red.push(image.stdout[center + (y * width + x) * 3]);
	}
	return {
		pixelHash: createHash('sha256').update(image.stdout).digest('hex'),
		profiles,
		coverage,
		beam: [-68, -34, 0, 34, 68].map((x) => [
			...image.stdout.subarray(center + 3 * x, center + 3 * x + 3)
		]),
		vertical: verticalRgb.map(([r]) => r),
		verticalRgb,
		receiver,
		highlight,
		spread: Math.max(...red) - Math.min(...red),
		x: xSum / coverage,
		y: ySum / coverage,
		left: [...image.stdout.subarray(center - 21, center - 18)],
		right: [...image.stdout.subarray(center + 21, center + 24)],
		center: [...image.stdout.subarray(center, center + 3)]
	};
}
let rendered = false;
async function frame(label, accepts, source = { kind: 'Channel', reference }) {
	const deadline = Date.now() + (rendered ? 10000 : 95000);
	let result;
	do {
		const response = await request('browser-preview', {
			source: JSON.stringify(source),
			quality: 'high',
			refresh: true
		});
		if (response.status === 200) {
			rendered = true;
			result = measure(Buffer.from(await response.arrayBuffer()));
			if (accepts(result)) return result;
		}
		const log = host.log();
		if (log.includes('wgpu error:') || log.includes('render worker panicked')) {
			assert.fail(`${label}: renderer failure\n${log}`);
		}
		await delay(80);
	} while (Date.now() < deadline);
	assert.fail(`${label}: ${JSON.stringify(result)}\n${host.log()}`);
}

async function run() {
	token = (await post('session', {})).token;
	const created = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Solid Particles' }
	});
	reference = created.result.value.reference;
	await snapshot();
	const scene = child(find(reference.media), 'particle_scene');
	const settings = child(scene, 'particles');
	const camera = child(scene, 'camera');
	const front = child(scene, 'emitter');
	const back = await create(find(scene.uuid), 'Emitter');
	assert.deepEqual(child(settings, 'render_mode').data.param.value, { Enum: 'Sprite' });
	for (const name of ['solid_mesh', 'material']) {
		const group = directChildren(nodes, settings).find((node) => node.decl_id === name);
		assert.equal(group?.node_type, 'folder');
		assert.equal(group.meta.can_be_disabled, false);
	}
	const roundness = child(settings, 'cube_roundness');
	assert.equal(roundness.meta.enabled, false);
	assert.equal(roundness.meta.can_be_disabled, true);

	if (deferred) await set(settings, 'capacity', { Int: 131_072 });
	await set(settings, 'paused', { Bool: true });
	await set(settings, 'point_size', { Float: 100 });
	await set(settings, 'fade', { Float: 0 });
	await set(settings, 'render_mode', { Enum: 'Solid Mesh' });
	assert.deepEqual(child(settings, 'mesh_shape').data.param.value, { Enum: 'Sphere' });
	await set(camera, 'lens_type', { Enum: 'Orthographic' });
	for (const [emitter, position, color] of [
		[front, [-0.65, 0.5, 0], [1, 0.08, 0.02, 1]],
		[back, [0.65, 0.5, 1.3], [0.12, 0.9, 0.16, 1]]
	]) {
		await set(emitter, 'position', { Vec3: position });
		await set(emitter, 'birth_color', { Color: color });
		await set(emitter, 'rate', { Float: 1 });
		await set(emitter, 'lifetime', { Float: 1 });
		await set(emitter, 'speed', { Float: 0 });
	}
	await set(settings, 'reset', { Trigger: [] });
	await frame('studio lighting without authored lights', ({ coverage }) => coverage > 1600);
	const light = await create(find(scene.uuid), 'Light');
	assert.equal(light.meta.can_be_disabled, true);
	if (process.argv.includes('--defocus')) {
		const lens = directChildren(nodes, camera).find((node) => node.decl_id === 'depth_of_field');
		await set(settings, 'point_size', { Float: 64 });
		await set(settings, 'ambient', { Float: 0 });
		await set(settings, 'emissive', { Float: 1 });
		// Keep an active light so the high-capacity variant takes the deferred path.
		await set(light, 'shape', { Enum: 'Omni' });
		await set(light, 'position', { Vec3: [100, 100, 100] });
		await set(light, 'range', { Float: 1 });
		await set(front, 'position', { Vec3: [-1.6, 0.5, 0] });
		await set(back, 'position', { Vec3: [1.6, 0.5, 5] });
		await set(back, 'birth_color', { Color: [0.02, 1, 0.02, 0.65] });
		await set(settings, 'reset', { Trigger: [] });
		await set(camera, 'max_blur', { Float: 64 });
		await set(camera, 'focus_range', { Float: 0.2 });
		let previousHash;
		for (const shape of ['Sphere', 'Cube', 'Faceted Sphere']) {
			await set(settings, 'mesh_shape', { Enum: shape });
			if (shape === 'Faceted Sphere') await set(camera, 'lens_type', { Enum: 'Perspective' });
			await set(camera, 'focus_distance', { Float: 6 });
			const sharp = await frame(
				`${shape} with the lens off`,
				({ profiles, pixelHash }) =>
					pixelHash !== previousHash &&
					profiles[0].x < 120 &&
					profiles[1].x > (shape === 'Faceted Sphere' ? 180 : 205) &&
					profiles.every(({ edge }) => edge > 65)
			);
			await toggle(lens, true);
			const near = await frame(
				`${shape} with the foreground in focus`,
				({ profiles: [red, green] }) =>
					red.edge > sharp.profiles[0].edge * 0.9 && green.edge < sharp.profiles[1].edge * 0.75
			);
			await set(camera, 'focus_distance', { Float: 11 });
			const far = await frame(
				`${shape} with the background in focus`,
				({ profiles: [red, green] }) =>
					green.edge > sharp.profiles[1].edge * 0.9 && red.edge < sharp.profiles[0].edge * 0.75
			);
			await toggle(lens, false);
			await frame(
				`${shape} returns to sharp output`,
				({ pixelHash }) => pixelHash === sharp.pixelHash
			);
			previousHash = sharp.pixelHash;
			console.log(
				JSON.stringify({
					deferred,
					shape,
					sharp: sharp.profiles,
					near: near.profiles,
					far: far.profiles
				})
			);
		}
		return;
	}
	if (process.argv.includes('--studio-materials')) {
		// Keep the authored light active and beyond range to exercise either
		// shading path with the same studio illumination.
		await set(light, 'shape', { Enum: 'Omni' });
		await set(light, 'position', { Vec3: [100, 100, 100] });
		await set(light, 'range', { Float: 1 });
		await toggle(back, false);
		await set(front, 'position', { Vec3: [0, 0.5, 0] });
		await set(front, 'birth_color', { Color: [1, 1, 1, 1] });
		await set(settings, 'reset', { Trigger: [] });
		await set(settings, 'ambient', { Float: 0 });
		await frame('zero studio contribution', ({ coverage }) => coverage === 0);
		await set(settings, 'metallic', { Float: 1 });
		await set(settings, 'roughness', { Float: 0.04 });
		await set(settings, 'ambient', { Float: 0.6 });
		const polished = await frame('polished studio reflection', ({ center }) => center[0] > 110);
		await set(settings, 'roughness', { Float: 1 });
		const matte = await frame(
			'rough studio reflection',
			({ center }) => center[0] > 45 && center[0] < polished.center[0] - 18
		);
		await set(settings, 'metallic', { Float: 0 });
		const dielectric = await frame(
			'matte dielectric under the studio fill',
			({ center }) => center[0] > matte.center[0] + 30
		);
		await set(settings, 'metallic', { Float: 1 });
		await set(settings, 'roughness', { Float: 0.04 });
		await frame(
			'restored polished studio reflection',
			({ center, vertical }) =>
				center.every((value, i) => value === polished.center[i]) &&
				vertical.every((value, i) => value === polished.vertical[i])
		);
		console.log(JSON.stringify({ deferred, polished, matte, dielectric }));
		return;
	}
	if (process.argv.includes('--boxes')) {
		const { checkBoxes } = await import('./particle-box.mjs');
		return checkBoxes({ settings, front, back, light, roundness, set, toggle, frame, snapshot });
	}
	if (process.argv.includes('--flare')) {
		const { checkFlare } = await import('./particle-flare.mjs');
		const group = directChildren(nodes, light).find((node) => node.decl_id === 'lens_flare');
		return checkFlare({
			group,
			scene,
			settings,
			front,
			back,
			light,
			create,
			set,
			toggle,
			child,
			find,
			snapshot,
			frame,
			intent,
			post,
			directory
		});
	}
	const cloud = process.argv.includes('--cloud');
	const denseCloud = process.argv.includes('--dense-cloud');
	if (process.argv.includes('--volume') || cloud || denseCloud) {
		const checkVolume = denseCloud
			? (await import('./particle-cloud.mjs')).checkDenseCloud
			: cloud
				? (await import('./particle-cloud.mjs')).checkCloud
				: (await import('./particle-volume.mjs')).checkVolume;
		const group = directChildren(nodes, settings).find(
			(node) => node.decl_id === 'volumetric_light'
		);
		return checkVolume({
			group,
			settings,
			front,
			back,
			camera,
			light,
			set,
			toggle,
			child,
			find,
			snapshot,
			frame,
			intent,
			post,
			directory,
			reference
		});
	}
	// Establish a dark frame after installing the authored rig. The lit
	// reference then measures the directional light without a studio fill.
	await set(light, 'intensity', { Float: 0 });
	await set(settings, 'ambient', { Float: 0 });
	await set(light, 'position', { Vec3: [0, 0.5, 0.65] });
	await set(light, 'rotation', { Vec3: [0, -45, 0] });
	await set(light, 'range', { Float: 6 });
	await frame('directional shadow fixture with the light off', ({ coverage }) => coverage === 0);
	await set(light, 'intensity', { Float: 2 });
	const lit = await frame(
		'lit spheres',
		({ coverage, receiver }) => coverage > 1600 && receiver > 90000
	);
	await set(settings, 'cast_shadows', { Bool: true });
	const shadow = await frame(
		'directional shadow',
		({ receiver }) => receiver < lit.receiver * 0.8 && receiver > 0
	);
	await set(front, 'birth_color', { Color: [1, 0.08, 0.02, 0.5] });
	await set(settings, 'reset', { Trigger: [] });
	const partial = await frame(
		'half-opacity caster transmits part of the directional light',
		({ receiver }) => receiver > shadow.receiver * 1.08 && receiver < lit.receiver * 0.96
	);
	await set(front, 'birth_color', { Color: [1, 0.08, 0.02, 1] });
	await set(settings, 'reset', { Trigger: [] });
	await frame('restored directional shadow', ({ receiver }) => receiver < partial.receiver * 0.96);
	await set(light, 'cast_shadows', { Bool: false });
	await frame('per-light shadow toggle', ({ receiver }) => receiver >= lit.receiver * 0.95);
	await set(light, 'cast_shadows', { Bool: true });

	await set(light, 'position', { Vec3: [-1.95, 0.5, -1.3] });
	await set(light, 'range', { Float: 8 });
	for (const shape of ['Spot', 'Omni']) {
		await set(light, 'intensity', { Float: 0 });
		await set(settings, 'ambient', { Float: 0 });
		await frame('light off before shape change', ({ coverage }) => coverage === 0);
		await set(settings, 'cast_shadows', { Bool: false });
		await set(light, 'shape', { Enum: shape });
		await set(light, 'intensity', { Float: 12 });
		await set(settings, 'ambient', { Float: 0.24 });
		const lit = await frame(`lit ${shape} particles`, ({ receiver }) => receiver > 80000);
		await set(settings, 'cast_shadows', { Bool: true });
		await frame(
			`${shape} shadow (lit receiver ${lit.receiver})`,
			({ receiver }) => receiver < lit.receiver * 0.9 && receiver > 0
		);
	}

	await set(settings, 'cast_shadows', { Bool: false });
	// Keep an active light outside the scene so the depth and fade checks
	// exercise deferred lighting with exactly the same ambient reference.
	if (deferred) await set(light, 'position', { Vec3: [100, 100, 100] });
	else await toggle(light, false);
	await set(settings, 'ambient', { Float: 0.7 });
	if (process.argv.includes('--portable')) {
		await frame('smooth spheres in the independent editor', ({ coverage }) => coverage > 100, {
			kind: 'BrowserParticleView',
			reference,
			view: randomUUID()
		});
	}

	// With radius 20 px, both spheres cover the two samples 7 px from center.
	// The green center is farther away, but its surface is closer on the right.
	await set(settings, 'capacity', { Int: 1_000_002 });
	await set(front, 'position', { Vec3: [-0.2, 0.5, 0] });
	await set(back, 'position', { Vec3: [0.2, 0.5, 0.06] });
	await set(settings, 'reset', { Trigger: [] });
	await frame(
		'intersecting spheres exchange depth across two pools',
		({ coverage, left: [lr, lg], right: [rr, rg] }) =>
			coverage > 1600 && coverage < 2100 && lr > 100 && lr > lg * 2 && rg > 100 && rg > rr * 2
	);
	// Emission over black gives a known linear intensity at each opacity.
	await set(settings, 'ambient', { Float: 0 });
	await set(settings, 'emissive', { Float: 1 });
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await set(back, 'position', { Vec3: [0, 0.5, 1.3] });
	const layers = async (near, far) => {
		await set(front, 'birth_color', { Color: [1, 0, 0, near] });
		await set(back, 'birth_color', { Color: [0, 1, 0, far] });
		await set(settings, 'reset', { Trigger: [] });
	};
	const nearRgb =
		(r, g) =>
		({ center, spread }) =>
			Math.abs(center[0] - r) <= 6 && Math.abs(center[1] - g) <= 6 && center[2] <= 6 && spread < 8;
	await layers(1, 0.5);
	await frame('opaque surface rejects transparent fragments behind it', nearRgb(255, 0));
	await layers(0.5, 1);
	const over = await frame('half red over opaque green', nearRgb(188, 188));
	await layers(0.5, 0.5);
	const overlap = await frame(
		'two independent half-opacity surfaces',
		({ center: [r, g, b] }) => r > g && g > 120 && r < 185 && b < 6
	);
	const linear = (v) => ((v / 255 + 0.055) / 1.055) ** 2.4;
	assert(Math.abs(linear(overlap.center[0]) + linear(overlap.center[1]) - 0.75) < 0.04);
	// Replacing every live tint with fully opaque blue allows a single depth pass.
	// Dropping the override must restore the two transparent births without a reset.
	await set(settings, 'color_override', { Color: [0, 0, 1, 1] });
	await toggle(child(settings, 'color_override'), true);
	await frame('live opaque override', ({ center: [r, g, b] }) => r < 8 && g < 8 && b > 247);
	await toggle(child(settings, 'color_override'), false);
	await frame('transparent births survive an opaque override', nearRgb(...overlap.center));
	await layers(1, 0);
	const ramp = [];
	for (const [opacity, red] of [
		[1, 255],
		[0.75, 225],
		[0.5, 188],
		[0.25, 137],
		[0.01, 25],
		[0, 0]
	]) {
		await set(settings, 'material_color', { Color: [1, 1, 1, opacity] });
		const { center, spread } = await frame(`solid opacity ${opacity}`, nearRgb(red, 0));
		ramp.push({ opacity, center, spread });
	}
	const rotation = child(settings, 'mesh_rotation').data.param.value;
	await set(settings, 'mesh_shape', { Enum: 'Cube' });
	await set(settings, 'mesh_rotation', { Vec3: [0, 0, 0] });
	await set(settings, 'material_color', { Color: [1, 1, 1, 0.5] });
	const cube = await frame('a fading cube contributes only its front surface', nearRgb(188, 0));
	console.log(
		JSON.stringify({
			ramp,
			over: over.center,
			overlap: overlap.center,
			cube: cube.center,
			shadow: [shadow.receiver, partial.receiver, lit.receiver]
		})
	);
	await set(settings, 'mesh_shape', { Enum: 'Sphere' });
	await set(settings, 'mesh_rotation', rotation);
	await set(settings, 'material_color', { Color: [1, 1, 1, 1] });
	await set(settings, 'emissive', { Float: 0 });
	await set(settings, 'ambient', { Float: 0.7 });
	await set(front, 'birth_color', { Color: [1, 0.08, 0.02, 1] });
	await set(back, 'birth_color', { Color: [0.12, 0.9, 0.16, 1] });
	await set(settings, 'capacity', { Int: deferred ? 131_072 : 768 });
	await set(front, 'position', { Vec3: [-0.65, 0.5, 0] });
	await set(back, 'position', { Vec3: [0.65, 0.5, 1.3] });
	await set(settings, 'reset', { Trigger: [] });
	await frame('separate smooth spheres', ({ coverage }) => coverage > 2300);
	await set(settings, 'mesh_shape', { Enum: 'Faceted Sphere' });
	await set(settings, 'sphere_lod', { Int: 1 });
	const low = await frame('low LOD', ({ coverage }) => coverage > 400 && coverage < 1600);
	await set(settings, 'sphere_lod', { Int: 4 });
	await frame('sphere tessellation', ({ coverage }) => coverage > low.coverage * 1.22);
	await set(settings, 'mesh_shape', { Enum: 'Cube' });
	await set(settings, 'mesh_rotation', { Vec3: [0, 0, 0] });
	const sharp = await frame('sharp cube', ({ coverage }) => coverage > 2900);
	await set(settings, 'cube_roundness', { Float: 0.85 });
	await toggle(roundness, true);
	await frame('rounded cube silhouette', ({ coverage }) => coverage < sharp.coverage * 0.94);
	await intent({ kind: 'undo' });
	await frame('undo roundness', ({ coverage }) => coverage >= sharp.coverage * 0.99);
	await intent({ kind: 'redo' });
	const rounded = await frame('redo roundness', ({ coverage }) => coverage < sharp.coverage * 0.94);
	await set(settings, 'material_color', { Color: [0.08, 0.12, 0.35, 1] });
	await frame(
		'material tint',
		({ left, right, highlight }) =>
			left[0] < rounded.left[0] * 0.75 && right[1] < rounded.right[1] * 0.75 && highlight > 30
	);

	if (process.argv.includes('--portable')) {
		await frame('solid meshes in the independent editor camera', ({ coverage }) => coverage > 100, {
			kind: 'BrowserParticleView',
			reference,
			view: randomUUID()
		});
	}

	await set(camera, 'room_offset', { Vec3: [0, 0.5, -2] });
	await set(camera, 'projection', { Enum: 'Room' });
	await frame('solid meshes from the Room front camera', ({ coverage }) => coverage > 100, {
		kind: 'Channel',
		reference: { ...reference, channel: child(camera, 'front').uuid }
	});
	await set(camera, 'projection', { Enum: 'Standard' });

	await set(settings, 'material_color', { Color: [1, 1, 1, 1] });
	await set(settings, 'cube_roundness', { Float: 0 });
	// Reset prewarm interleaves the two births across different pools at this capacity.
	await set(settings, 'capacity', { Int: 1_000_002 });
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await set(back, 'position', { Vec3: [0, 0.5, 1.3] });
	await set(settings, 'reset', { Trigger: [] });
	const frontVisible = ({ center: [r, g, b] }) => r > 100 && r > Math.max(g, b) * 2;
	await frame('near particle occludes the farther pool', frontVisible);

	if (deferred) await toggle(light, false);
	const authored = path.join(directory, 'solid.mapgyver');
	assert.equal((await post('project-save', { path: authored })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: authored })).path, authored);
	await snapshot();
	assert.deepEqual(child(find(settings.uuid), 'mesh_shape').data.param.value, { Enum: 'Cube' });
	assert.equal(child(find(settings.uuid), 'cube_roundness').meta.enabled, true);
	assert.deepEqual(child(find(light.uuid), 'shape').data.param.value, { Enum: 'Omni' });
	assert.equal(find(light.uuid).meta.enabled, false);
	await frame('reopened solid project', frontVisible);

	if (process.argv.includes('--atlas')) {
		const { checkShadowAtlas } = await import('./particle-shadows.mjs');
		await checkShadowAtlas({
			scene: find(scene.uuid),
			settings: find(settings.uuid),
			front: find(front.uuid),
			back: find(back.uuid),
			light: find(light.uuid),
			create,
			set,
			intent,
			toggle,
			child,
			find,
			snapshot,
			frame,
			post,
			directory
		});
		if (process.argv.includes('--light-groups')) {
			await post('project-new', {});
			await post('project-load', { path: authored });
			await snapshot();
		}
	}

	if (process.argv.includes('--light-groups')) {
		const restoredScene = find(scene.uuid);
		const restoredSettings = find(settings.uuid);
		const restoredFront = find(front.uuid);
		const restoredBack = find(back.uuid);
		const group = await create(restoredScene, 'Light Group');
		const pattern = child(group, 'pattern');
		const template = child(group, 'template');

		await set(restoredSettings, 'capacity', { Int: deferred ? 131_072 : 64 });
		await set(restoredSettings, 'mesh_shape', { Enum: 'Sphere' });
		await set(restoredSettings, 'ambient', { Float: 0 });
		await set(restoredFront, 'lifetime', { Float: 1000 });
		await set(restoredFront, 'rate', { Float: 0.001 });
		await set(restoredBack, 'rate', { Float: 0 });
		await set(template, 'shape', { Enum: 'Omni' });
		await set(template, 'position', { Vec3: [0, 0.5, -2] });
		// Four local lights enable the grid. Two also cast six-face shadows.
		await set(pattern, 'count', { Int: 4 });
		await set(template, 'intensity', { Float: 4 });
		await set(pattern, 'shape', { Enum: 'Perlin Noise' });
		await snapshot();
		await set(pattern, 'noise_extent', { Vec3: [5, 2, 1] });
		await set(pattern, 'noise_seed', { Int: 154 });
		await set(pattern, 'speed', { Float: 0.22 });
		await set(pattern, 'animation_fade_time', { Float: 0 });
		await toggle(child(pattern, 'speed'), true);
		await set(restoredSettings, 'cast_shadows', { Bool: true });
		await set(restoredSettings, 'reset', { Trigger: [] });
		const held = await frame('lit by held Perlin group', ({ coverage }) => coverage > 800);
		await set(restoredSettings, 'paused', { Bool: false });
		const moving = await frame(
			'animated Perlin lights change the stationary mesh shading',
			({ center, coverage }) =>
				coverage > 400 && center.some((value, i) => Math.abs(value - held.center[i]) > 12)
		);
		await set(restoredSettings, 'paused', { Bool: true });
		await set(pattern, 'noise_volume', { Enum: 'Sphere' });
		await snapshot();
		await set(pattern, 'noise_radius', { Float: 1.8 });
		await set(template, 'intensity', { Float: 0 });
		await frame('zero intensity removes light and shadow work', ({ coverage }) => coverage === 0);
		await snapshot();
		const active = (node) => child(find(node.uuid), 'light_active').data.param.value.Bool;
		assert.equal(active(group), false);
		assert.equal(active(template), false);

		const groups = [group];
		for (let i = 1; i < 4; i++) groups.push(await create(find(scene.uuid), 'Light Group'));
		for (const [index, lightGroup] of groups.entries()) {
			const shared = child(lightGroup, 'template');
			await set(child(lightGroup, 'pattern'), 'count', { Int: 8 });
			await set(shared, 'intensity', { Float: index === 3 ? 0.75 : 0.15 });
			if (index < 3) {
				await set(shared, 'shape', { Enum: 'Omni' });
				await set(shared, 'position', { Vec3: [100, 100, 100] });
			}
		}
		const spare = await create(find(scene.uuid), 'Light');
		await snapshot();
		assert(groups.every(active), '32 active group members fit');
		assert.equal(active(spare), false, 'the 33rd light is bypassed');
		await set(restoredSettings, 'cast_shadows', { Bool: false });
		const last = child(find(groups[3].uuid), 'template');
		await toggle(spare, false);
		await set(last, 'intensity', { Float: 0 });
		await frame('the first 24 lights are outside the mesh range', ({ coverage }) => coverage === 0);
		await set(last, 'intensity', { Float: 0.75 });
		await frame('lights in slots 25–32 illuminate the mesh', ({ coverage }) => coverage > 800);
		await toggle(spare, true);
		await set(template, 'intensity', { Float: 0 });
		await snapshot();
		assert.equal(active(group), false);
		assert.equal(active(spare), true, 'the next light fills the freed slots');
		await intent({ kind: 'undo' });
		for (let attempt = 0; attempt < 30; attempt++) {
			await snapshot();
			if (active(group) && !active(spare)) break;
			await delay(40);
		}
		assert.deepEqual(child(find(template.uuid), 'intensity').data.param.value, { Float: 0.15 });
		assert.equal(active(group), true);
		assert.equal(active(spare), false);

		const savedGroups = path.join(directory, 'lights.mapgyver');
		assert.equal((await post('project-save', { path: savedGroups })).ok, true);
		assert.equal((await post('project-new', {})).ok, true);
		assert.equal((await post('project-load', { path: savedGroups })).path, savedGroups);
		await snapshot();
		assert.equal(active(group), true);
		assert.deepEqual(child(find(pattern.uuid), 'noise_volume').data.param.value, {
			Enum: 'Sphere'
		});
		assert.deepEqual(child(find(pattern.uuid), 'noise_seed').data.param.value, { Int: 154 });

		const particles = find(settings.uuid);
		// Isolate the high bit of the last packed mask. Moving the 32nd
		// light off the sphere and back forces a fresh preview at each step.
		const probe = find(spare.uuid);
		const blockers = groups.map((group) => find(group.uuid));
		for (const node of blockers) await toggle(node, false);
		const finalGroup = blockers.at(-1);
		await set(child(finalGroup, 'pattern'), 'count', { Int: 7 });
		await set(child(finalGroup, 'template'), 'shape', { Enum: 'Omni' });
		await set(child(finalGroup, 'template'), 'position', { Vec3: [-90, -90, -90] });
		await set(probe, 'shape', { Enum: 'Spot' });
		await snapshot();
		await set(probe, 'position', { Vec3: [0, 0.5, -2] });
		await set(probe, 'rotation', { Vec3: [0, 180, 0] });
		await set(probe, 'intensity', { Float: 0.3 });
		await set(probe, 'range', { Float: 4 });
		await set(probe, 'color', { Color: [1, 0, 0, 1] });
		const away = () => frame('beam points away', ({ coverage }) => coverage === 0);
		const toward = async (label) => {
			await set(probe, 'rotation', { Vec3: [0, 0, 0] });
			return frame(label, ({ center: [r, g, b] }) => r > 60 && r < 245 && g < 8 && b < 8);
		};
		await away();
		const direct = await toward('single direct spot');
		await set(probe, 'rotation', { Vec3: [0, 180, 0] });
		await away();
		for (const node of blockers) await toggle(node, true);
		await snapshot();
		assert(blockers.every(active) && active(probe), '31 local lights plus the final spot');
		const clustered = await toward('slot 32 casts on a clustered receiver');
		assert.deepEqual(clustered.center, direct.center);
		assert.equal(clustered.coverage, direct.coverage);
		await set(probe, 'position', { Vec3: [0, 0.5, -8] });
		await frame('clustered spot beyond range', ({ coverage }) => coverage === 0);
		await set(probe, 'position', { Vec3: [0, 0.5, -2] });
		await frame('clustered spot restored', ({ coverage }) => coverage === direct.coverage);
		console.log(
			JSON.stringify({
				direct: direct.center,
				clustered: clustered.center,
				coverage: clustered.coverage,
				animated: [held.center, moving.center]
			})
		);
		const emitterGroup = await create(find(scene.uuid), 'Emitter Group');
		const emissionPattern = child(emitterGroup, 'pattern');
		const emitter = child(emitterGroup, 'template');
		await set(find(front.uuid), 'rate', { Float: 0 });
		await set(particles, 'render_mode', { Enum: 'Sprite' });
		await set(particles, 'appearance', { Enum: 'Square' });
		await set(particles, 'point_size', { Float: 65 });
		await set(emitter, 'position', { Vec3: [0, 0.5, 0] });
		await set(emitter, 'birth_color', { Color: [1, 0.2, 0, 1] });
		await set(emitter, 'rate', { Float: 1 });
		await set(emitter, 'lifetime', { Float: 1 });
		await set(emitter, 'speed', { Float: 0 });
		await set(emissionPattern, 'shape', { Enum: 'Perlin Noise' });
		await snapshot();
		await set(emissionPattern, 'noise_extent', { Vec3: [4, 3, 0.5] });
		await set(emissionPattern, 'noise_seed', { Int: 73 });
		await set(particles, 'reset', { Trigger: [] });
		const first = await frame(
			'box noise offsets emitter births',
			({ coverage }) => coverage > 50 && coverage < 400
		);
		await set(emissionPattern, 'phase', { Float: 0.4 });
		await set(particles, 'reset', { Trigger: [] });
		await frame(
			'a different noise phase moves the births',
			({ x, y, coverage }) =>
				coverage > 50 && coverage < 400 && Math.hypot(x - first.x, y - first.y) > 3
		);
		console.log('Light groups, Perlin animation, active slots, and project reload passed');
	}

	console.log('Solid particle geometry, lighting, shadows, depth and project roundtrip passed');
}
try {
	await run();
} finally {
	await host.close();
}
