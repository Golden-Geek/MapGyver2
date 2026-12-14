// Run against a locked build with portable preview and a real wgpu adapter (software is allowed).
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtemp, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openLinuxParticleOutput } from '../native_output/particle-linux-output.mjs';
import { openMacParticleOutput } from '../native_output/particle-macos-output.mjs';
import { openInitialScreenDesktop, openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to a portable MapGyver build');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-portable-particle-'));
const desktop = process.argv.includes('--desktop');
const nativeMode = process.argv.find((arg) => arg.startsWith('--native-output='))?.split('=')[1];
assert(
	nativeMode === undefined || (desktop && ['x11', 'wayland', 'macos'].includes(nativeMode)),
	'Select --desktop with --native-output=x11, --native-output=wayland or --native-output=macos'
);
const checkoutExample = path.resolve('apps/mapgyver/examples/particle-spirals.mapgyver');
const project = path.resolve(process.env.MAPGYVER_PARTICLE_EXAMPLE ?? checkoutExample);
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
const exampleHash = hash(await readFile(project));
assert.equal(
	exampleHash,
	hash(await readFile(checkoutExample)),
	'The packaged example differs from its source'
);
const host = await (desktop ? openInitialScreenDesktop : openInitialScreenHeadless)(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: nativeMode ? '0' : '1' }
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
const graph = () => json('snapshot', { scope: 'wholeGraph' });

