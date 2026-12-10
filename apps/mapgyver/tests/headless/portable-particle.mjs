// Run against a locked build with portable preview and a real wgpu adapter (software is allowed).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenDesktop, openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to a portable MapGyver build');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-portable-particle-'));
const desktop = process.argv.includes('--desktop');
const host = await (desktop ? openInitialScreenDesktop : openInitialScreenHeadless)(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token;

async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route}: ${response.status} ${response.ok ? '' : await response.text()}`);
	return response;
}
const json = async (route, body) => (await post(route, body)).json();
async function intent(payload) {
	const reply = await json('intent', payload);
	assert(reply.success, JSON.stringify(reply));
	return reply.result?.value;
}
const inspect = (scope) => edit(scope, { kind: 'InspectManager' });
function edit(scope, payload) {
	return intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${scope}`,
		operation: 'edit',
		payload
	});
}
const set = (leaf, value) =>
	intent({ kind: 'setParam', node: leaf.node_id, value, behaviour: 'Append' });

function examine(jpeg) {
	const result = spawnSync(
		process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
		[
			'-v',
			'error',
			'-threads',
			'1',
			'-i',
			'pipe:0',
			'-f',
			'rawvideo',
			'-pix_fmt',
			'rgb24',
			'-threads',
			'1',
			'pipe:1'
		],
		{ input: jpeg, maxBuffer: 8 * 1024 * 1024, timeout: 5000 }
	);
	assert.ifError(result.error);
	assert.equal(result.status, 0, String(result.stderr));
	let mint = 0;
	let coral = 0;
	let violet = 0;
	let lit = 0;
	for (let i = 0; i < result.stdout.length; i += 3) {
		const [r, g, b] = [result.stdout[i], result.stdout[i + 1], result.stdout[i + 2]];
		if (g > 70 && g > Math.max(r, b) + 16) mint++;
		if (r > 70 && r > g + 16) coral++;
		if (b > 70 && b > r + 20 && r > g + 20) violet++;
		if (Math.max(r, g, b) > 85) lit++;
	}
	return {
		hash: createHash('sha256').update(result.stdout).digest('hex'),
		pixels: result.stdout.length / 3,
		mint,
		coral,
		violet,
		lit
	};
}

function viewer(label, source) {
	let after = null;
	let latest;
	return async function pull(accept = () => true, refresh = false) {
		const deadline = Date.now() + 12000;
		do {
			const response = await post('browser-preview', {
				source: JSON.stringify(source),
				quality: 'high',
				after,
				refresh
			});
			if (response.status === 200) {
				assert.equal(response.headers.get('content-type'), 'image/jpeg');
				const tag = response.headers.get('etag');
				assert(tag && (refresh || tag !== after), `${label}: missing or repeated frame tag`);
				after = tag;
				latest = {
					extent: JSON.parse(response.headers.get('x-gc-preview-extent')),
					...examine(Buffer.from(await response.arrayBuffer()))
				};
				if (accept(latest)) return latest;
			}
			await delay(80);
		} while (Date.now() < deadline);
		assert.fail(`${label}: no matching frame (${JSON.stringify(latest)})\n${host.log()}`);
	};
}

