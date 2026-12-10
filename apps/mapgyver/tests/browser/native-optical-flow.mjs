// Run from the repository root with the Windows MapGyver and native_qualification binaries built.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';

const root = path.resolve(process.argv[2] ?? 'target/mapgyver-native-optical-flow');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
const native = await openNativeEditor();
const shader = fileURLToPath(new URL('../../examples/Optical-Flow.isf', import.meta.url));
const probe = path.resolve('target/debug/native_qualification.exe');
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(body) {
	const result = await post('/api/ui/intent', body);
	assert(result.success, JSON.stringify(result));
	return result.result?.value;
}

const operation = (namespace, payload) =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
const media = (payload) => operation('media', payload);
const screens = (payload) => operation('screens', payload);
const run = (command, args) =>
	JSON.parse(execFileSync(command, args, { encoding: 'utf8', windowsHide: true, timeout: 15000 }));

async function newShader(label) {
	const { reference } = await media({ kind: 'CreateMedia', media_kind: 'Shader', label });
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 384, height: 256 } }
	});
	return reference;
}

function fixture(x, contrast = 1, exposure = false) {
	return `/*{"ISFVSN":"2"}*/
void main() {
    vec2 p = isf_FragNormCoord * vec2(96.0, 64.0) - float(FRAMEINDEX) * vec2(${x.toFixed(3)}, 0.0);
    float pattern = 0.12 * sin(dot(p, vec2(0.31, 0.08)))
                  + 0.09 * cos(dot(p, vec2(-0.15, 0.37)))
                  + 0.08 * sin(dot(p, vec2(0.11, 0.26)))
                  + 0.07 * cos(dot(p, vec2(0.28, -0.21)));
    float luma = 0.50 + pattern * ${contrast.toFixed(3)};
    ${exposure ? 'luma = (mod(float(FRAMEINDEX), 2.0) == 0.0) ? luma * 0.72 : luma * 1.05 + 0.04;' : ''}
    gl_FragColor = vec4(vec3(luma), 1.0);
}`;
}