function examine(image) {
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
		{ input: image, maxBuffer: 8 * 1024 * 1024, timeout: 5000 }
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
		hash: hash(result.stdout),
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

async function until(label, sample, accepts, timeout = 12000) {
	const deadline = Date.now() + timeout;
	let result;
	do {
		result = await sample();
		if (result && accepts(result)) return result;
		await delay(80);
	} while (Date.now() < deadline);
	assert.fail(`${label}: no matching output (${JSON.stringify(result)})\n${host.log()}`);
}

try {
	token = (await json('session', {})).token;
	assert.equal((await json('project-load', { path: project })).path, project);
	const [media] = (await inspect('media')).snapshot.media;
	const reference = media.channels[0].reference;
	const [screen] = (await inspect('screens')).snapshot.screens;
	assert.deepEqual(screen.surfaces[0].definition.source, reference);
	const native =
		nativeMode === 'macos'
			? await openMacParticleOutput({ pid: host.app.pid, directory })
			: nativeMode
				? await openLinuxParticleOutput({
						mode: nativeMode,
						pid: host.app.pid,
						screen: screen.id,
						snapshot: graph
					})
				: null;
	const configure = (screen, enabled) =>
		edit('screens', {
			kind: 'ConfigureScreen',
			screen: screen.id,
			definition: {
				...screen.definition,
				enabled,
				target: native?.target ?? screen.definition.target
			}
		});
	await configure(screen, true);
	const nativeView =
		native &&
		((accept) =>
			until(
				'native Screen pixels',
				async () => {
					const capture = await native.read();
					if (!capture) return null;
					const { image, extent } = capture;
					const frame = examine(image);
					assert.equal(frame.pixels, extent.width * extent.height);
					return { ...frame, extent };
				},
				accept
			));
	const { nodes } = await graph();
	const child = (owner, key) => particleChild(nodes, owner, key);
	const scene = child(
		nodes.find(({ uuid }) => uuid === media.id),
		'particle_scene'
	);
	const paused = child(child(scene, 'particles'), 'paused');
	const camera = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.camera');
	const position = child(camera, 'position');
	const targetPosition = child(camera, 'target_position');
	const output = viewer('channel', { kind: 'Channel', reference });
	const editor = viewer('independent 3D view', {
		kind: 'BrowserParticleView',
		reference,
		view: randomUUID()
	});
	const mapped = viewer('mapped Screen', { kind: 'Screen', screen: screen.id });
	const colored = ({ mint, coral }) => mint > 20 && coral > 20;

	// Physical output starts on its own and then shares the same project with all three views.
	const nativeFirst = nativeView && (await nativeView(colored));
	if (nativeFirst) await nativeView((frame) => colored(frame) && frame.hash !== nativeFirst.hash);
	const [initial, editorInitial, screenInitial] = await Promise.all([
		output(colored),
		editor(colored),
		mapped(colored)
	]);
	assert.deepEqual(editorInitial.extent, { width: 1280, height: 720 });
	assert.notEqual(editorInitial.hash, initial.hash);
	await output((frame) => colored(frame) && frame.hash !== initial.hash);
	if (nativeFirst) await nativeView((frame) => colored(frame) && frame.hash !== nativeFirst.hash);

	await set(paused, { Bool: true });
	const still =
		(previous) =>
		({ hash }) =>
			hash === previous.hash;
	async function settle(pull, accepts = colored) {
		let previous;
		let repeats = 0;
		for (let attempt = 0; attempt < 20; attempt++) {
			// Stable JPEGs normally return 204. Explicitly sample them across multiple ticks.
			await delay(160);
			const next = await pull(accepts, true);
			repeats = previous && still(previous)(next) ? repeats + 1 : 0;
			if (repeats === 3) return next;
			previous = next;
		}
		assert.fail('paused viewport still advances across delivered frames');
	}
	const [frozen, frozenEditor, , frozenNative] = await Promise.all([
		settle(output),
		settle(editor),
		settle(mapped),
		nativeView && settle(nativeView)
	]);
	const vector = position.data.param.value.Vec3;
	const target = targetPosition.data.param.value.Vec3;
	// Translate the full camera rig. Moving only the eye still points it at the particles.
	await set(position, { Vec3: [vector[0] + 100, vector[1], vector[2]] });
	await set(targetPosition, { Vec3: [target[0] + 100, target[1], target[2]] });
	const empty = ({ mint, coral }) => mint + coral === 0;
	await Promise.all([output(empty), mapped(empty)]);
	if (frozenNative) await nativeView((frame) => empty(frame) && frame.lit === 0);
	await editor(still(frozenEditor), true);
	await set(position, { Vec3: vector });
	await set(targetPosition, { Vec3: target });
	await Promise.all([output(still(frozen)), mapped(colored)]);
	if (frozenNative) await nativeView(still(frozenNative));
	await editor(still(frozenEditor), true);

	// New births show when the edited spawn program is running. Keep the simulation
	// advancing while the compile worker and renderer finish installing it.
	const spawn = nodes.find(
		(node) =>
			node.node_type === 'mapgyver.particle.behavior_definition' &&
			child(node, 'hook').data.param.value.Enum === 'Spawn'
	);
	const source = child(spawn, 'source');
	const reset = () => set(child(child(scene, 'particles'), 'reset'), { Trigger: [] });
	const originalSource = source.data.param.value.Str;
	assert(originalSource.includes('p.position.xy +='), 'The example spawn hook has changed');
	await set(source, {
		Str: originalSource.replace(
			'p.position.xy +=',
			'p.tint = vec4(0.35, 0.01, 1.0, 1.0);\n    p.position.xy +='
		)
	});
	const usesEditedProgram = ({ violet, mint }) => violet > 50 && mint < 10;
	await set(paused, { Bool: false });
	await until('edited GLSL spawn shader pixels', output, usesEditedProgram, 45000);
	if (nativeView) await nativeView(usesEditedProgram);
	await set(paused, { Bool: true });
	const [edited, editedNative] = await Promise.all([
		settle(output, usesEditedProgram),
		nativeView && settle(nativeView, usesEditedProgram)
	]);
	await set(source, { Str: 'void spawn(' });
	// Move the edit through the normal bounded compile lane before resetting the pool again.
	const emitter = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.emitter');
	const origin = child(emitter, 'position');
	const [x, y, z] = origin.data.param.value.Vec3;
	await set(origin, { Vec3: [x + 0.6, y, z] });
	await delay(700);
	await reset();
	await output((frame) => usesEditedProgram(frame) && frame.hash !== edited.hash);
	if (editedNative)
		await nativeView((frame) => usesEditedProgram(frame) && frame.hash !== editedNative.hash);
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
	if (nativeView) {
		const [legacyScreen] = (await inspect('screens')).snapshot.screens;
		assert.deepEqual(legacyScreen.surfaces[0].definition.source, oldMedia.channels[0].reference);
		await configure(legacyScreen, true);
		const particles = ({ lit, pixels, violet }) => lit > 30 && lit < pixels / 4 && violet < 10;
		const oldWindow = await nativeView(particles);
		await nativeView((frame) => particles(frame) && frame.hash !== oldWindow.hash);
		await configure(legacyScreen, false);
		if (native.retired) await until('native Screen retirement', native.retired, Boolean);
	}
	assert.equal(
		hash(await readFile(project)),
		exampleHash,
		'The fixture changed the bundled project'
	);
	console.log(
		JSON.stringify({
			host: desktop ? 'desktop' : 'headless',
			platform: process.platform,
			arch: process.arch,
			channel: { mint: initial.mint, coral: initial.coral, pixels: initial.pixels },
			editor: editorInitial.extent,
			screen: screenInitial.extent,
			nativeOutput: nativeFirst && {
				backend: nativeMode,
				extent: nativeFirst.extent,
				mint: nativeFirst.mint,
				coral: nativeFirst.coral
			},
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
