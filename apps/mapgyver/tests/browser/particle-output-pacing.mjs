import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { traceRows } from './native-particle-lifecycle.mjs';
import { isEditorDraw } from './particle-qualification-analysis.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const traces = path.join(directory, 'traces');
const native = await openNativeEditor({
	temporaryRoot: directory,
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces, MAPGYVER_GPU_PASSES: '1' }
});
let token;

async function post(route, body) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok && result.success !== false, JSON.stringify(result));
	return result;
}

const intent = (body) => post('intent', body);
const edit = async (namespace, payload) =>
	(await intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload })).result
		.value;
const presetEdit = (payload) => edit('golden.presets', payload);
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const events = async () =>
	(await traceRows(traces)).flat().flatMap(({ event }) => (event ? [event] : []));
const latestTick = async () => {
	const submitted = (await events()).findLast(
		({ Schedule }) => Schedule?.disposition === 'Submitted'
	);
	assert(submitted, 'the native renderer must be submitting frames');
	return submitted.Schedule;
};

function measure(rows, start, end) {
	assert.deepEqual(start.token.device, end.token.device, 'capture stays on one device');
	const range = (key) =>
		rows
			.map((row) => row[key])
			.filter(
				(entry) =>
					entry?.token?.device.runtime === start.token.device.runtime &&
					entry.token.device.generation === start.token.device.generation &&
					entry.token.serial > start.token.serial &&
					entry.token.serial <= end.token.serial
			);
	const schedules = range('Schedule').filter(({ disposition }) => disposition === 'Submitted');
	const draws = range('GpuPass').flatMap(({ token, work }) => {
		const render = work.Render;
		return render?.stage?.Raster === 'Sprites' ? [{ token, target: render.target }] : [];
	});
	const outputDraws = new Set(
		draws
			.filter(({ target }) => !isEditorDraw({ view_target: target }))
			.map(({ token }) => token.serial)
	);
	const editorDraws = new Set(
		draws
			.filter(({ target }) => isEditorDraw({ view_target: target }))
			.map(({ token }) => token.serial)
	);
	const delivered = range('Output').filter(({ outcome }) => outcome === 'Accepted');
	const shared = new Set(
		delivered
			.filter(({ spout_image, token }) => spout_image && outputDraws.has(token.serial))
			.map(({ token }) => token.serial)
	);
	const preview = new Set(
		delivered
			.filter(({ window_present, token }) => window_present && outputDraws.has(token.serial))
			.map(({ token }) => token.serial)
	);
	const plans = new Map(
		range('FrameCpu').map(({ token, generation }) => [token.serial, generation.identity.revision])
	);
	const samples = new Set(
		schedules.flatMap(({ token }) => (shared.has(token.serial) ? [plans.get(token.serial)] : []))
	);
	const pools = new Set(
		range('Procedure')
			.filter(({ step_ns }) => step_ns > 0)
			.map(({ storage }) => storage)
	);
	assert(!samples.has(undefined), 'each delivered sample must have a render-plan identity');
	return {
		slots: end.frame_index - start.frame_index,
		outputFrames: shared.size,
		previewFrames: preview.size,
		editorFrames: editorDraws.size,
		outputSamples: samples.size,
		pools: pools.size
	};
}