try {
	token = (await json('session', {})).token;
	const project = path.resolve('apps/mapgyver/examples/particle-spirals.mapgyver');
	assert.equal((await json('project-load', { path: project })).path, project);
	const [media] = (await inspect('media')).snapshot.media;
	const reference = media.channels[0].reference;
	const [screen] = (await inspect('screens')).snapshot.screens;
	assert.deepEqual(screen.surfaces[0].definition.source, reference);
	await edit('screens', {
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: { ...screen.definition, enabled: true }
	});
	const { nodes } = await json('snapshot', { scope: 'wholeGraph' });
	const child = (owner, key) =>
		nodes.find((node) => owner.children?.includes(node.node_id) && node.decl_id === key);
	const scene = child(
		nodes.find(({ uuid }) => uuid === media.id),
		'particle_scene'
	);
	const paused = child(scene, 'paused');
	const camera = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.camera');
	const position = child(camera, 'position');
	const output = viewer('channel', { kind: 'Channel', reference });
	const editor = viewer('independent 3D view', {
		kind: 'BrowserParticleView',
		reference,
		view: randomUUID()
	});
	const mapped = viewer('mapped Screen', { kind: 'Screen', screen: screen.id });
	const colored = ({ mint, coral }) => mint > 20 && coral > 20;

	const [initial, editorInitial, screenInitial] = await Promise.all([
		output(colored),
		editor(colored),
		mapped(colored)
	]);
	assert.deepEqual(editorInitial.extent, { width: 800, height: 450 });
	assert.notEqual(editorInitial.hash, initial.hash);
	await output((frame) => colored(frame) && frame.hash !== initial.hash);

	await set(paused, { Bool: true });
	const still =
		(previous) =>
		({ hash }) =>
			hash === previous.hash;
	async function settle(pull) {
		let previous;
		let repeats = 0;
		for (let attempt = 0; attempt < 20; attempt++) {
			// Stable JPEGs normally return 204. Explicitly sample them across multiple ticks.
			await delay(160);
			const next = await pull(colored, true);
			repeats = previous && still(previous)(next) ? repeats + 1 : 0;
			if (repeats === 3) return next;
			previous = next;
		}
		assert.fail('paused viewport still advances across delivered frames');
	}
	const [frozen, frozenEditor] = await Promise.all([
		settle(output),
		settle(editor),
		settle(mapped)
	]);
	const vector = position.data.param.value.Vec3;
	await set(position, { Vec3: [vector[0] + 100, vector[1], vector[2]] });
	const empty = ({ mint, coral }) => mint + coral === 0;
	await Promise.all([output(empty), mapped(empty)]);
	await editor(still(frozenEditor), true);
	await set(position, { Vec3: vector });
	await Promise.all([output(still(frozen)), mapped(colored)]);
	await editor(still(frozenEditor), true);

	// A paused reset prewarms through the last valid spawn program. Use a distinct tint as
	// rendered evidence that the bundled GLSL path runs, rather than only compiling its source.
	const spawn = nodes.find(
		(node) =>
			node.node_type === 'mapgyver.particle.behavior_definition' &&
			child(node, 'hook').data.param.value.Enum === 'Spawn'
	);
	const source = child(spawn, 'source');
	const reset = () => set(child(scene, 'reset'), { Trigger: [] });
	await set(source, {
		Str: source.data.param.value.Str.replace(
			'p.position.xy +=',
			'p.tint = vec4(0.35, 0.01, 1.0, 1.0);\n    p.position.xy +='
		)
	});
	const usesEditedProgram = ({ violet, mint }) => violet > 50 && mint < 10;
	let edited;
	for (let attempt = 0; attempt < 20 && !edited; attempt++) {
		await reset();
		await delay(200);
		const frame = await output(undefined, true);
		if (usesEditedProgram(frame)) edited = frame;
	}
	assert(edited, 'the edited GLSL spawn shader must change the rendered particles');
	await set(source, { Str: 'void spawn(' });
	// Move the edit through the normal bounded compile lane before resetting the pool again.
	const emitter = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.emitter');
	const origin = child(emitter, 'position');
	const [x, y, z] = origin.data.param.value.Vec3;
	await set(origin, { Vec3: [x + 0.6, y, z] });
	await delay(700);
	await reset();
	await output((frame) => usesEditedProgram(frame) && frame.hash !== edited.hash);
	for (let frame = 0; frame < 3; frame++) {
		await delay(160);
		assert(usesEditedProgram(await output(undefined, true)));
	}

	const historical = path.resolve('apps/mapgyver/tests/fixtures/particle-phase3.mapgyver');
	assert.equal((await json('project-load', { path: historical })).path, historical);
	const [oldMedia] = (await inspect('media')).snapshot.media;
	const legacy = viewer('Phase 3 project', {
		kind: 'Channel',
		reference: oldMedia.channels[0].reference
	});
	const oldFrame = await legacy(({ lit }) => lit > 30);
	await legacy((frame) => frame.lit > 30 && frame.hash !== oldFrame.hash);
	console.log(
		JSON.stringify({
			host: desktop ? 'desktop' : 'headless',
			platform: process.platform,
			arch: process.arch,
			channel: { mint: initial.mint, coral: initial.coral, pixels: initial.pixels },
			editor: editorInitial.extent,
			screen: screenInitial.extent,
			advancing: true,
			pausedFanout: true,
			independentCameras: true,
			glslChangesPixels: true,
			retainsProgramAfterInvalidSource: true,
			historicalProjectRenders: true
		})
	);
} finally {
	await host.close();
}
