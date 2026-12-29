// Ordinary app startup, Golden authoring, public channel discovery and rendered pixels.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

await mkdir('.work', { recursive: true });
const directory = await mkdtemp(path.resolve('.work/mapgyver-particle-projections-'));
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
let host, token;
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
const post = async (route, body) => (await request(route, body)).json();
async function intent(body) {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const edit = (payload, manager = 'media') =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${manager}`,
		operation: 'edit',
		payload
	});
const picker = async (parameter, { limit = 64, cursor = null, backwards = false } = {}) =>
	(
		await edit({
			kind: 'InspectTargetPicker',
			query: { parameter, folder: null, cursor, backwards, limit }
		})
	).page;
const choose = (parameter, target) => edit({ kind: 'SelectTargetPickerChoice', parameter, target });
let graph;
const snapshot = async () => (graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes);
function child(parent, key) {
	const node = particleChild(graph, parent, key);
	assert(node, `missing ${key} on ${parent.node_type}`);
	return node;
}
const set = (parent, key, value) =>
	intent({ kind: 'setParam', node: child(parent, key).node_id, value, behaviour: 'Append' });
const toggle = (node, enabled) =>
	intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });
const en = (value) => ({ Enum: value });
const f = (value) => ({ Float: value });
const vec = (...value) => ({ Vec3: value });

function measure(jpeg) {
	const width = 384,
		height = 216;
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
			'pipe:1'
		],
		{ input: jpeg, timeout: 5000 }
	);
	assert.ifError(image.error);
	assert.equal(image.status, 0, String(image.stderr));
	let count = 0,
		x = 0,
		y = 0,
		peak = 0,
		left = 0,
		right = 0;
	for (let i = 0; i < width * height; i++) {
		const r = image.stdout[3 * i];
		if (r < 30 || r < image.stdout[3 * i + 1] + 20) continue;
		const column = i % width;
		left += Number(column < width * 0.12);
		right += Number(column > width * 0.88);
		count++;
		x += column + 0.5;
		y += Math.floor(i / width) + 0.5;
		peak = Math.max(peak, r);
	}
	const corner = (12 * width + 12) * 3;
	const background = [...image.stdout.subarray(corner, corner + 3)];
	return { count, x: x / count / width, y: y / count / height, peak, left, right, background };
}
let hasRendered = false;
async function frame(label, reference, accepts, timeout = hasRendered ? 8000 : 60000) {
	const source = JSON.stringify(reference.kind ? reference : { kind: 'Channel', reference });
	const deadline = Date.now() + timeout;
	let result;
	do {
		const response = await request('browser-preview', { source, quality: 'high', refresh: true });
		if (response.status === 200) {
			hasRendered = true;
			result = measure(Buffer.from(await response.arrayBuffer()));
			if (accepts(result)) return result;
		}
		await delay(80);
	} while (Date.now() < deadline);
	assert.fail(`${label}: ${JSON.stringify(result)}\n${host.log()}`);
}

const near = (a, b) => Math.abs(a - b) < 0.035;
const at = (x, y) => (p) => p.count > 6 && near(p.x, x) && near(p.y, y);
const empty = (p) => p.count === 0;
let reference;
const channels = async () =>
	(await edit({ kind: 'InspectManager' })).snapshot.media.find(
		(node) => node.id === reference.media
	).channels;

try {
	host = await openInitialScreenHeadless(directory, {
		environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
	});
	token = (await post('session', {})).token;
	({ reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Projections'
	}));
	const media = (await snapshot()).find((node) => node.uuid === reference.media);
	const scene = child(media, 'particle_scene');
	const camera = child(scene, 'camera');
	const particles = child(scene, 'particles');
	const emitter = child(scene, 'emitter');
	const room = directChildren(graph, camera).find((node) => node.decl_id === 'room');
	const front = child(room, 'front');
	const back = child(room, 'back');
	const left = child(room, 'left');
	const frontEnabled = child(room, 'front_enabled');
	const dof = directChildren(graph, camera).find((node) => node.decl_id === 'depth_of_field');
	const min = child(camera, 'min_distance');
	const max = child(camera, 'max_distance');
	assert.equal(min.meta.can_be_disabled, true);
	assert.equal(max.meta.enabled, false);
	assert.equal(child(camera, 'projection').meta.label, 'Projection Mode');
	assert.equal(front.meta.can_be_disabled, false);
	assert.deepEqual(frontEnabled.data.param.value, { Bool: true });
	for (const key of [
		'projection_position',
		'projection_rotation',
		'room_size',
		'room_offset',
		'cylinder_eye',
		'cylinder_radius',
		'cylinder_height',
		'cylinder_ground',
		'dome_radius',
		'dome_height',
		'min_distance',
		'max_distance',
		'min_dist_fade',
		'max_dist_fade'
	]) {
		assert.equal(
			child(camera, key).data.param.constraints?.range ?? null,
			null,
			key + ' is unranged'
		);
	}
	const cam = (key, value) => set(camera, key, value);
	const mode = (value) => cam('projection', en(value));
	const face = (node) => ({ media: reference.media, channel: node.uuid });
	const reset = () => set(particles, 'reset', { Trigger: [] });
	const birth = async (x, y, z) => {
		await set(emitter, 'position', vec(x, y, z));
		await reset();
	};

	assert.deepEqual(
		(await channels()).map((channel) => channel.reference),
		[reference]
	);
	const { reference: matrixOutput } = await edit({ kind: 'CreateMedia', media_kind: 'Matrix' });
	const matrix = (operation) =>
		edit({ kind: 'Matrix', media: matrixOutput.media, edit: operation });
	const {
		items: [layer],
		columns: [column]
	} = (await matrix({ kind: 'Inspect' })).snapshot;
	await matrix({ kind: 'DropSource', layer: layer.id.id, column: column.id, source: media.uuid });
	const {
		cells: [cell]
	} = (await matrix({ kind: 'Inspect' })).snapshot;
	const [screen] = (await edit({ kind: 'InspectManager' }, 'screens')).snapshot.screens;
	await snapshot();
	const cellMedia = graph.find((node) => node.uuid === cell.media);
	const surface = graph.find((node) => node.uuid === screen.surfaces[0].reference.surface);
	const referenceChannel = child(cellMedia, 'channel').uuid;
	const surfaceChannel = child(surface, 'source_channel').uuid;
	const surfaceMedia = child(surface, 'source_media').uuid;
	await choose(surfaceMedia, media.uuid);
	for (const parameter of [surfaceChannel, referenceChannel]) {
		assert.deepEqual(
			(await picker(parameter)).entries.map(({ id }) => id),
			[reference.channel]
		);
	}
	await set(particles, 'paused', { Bool: true });
	await set(particles, 'point_size', f(72));
	await set(particles, 'fade', f(0));
	await set(emitter, 'speed', f(0));
	await set(emitter, 'rate', f(1));
	await set(emitter, 'lifetime', f(1));
	await set(emitter, 'birth_color', { Color: [1, 0, 0, 1] });
	await cam('position', vec(0, 2, -6));
	await cam('target_position', vec(0, 2, 0));
	await birth(0, 2, 2);
	const clear = await frame('standard centered', reference, at(0.5, 0.5));
	await toggle(min, true);
	await cam('min_distance', f(9));
	await frame('near clip', reference, empty);
	await cam('min_distance', f(6));
	await cam('min_dist_fade', f(4));
	const softer = (p) => at(0.5, 0.5)(p) && p.peak < clear.peak - 25;
	await frame('near fade', reference, softer);
	await toggle(min, false);
	await toggle(max, true);
	await cam('max_distance', f(7));
	await frame('far clip', reference, empty);
	await cam('max_distance', f(10));
	await cam('max_dist_fade', f(4));
	await frame('far fade', reference, softer);

	await cam('room_offset', vec(0, 2, 0));
	await mode('Room');
	const roomPreview = await edit({
		kind: 'InspectMediaPreview',
		query: { selected: media.uuid, document: null, channel: null, start: 0, count: 8 }
	});
	const roomOutputs = roomPreview.page.channels.channels;
	assert.deepEqual(
		roomOutputs.map((channel) => channel.label),
		['Front Wall', 'Right Wall', 'Back Wall', 'Left Wall', 'Floor', 'Ceiling']
	);
	const roomChoices = roomOutputs.map(({ label, reference }) => ({
		id: reference.channel,
		label,
		folder: false
	}));
	for (const parameter of [surfaceChannel, referenceChannel]) {
		const page = await picker(parameter);
		assert.deepEqual(page.entries, roomChoices, 'picker matches the exposed Room channels');
		assert.equal(page.current.id, reference.channel);
		assert.equal(page.current.present, false, 'the saved Final is unavailable in Room mode');
	}
	const dropped = await edit(
		{ kind: 'DropSource', screen: screen.id, surface: surface.uuid, source: media.uuid },
		'screens'
	);
	assert.deepEqual(dropped.snapshot.definition.source, face(front));
	await choose(surfaceMedia, null);
	await choose(surfaceMedia, media.uuid);
	assert.deepEqual((await picker(surfaceChannel)).current, {
		id: front.uuid,
		label: 'Front Wall',
		present: true
	});
	await choose(surfaceChannel, back.uuid);
	assert.deepEqual((await picker(surfaceChannel)).current, {
		id: back.uuid,
		label: 'Back Wall',
		present: true
	});
	const screenPreview = { kind: 'Screen', screen: screen.id };
	const firstPage = await picker(referenceChannel, { limit: 3 });
	assert.deepEqual(firstPage.entries, roomChoices.slice(0, 3));
	assert.equal(firstPage.before, null);
	const secondPage = await picker(referenceChannel, { limit: 3, cursor: firstPage.after });
	assert.deepEqual(secondPage.entries, roomChoices.slice(3));
	assert.equal(secondPage.after, null);
	assert.deepEqual(
		(await picker(referenceChannel, { limit: 3, cursor: secondPage.before, backwards: true }))
			.entries,
		firstPage.entries
	);
	await choose(referenceChannel, back.uuid);
	assert.deepEqual((await picker(referenceChannel)).current, {
		id: back.uuid,
		label: 'Back Wall',
		present: true
	});
	const alias = (
		await edit({ kind: 'InspectChannels', query: { media: cell.media, start: 0, count: 1 } })
	).page.channels[0];
	assert.deepEqual(alias.definition.source.target, face(back));
	await frame('room front without resetting the held pool', face(front), at(0.5, 0.5));
	await frame('room back is not a copy of the front', face(back), empty);
	await cam('background_color', { Color: [0, 0, 1, 1] });
	const blue = ({ background: [r, g, b] }) => r < 15 && g < 15 && b > 230;
	await frame(
		'room background behind the held particle',
		face(front),
		(p) => at(0.5, 0.5)(p) && blue(p)
	);
	await frame(
		'same camera background on an empty room face',
		face(back),
		(p) => empty(p) && blue(p)
	);
	await frame(
		'the Matrix Reference uses its selected room face',
		alias.reference,
		(p) => empty(p) && blue(p)
	);
	await frame('the Screen uses its selected room face', screenPreview, (p) => empty(p) && blue(p));
	await cam('background_color', { Color: [0, 0, 0, 1] });
	await cam('projection_position', vec(1, 0, 0));
	await frame('moving the Room rig moves its rendered walls', face(front), at(0.25, 0.5));
	await cam('projection_position', vec(0, 0, 0));
	await cam('projection_rotation', vec(0, -90, 0));
	await frame('rotated room transfers the view to the left wall', face(left), at(0.5, 0.5));
	await frame('rotated room front looks away', face(front), empty);
	await cam('projection_rotation', vec(0, 0, 0));
	await cam('max_distance', f(1.5));
	await frame('room applies the same max distance radially', face(front), empty);
	await cam('max_distance', f(4));
	await frame('room distance fade still applies', face(front), softer);
	await cam('max_distance', f(10));
	const roomSharp = await frame(
		'room without defocus',
		face(front),
		(p) => at(0.5, 0.5)(p) && p.peak > 235
	);
	await cam('focus_distance', f(0.5));
	await cam('max_blur', f(48));
	await toggle(dof, true);
	await frame(
		'room renders radial depth of field',
		face(front),
		(p) => at(0.5, 0.5)(p) && p.peak < roomSharp.peak - 20
	);
	await cam('focus_anchor', en('Element'));
	await cam('focus_element', { Reference: { uuid: emitter.uuid } });
	await cam('focus_distance', f(0));
	await frame(
		'room focuses at the selected element radius',
		face(front),
		(p) => at(0.5, 0.5)(p) && p.peak === roomSharp.peak
	);
	await toggle(dof, false);
	await set(particles, 'render_mode', en('Solid Mesh'));
	await set(particles, 'point_size', f(5));
	await set(particles, 'emissive', f(1));
	await cam('max_blur', f(64));
	// Switching from sprites can cold-compile the solid and depth pipelines on wgpu.
	const roomMesh = await frame(
		'small lit mesh on the front wall',
		face(front),
		(p) => at(0.5, 0.5)(p) && p.peak > 200 && p.count < roomSharp.count / 4,
		45000
	);
	await toggle(dof, true);
	await frame(
		'room mesh focuses at the selected element',
		face(front),
		(p) => at(0.5, 0.5)(p) && p.peak === roomMesh.peak
	);
	await cam('focus_anchor', en('Camera'));
	await cam('focus_distance', f(0.5));
	await frame(
		'room mesh defocuses outside the radial focus range',
		face(front),
		(p) => p.peak > 30 && p.peak < roomMesh.peak - 20,
		45000
	);
	await toggle(dof, false);
	await set(particles, 'render_mode', en('Sprite'));
	await set(particles, 'point_size', f(72));
	await choose(surfaceChannel, front.uuid);
	await frame('room face routed to a Screen', screenPreview, at(0.5, 0.5));
	await cam('room_anchor', en('Left'));
	await cam('room_offset', vec(2, 2, 0));
	await frame('off-axis room uses physical wall coordinates', face(front), at(0.75, 0.5));
	await cam('front_enabled', { Bool: false });
	assert.deepEqual((await channels())[0].reference, face(front), 'disabled face remains routable');
	assert.deepEqual((await picker(surfaceChannel)).entries, roomChoices);
	await frame('a disabled face does not leak through its saved Screen route', screenPreview, empty);
	await intent({ kind: 'undo' });
	await frame('undo restores the same Screen route', screenPreview, at(0.75, 0.5));
	await intent({ kind: 'redo' });
	await frame('redo mutes the same Screen route', screenPreview, empty);
	await cam('lens_type', en('Orthographic'));
	await cam('projection_position', vec(1, 2, 3));
	await cam('projection_rotation', vec(10, 20, 30));
	const saved = path.join(directory, 'room.mapgyver');
	const before = await channels();
	assert((await post('project-save', { path: saved })).ok);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	assert.deepEqual(await channels(), before, 'face IDs and visibility survive reopen');
	await snapshot();
	const savedCamera = graph.find((node) => node.uuid === camera.uuid);
	assert.deepEqual(child(savedCamera, 'room_offset').data.param.value, vec(2, 2, 0));
	assert.deepEqual(child(savedCamera, 'front_enabled').data.param.value, { Bool: false });
	assert.deepEqual(child(savedCamera, 'projection_position').data.param.value, vec(1, 2, 3));
	assert.deepEqual(child(savedCamera, 'projection_rotation').data.param.value, vec(10, 20, 30));
	const liveCam = (key, value) => set(savedCamera, key, value);
	const liveMode = (value) => liveCam('projection', en(value));
	const liveEmitter = graph.find((node) => node.uuid === emitter.uuid);
	const liveParticles = graph.find((node) => node.uuid === particles.uuid);
	const liveBirth = async (x, y, z) => {
		await set(liveEmitter, 'position', vec(x, y, z));
		await set(liveParticles, 'reset', { Trigger: [] });
	};

	await liveMode('Cylinder');
	for (const [parameter, output] of [
		[surfaceChannel, front],
		[referenceChannel, back]
	]) {
		const page = await picker(parameter);
		assert.deepEqual(
			page.entries.map(({ id }) => id),
			[reference.channel]
		);
		assert.equal(page.current.id, output.uuid);
		assert.equal(page.current.present, false);
	}
	await liveCam('projection_position', vec(0, 0, 0));
	await liveCam('projection_rotation', vec(0, 0, 0));
	assert.deepEqual(
		(await channels()).map((channel) => channel.reference),
		[reference]
	);
	await liveCam('cylinder_eye', vec(0, 2, 0));
	await liveBirth(0, 2, 2);
	await frame('cylinder center', reference, at(0.5, 0.5));
	await liveCam('cylinder_ground', f(0.5));
	await frame('cylinder ground offset', reference, at(0.5, 0.75));
	await liveCam('cylinder_spread', f(90));
	await liveCam('projection_rotation', vec(0, -90, 0));
	await frame('rotating the cylinder moves its partial arc', reference, empty);
	await liveCam('projection_rotation', vec(0, 0, 0));
	await liveCam('cylinder_angle', f(90));
	await frame('cylinder excludes outside the arc', reference, empty);
	await liveCam('cylinder_angle', f(0));
	await frame('cylinder angle offset restores content', reference, at(0.5, 0.75));
	await liveCam('cylinder_spread', f(360));
	await liveBirth(0, 2, -2);
	await frame(
		'closed cylinder crosses both sides of the seam',
		reference,
		(p) => p.left > 3 && p.right > 3
	);

	await liveMode('Dome');
	await liveBirth(0, 2, 2);
	const dome = (await channels())[0];
	assert.equal(dome.definition.size.extent.width, dome.definition.size.extent.height);
	await frame('180° Dome Master places front below zenith', reference, at(0.5, 0.75));
	await liveCam('projection_position', vec(0, 1.5, 0));
	await frame(
		'dome translates away from the world origin',
		reference,
		at(0.5, 0.5 + Math.atan(4) / Math.PI)
	);
	await liveCam('projection_position', vec(0, 0, 0));
	await liveCam('projection_rotation', vec(0, -90, 0));
	await frame('dome rotation moves the front to the left', reference, at(0.25, 0.5));
	await liveCam('projection_rotation', vec(0, 0, 0));
	await liveCam('max_distance', f(2));
	await frame('dome applies the same radial max distance', reference, empty);
	await liveCam('max_distance', f(10));
	await liveCam('dome_height', f(2));
	await frame(
		'dome height remaps toward zenith',
		reference,
		at(0.5, 0.5 + Math.atan(0.5) / Math.PI)
	);
	await liveCam('dome_height', f(4));
	await liveCam('dome_mode', en('Dome Master 210°'));
	await frame('210° Dome Master', reference, at(0.5, 0.5 + 45 / 210));
	await liveBirth(0, -0.5, 4);
	await frame(
		'210° Dome Master includes below the horizon',
		reference,
		(p) => p.count > 6 && p.y > 0.92
	);
	await liveCam('dome_mode', en('Dome Master 180°'));
	await frame('180° Dome Master crops below the horizon', reference, empty);
	await liveCam('dome_mode', en('Equirectangular'));
	const eq = (await channels())[0].definition.size.extent;
	assert.equal(eq.width, eq.height * 2);
	await liveBirth(0, 2, 2);
	await frame('equirectangular packs the full sphere', reference, at(0.5, 0.25));

	const originalLens = child(savedCamera, 'lens_type');
	const old = JSON.parse(await readFile(saved, 'utf8'));
	const find = (record, uuid) =>
		record.uuid === uuid
			? record
			: (record.children ?? []).map((node) => find(node, uuid)).find(Boolean);
	// Older Room files toggled the Channel node. Import its state into the Boolean.
	const prior = structuredClone(old);
	const priorRoom = find(prior.root, room.uuid);
	priorRoom.children = priorRoom.children.filter(
		(node) => node.meta?.decl_id !== 'room/front_enabled'
	);
	const priorFront = find(priorRoom, front.uuid);
	priorFront.meta.enabled = false;
	priorFront.meta.can_be_disabled = true;
	const priorPath = path.join(directory, 'legacy-room-switch.mapgyver');
	await writeFile(priorPath, JSON.stringify(prior));
	assert.equal((await post('project-load', { path: priorPath })).path, priorPath);
	const priorCamera = (await snapshot()).find((node) => node.uuid === camera.uuid);
	assert.deepEqual(child(priorCamera, 'front_enabled').data.param.value, { Bool: false });
	assert.equal(child(priorCamera, 'front').uuid, front.uuid);
	assert.equal(child(priorCamera, 'front').meta.enabled, true);

	// A grouped legacy Lens/Projection record must preserve the existing orthographic setting and ID.
	const oldCamera = find(old.root, camera.uuid);
	oldCamera.children = oldCamera.children.filter((node) => node.meta?.decl_id !== 'projection');
	const oldLens = find(oldCamera, originalLens.uuid);
	// Defaults can be elided from a save, so retain a full authored lens leaf.
	assert(oldLens, 'lens record is present');
	oldLens.meta.decl_id = 'lens/projection';
	oldLens.data ??= {};
	oldLens.data.value = en('Orthographic');
	const legacy = path.join(directory, 'legacy-lens.mapgyver');
	await writeFile(legacy, JSON.stringify(old));
	assert.equal((await post('project-load', { path: legacy })).path, legacy);
	const migrated = (await snapshot()).find((node) => node.uuid === camera.uuid);
	assert.deepEqual(child(migrated, 'projection').data.param.value, en('Standard'));
	assert.deepEqual(child(migrated, 'lens_type').data.param.value, en('Orthographic'));
	assert.equal(child(migrated, 'lens_type').uuid, originalLens.uuid);
	console.log(
		JSON.stringify({
			result: 'pass',
			projections: 4,
			roomFaces: 6,
			screenPicker: true,
			matrixReferencePicker: true
		})
	);
} finally {
	try {
		await host?.close();
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
}