try {
	token = (await post('session', {})).token;
	const label = 'Light particle output';
	const { reference } = await edit('mapgyver.media', {
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label
	});
	let nodes = await graph();
	const media = nodes.find(({ uuid }) => uuid === reference.media);
	const scene = particleChild(nodes, media, 'particle_scene');
	const camera = particleChild(nodes, scene, 'camera');
	const position = particleChild(nodes, camera, 'position');
	const original = particleChild(nodes, scene, 'emitter');
	const { created_node: emitter } = await intent({
		kind: 'createUserItem',
		parent: scene.node_id,
		node_type: original.node_type,
		label: 'Second emitter',
		initial_params: []
	});
	nodes = await graph();
	await set(
		particleChild(
			nodes,
			nodes.find(({ uuid }) => uuid === emitter.uuid),
			'position'
		),
		{ Vec3: [0.8, 0, 0] }
	);
	const [screen] = (await edit('mapgyver.screens', { kind: 'InspectManager' })).snapshot.screens;
	assert.deepEqual(screen.surfaces[0].definition.source, reference);
	await edit('mapgyver.screens', {
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			enabled: true,
			target: {
				kind: 'Spout',
				sender: `MG-particle-pacing-${native.app.pid}`,
				extent: { width: 1920, height: 1080 }
			},
			frame_rate: { kind: 'Explicit', fps: 60 },
			anti_aliasing: 'Raw'
		}
	});
	const { membership } = await presetEdit({
		kind: 'addMember',
		source: media.uuid,
		destination: { kind: 'newGroup', label: 'Camera motion' }
	});
	nodes = await graph();
	const group = nodes.find(({ uuid }) => uuid === membership.group);
	const groupChildren = directChildren(nodes, group);
	const folder = groupChildren.find(({ decl_id }) => decl_id === 'presets');
	const transition = groupChildren.find(({ decl_id }) => decl_id === 'transition');
	await set(particleChild(nodes, transition, 'duration'), { Float: 2 });
	const { created_node: preset } = await intent({
		kind: 'createUserItem',
		parent: folder.node_id,
		node_type: 'preset',
		label: 'Camera move',
		initial_params: []
	});
	const destination = [3, 2, -5];
	await set(position, { Vec3: destination });
	const capture = await presetEdit({
		kind: 'capture',
		preset: preset.uuid,
		mode: { kind: 'manualSelection', members: [membership.member], slots: [] }
	});
	assert(capture.written > 0);
	await set(position, { Vec3: [-2, 0.5, -6] });

	const { page } = native;
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
	await tab('Medias').click({ timeout: 15000 });
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: label, exact: true }).click();
	await tab('Media Preview').click();
	const preview = page
		.locator('[data-panel-id="media-preview"] .native-preview[data-preview-installed="true"]')
		.first();
	await preview.waitFor({ timeout: 15000 });
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const viewport = page.getByRole('application', { name: 'Particle 3D viewport' });
	await viewport.locator('[data-preview-installed="true"]').waitFor({ timeout: 15000 });
	await preview.waitFor({ timeout: 15000 });
	await delay(400);
	const idleStart = await latestTick();
	await delay(1000);
	const idleEnd = await latestTick();
	await presetEdit({ kind: 'recall', preset: preset.uuid, mode: 'timed', scope: { kind: 'all' } });
	await delay(250);
	const recallStart = await latestTick();
	const intermediate = (await graph()).find(({ uuid }) => uuid === position.uuid).data.param.value
		.Vec3;
	assert(
		intermediate[0] > -2 && intermediate[0] < destination[0],
		'check a genuinely interpolating recall'
	);
	await delay(1150);
	const recallEnd = await latestTick();
	await delay(750);
	assert.deepEqual(
		(await graph()).find(({ uuid }) => uuid === position.uuid).data.param.value.Vec3,
		destination
	);
	const rows = await events();
	const idle = measure(rows, idleStart, idleEnd);
	const recall = measure(rows, recallStart, recallEnd);
	console.log(JSON.stringify({ idle, recall }, null, 2));
	if (!process.argv.includes('--measure-only')) {
		for (const sample of [idle, recall]) {
			assert(sample.slots >= 48, 'at least 0.8 seconds of 60 Hz render slots');
			assert(
				sample.outputFrames >= sample.slots * 0.95,
				'the Shared Texture receives fresh particle frames'
			);
			assert(
				sample.previewFrames >= sample.slots * 0.95,
				'the window accepts the output preview frames'
			);
			assert(
				sample.editorFrames >= sample.slots * 0.95,
				'the independent editor camera keeps pace'
			);
			assert.equal(sample.pools, 1, 'both cameras share one particle simulation');
		}
		assert(
			recall.outputSamples >= recall.outputFrames * 0.9,
			'the output receives intermediate camera samples throughout the recall'
		);
	}
} catch (error) {
	throw new Error(native.log(), { cause: error });
} finally {
	await native.close();
}
