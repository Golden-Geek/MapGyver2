// Exercise the built-in FX through ordinary native startup and video preview.
import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const development = process.argv.includes('--dev');
let vite;
const native = await openNativeEditor({
	development,
	prepareFrontend: development
		? async (port, directory) => {
				const { createServer } = await import('vite');
				vite = await createServer({
					root: path.resolve('apps/mapgyver/ui'),
					cacheDir: path.join(directory, 'vite-cache'),
					define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
					server: { host: '127.0.0.1', port: 0 }
				});
				await vite.listen();
				return vite.resolvedUrls.local[0];
			}
		: undefined
}).catch(async (error) => {
	await vite?.close();
	throw error;
});

const fixture = `/*{"ISFVSN":"2","INPUTS":[{"NAME":"scene","TYPE":"long","MIN":0,"MAX":4}]}*/
void main() {
    float frame = floor(float(FRAMEINDEX) / 2.0);
    vec2 p = isf_FragNormCoord * vec2(96.0, 64.0);
    if (scene == 1) p.x -= 0.70 * frame;
    if (scene == 2) p.x += 0.70 * frame;
    float pattern = 0.25 + 0.08 * sin(dot(p, vec2(0.61, 0.22)))
                         + 0.06 * cos(dot(p, vec2(-0.31, 0.69)))
                         + 0.05 * sin(dot(p, vec2(0.25, 0.56)))
                         + 0.04 * cos(dot(p, vec2(0.48, -0.39)));
    if (scene == 0) {
        float noise = fract(sin(dot(floor(gl_FragCoord.xy), vec2(13.13, 71.71)) + 12.30 * frame) * 43758.5);
        pattern = 0.36 * pattern + 0.016 * (noise - 0.5);
    }
    if (scene == 3 && mod(frame, 2.0) > 0.5) pattern *= 1.65;
    if (scene == 4) pattern = 0.25;
    gl_FragColor = vec4(vec3(pattern), 1.0);
}`;