try {
	token = (await post('/api/ui/session', {})).token;
	const source = await newShader('Controlled motion');
	const reference = await newShader('Optical flow');
	const setSource = (x, contrast, exposure) =>
		media({
			kind: 'ConfigureChannel',
			reference: source,
			source: {
				kind: 'Shader',
				format: 'ISF',
				input: { kind: 'Embedded', code: fixture(x, contrast, exposure) }
			}
		});
	const useFlow = (texture) =>
		media({
			kind: 'ConfigureChannel',
			reference,
			source: {
				kind: 'Shader',
				format: 'ISF',
				input: { kind: 'File', file: { kind: 'absolute', path: shader } },
				textures: [texture, null, null, null]
			}
		});
	await setSource(0);
	await useFlow(null);
	const inspect = () => media({ kind: 'InspectShaderUniforms', reference });
	let uniforms;
	for (let i = 0; i < 80; ++i) {
		uniforms = await inspect();
		if (uniforms.revision && uniforms.rows.length === 2) break;
		await delay(100);
	}
	assert(uniforms.revision, `file did not prepare: ${native.log()}`);
	assert.deepEqual(
		uniforms.rows.map(({ name, label }) => [name, label]),
		[
			['sensitivity', 'Sensitivity'],
			['quality', 'Quality']
		]
	);
	const ids = Object.fromEntries(
		(await inspect()).rows.map(({ name, parameter }) => [name, parameter])
	);
	const snapshot = () => post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const nodes = (await snapshot()).nodes;
	const authored = (name) => nodes.find(({ node_id }) => node_id === ids[name]).data.param;
	assert(Math.abs(authored('sensitivity').value.Float - 0.55) < 0.000001);
	assert.equal(authored('quality').value.Int, 2);
	for (const [name, min, max] of [
		['sensitivity', 0, 1],
		['quality', 1, 3]
	]) {
		assert.deepEqual(authored(name).constraints.range, { kind: 'uniform', min, max });
	}
	const setParam = (name, value) =>
		intent({ kind: 'setParam', node: ids[name], value, behaviour: 'Append' });

	const { screen, surface } = await screens({ kind: 'CreateScreen', label: 'Flow readback' });
	const sender = `MapGyverOpticalFlow-${randomUUID()}`;
	await screens({
		kind: 'ConfigureSurface',
		reference: surface,
		definition: {
			source: reference,
			crop: { x: 0, y: 0, width: 1, height: 1 },
			quad: {
				corners: [
					{ x: 0, y: 0 },
					{ x: 1, y: 0 },
					{ x: 1, y: 1 },
					{ x: 0, y: 1 }
				]
			},
			opacity: 1,
			enabled: true,
			calibration: 'Off'
		}
	});
	await screens({
		kind: 'ConfigureScreen',
		screen,
		definition: {
			enabled: true,
			target: { kind: 'Spout', sender, extent: { width: 96, height: 64 } }
		}
	});
	const adapter = await observeNativeAdapter(native.page, run(probe, ['--role', 'hardware']));
	const observations = {};
	async function capture(phase) {
		await delay(850);
		const folder = path.join(directory, phase);
		const result = run(probe, [
			'--role',
			'pixels',
			'--adapter',
			String(adapter.index),
			'--name',
			sender,
			'--directory',
			folder
		]);
		assert.deepEqual(result, { width: 96, height: 64, retired: true });
		const stats = run('python', [
			'-c',
			`
import json, sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGBA').crop((12, 8, 84, 56))
px = list(im.get_flattened_data() if hasattr(im, 'get_flattened_data') else im.getdata())
print(json.dumps(dict(mean=sum(max(r,g,b) for r,g,b,a in px)/len(px), lit=sum(max(r,g,b)>20 for r,g,b,a in px)/len(px),
    red=sum(r-max(g,b)>12 for r,g,b,a in px)/len(px), cyan=sum(min(g,b)-r>12 for r,g,b,a in px)/len(px),
    opaque=sum(a==255 for r,g,b,a in px)/len(px))))
`,
			path.join(folder, 'pixels.png')
		]);
		observations[phase] = stats;
		console.log(phase, stats);
		return stats;
	}

	let demo;
	const deadline = Date.now() + 15000;
	for (let i = 0; ; ++i) {
		demo = await capture(`unbound-demo-${i}`);
		if (demo.lit > 0.01 || Date.now() >= deadline) break;
	}
	await useFlow(source.channel);
	const staticInput = await capture('static');
	await setSource(0, 1, true);
	const exposureOnly = await capture('exposure-only');
	await setSource(0.95);
	const right = await capture('right');
	await setSource(-0.95);
	const left = await capture('left');
	await setSource(0.4, 0.65);
	await setParam('sensitivity', { Float: 0 });
	const lowSensitivity = await capture('low-sensitivity');
	await setParam('sensitivity', { Float: 1 });
	const highSensitivity = await capture('high-sensitivity');
	await setSource(5.5);
	await setParam('quality', { Int: 1 });
	const fast = await capture('fast-quality');
	await setParam('quality', { Int: 3 });
	const high = await capture('high-quality');
	const project = path.join(directory, 'Optical-Flow.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	assert.equal(path.resolve((await post('/api/ui/project-load', { path: project })).path), project);
	const reopened = (await snapshot()).nodes;
	for (const [name, value] of [
		['sensitivity', { Float: 1 }],
		['quality', { Int: 3 }]
	]) {
		const uuid = nodes.find(({ node_id }) => node_id === ids[name]).uuid;
		assert.deepEqual(reopened.find((node) => node.uuid === uuid)?.data.param.value, value);
	}
	await writeFile(
		path.join(directory, 'result.json'),
		JSON.stringify({ adapter, observations }, null, 2)
	);
	assert(demo.lit > 0.01, 'unbound demo should show movement');
	assert(
		staticInput.opaque === 1 &&
			exposureOnly.opaque === 1 &&
			staticInput.mean < 1 &&
			exposureOnly.mean < 1,
		'static and exposure-only frames should render opaque black'
	);
	assert(right.red > 0.45 && left.cyan > 0.45, 'opposite directions should show opposite hues');
	assert(
		highSensitivity.mean > lowSensitivity.mean + 10,
		'higher sensitivity should recover weak motion'
	);
	assert(
		high.red > fast.red + 0.1 && high.mean > fast.mean + 45,
		'higher quality should recover wider shifts'
	);
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