let token;
async function request(route, body) {
	const response = await fetch(native.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route}: ${response.status} ${!response.ok ? await response.text() : ''}`);
	return response;
}
const post = async (route, body) => (await request(route, body)).json();
async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const edit = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const set = (node, value) => intent({ kind: 'setParam', node, value, behaviour: 'Append' });

async function observe(reference, phase, accepts, consecutive = 3) {
	const deadline = Date.now() + 18000;
	const recent = [];
	let matched = 0;
	while (Date.now() < deadline) {
		const frame = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: true
		});
		if (frame.status === 200) {
			const sample = await native.page
				.evaluate(
					async (data) => {
						const bitmap = await createImageBitmap(
							new Blob([new Uint8Array(data)], { type: 'image/jpeg' })
						);
						const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
						const context = canvas.getContext('2d');
						context.drawImage(bitmap, 0, 0);
						bitmap.close();
						const { data: pixels } = context.getImageData(0, 0, canvas.width, canvas.height);
						let right = 0;
						let left = 0;
						let peak = 0;
						let total = 0;
						for (let y = 2; y < 10; ++y) {
							for (let x = 2; x < 14; ++x) {
								const ix = Math.floor((x / 16) * canvas.width);
								const iy = Math.floor((y / 12) * canvas.height);
								const at = (iy * canvas.width + ix) * 4;
								const [r, g, b] = pixels.subarray(at, at + 3);
								const brightness = Math.max(r, g, b);
								if (r > 30 && r > Math.max(g, b) + 18) ++right;
								if (Math.min(g, b) > 30 && Math.min(g, b) > r + 18) ++left;
								peak = Math.max(peak, brightness);
								total += brightness;
							}
						}
						return { right, left, peak, mean: total / 96 };
					},
					Array.from(new Uint8Array(await frame.arrayBuffer()))
				)
				.catch((error) => {
					// Vite can reload the workbench once while optimizing dependencies.
					if (development && String(error).includes('Execution context was destroyed')) return null;
					throw error;
				});
			if (sample) {
				recent.push(sample);
				if (recent.length > 8) recent.shift();
				matched = accepts(sample) ? matched + 1 : 0;
				if (matched === consecutive) return { phase, ...sample };
			}
		}
		await delay(55);
	}
	assert.fail(`${phase}: ${JSON.stringify(recent)}\n${native.log()}`);
}

try {
	token = (await post('session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Flow fixture'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 384, height: 216 } }
	});
	await edit({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Shader', format: 'ISF', input: { kind: 'Embedded', code: fixture } }
	});
	let scene;
	for (let attempt = 0; attempt < 80 && !scene; ++attempt) {
		const { rows } = await edit({ kind: 'InspectShaderUniforms', reference });
		scene = rows.find(({ name }) => name === 'scene')?.parameter;
		if (!scene) await delay(100);
	}
	assert(scene, `source shader failed to prepare: ${native.log()}`);

	let nodes = await graph();
	const owner = nodes.find(({ uuid }) => uuid === reference.media);
	const manager = nodes.find(
		({ node_id, decl_id }) => owner.children.includes(node_id) && decl_id === 'fx'
	);
	const { created_node } = await intent({
		kind: 'createUserItem',
		parent: manager.node_id,
		node_type: 'mapgyver.media.fx.optical_flow'
	});
	nodes = await graph();
	const effect = nodes.find(({ uuid }) => uuid === created_node.uuid);
	const control = (key) =>
		nodes.find(({ node_id, decl_id }) => effect.children.includes(node_id) && decl_id === key);
	for (const [key, value] of [
		['threshold', 0.021],
		['blur', 1.25],
		['strength', 1.35]
	]) {
		assert.equal(control(key).data.param.value.Float, value);
	}

	const observations = [];
	const dark = ({ peak, mean }) => peak < 25 && mean < 5;
	const rightward = ({ right, left }) => right >= 18 && left <= 5;
	const leftward = ({ right, left }) => left >= 18 && right <= 5;
	const check = async (phase, accepts, consecutive) =>
		observations.push(await observe(reference, phase, accepts, consecutive));
	await set(scene, { Int: 1 });
	await check('Coherent rightward motion across repeated source frames', rightward);
	await set(control('threshold').node_id, { Float: 0.12 });
	await check('Threshold rejects weaker motion', dark);
	await set(control('threshold').node_id, { Float: 0.021 });
	await check('Default threshold restores motion', rightward);
	await set(control('blur').node_id, { Float: 0 });
	await check('Coherent motion remains visible with Blur at zero', rightward);
	await set(control('blur').node_id, { Float: 3 });
	await set(scene, { Int: 2 });
	await check('Coherent leftward motion after a change of direction', leftward);
	await set(scene, { Int: 3 });
	await check('Exposure changes settle without false motion', dark, 6);
	await set(scene, { Int: 0 });
	await check('Stationary low-light texture with per-frame noise stays dark', dark, 6);
	await set(scene, { Int: 1 });
	await check('Motion recovers after a stationary input', rightward);
	await set(control('strength').node_id, { Float: 0 });
	await check('Zero Motion Force clears the map', dark);
	await set(control('mode').node_id, { Enum: 'Warp' });
	await set(scene, { Int: 4 });
	await check(
		'Warp preserves the source with zero Motion Force',
		({ mean }) => mean >= 134 && mean <= 140
	);
	await set(control('threshold').node_id, { Float: 0.04 });
	const project = path.join(native.directory, 'Optical Flow.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	assert.equal((await post('project-load', { path: project })).path, project);
	const reloaded = await graph();
	const savedEffect = reloaded.find(({ uuid }) => uuid === effect.uuid);
	const savedValue = (key) =>
		reloaded.find(
			({ node_id, decl_id }) => savedEffect.children.includes(node_id) && decl_id === key
		).data.param.value;
	assert.deepEqual(savedValue('mode'), { Enum: 'Warp' });
	assert.deepEqual(savedValue('threshold'), { Float: 0.04 });
	assert.deepEqual(savedValue('blur'), { Float: 3 });
	assert.deepEqual(savedValue('strength'), { Float: 0 });
	console.log(JSON.stringify({ observations }));
} finally {
	await vite?.close();
	await native.close();
}
