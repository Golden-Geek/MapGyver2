// Ordinary app authoring and rendered pixels. The encoded source already has all 48 shadow codes.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-render-quality-'));
const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg';
const extent = { width: 768, height: 432 };
const { width, height } = extent;
const referenceLevels = Array.from({ length: 48 }, (_, index) => index);
const pixels = Buffer.alloc(width * height * 3);
for (let x = 0; x < width; x++) {
	for (let y = 0; y < height; y++)
		pixels.fill(x >> 4, (y * width + x) * 3, (y * width + x) * 3 + 3);
}
const file = path.join(directory, 'shadow-ramp.png');
execFileSync(
	ffmpeg,
	[
		'-v',
		'error',
		'-f',
		'rawvideo',
		'-pix_fmt',
		'rgb24',
		'-s',
		`${width}x${height}`,
		'-i',
		'pipe:0',
		'-frames:v',
		'1',
		'-threads',
		'1',
		file
	],
	{ input: pixels }
);

process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token;
async function request(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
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
const edit = (payload, namespace = 'media') =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const sample = (raw) =>
	referenceLevels.map((_, index) => raw[((height >> 1) * width + index * 16 + 8) * 3]);
const maximumError = (levels) => Math.max(...levels.map((level, index) => Math.abs(level - index)));
const count = (levels) => new Set(levels).size;

async function frame(label, source, accepts) {
	const until = Date.now() + 10000;
	let levels;
	while (Date.now() < until) {
		const result = await request('browser-preview', {
			source: JSON.stringify(source),
			quality: 'high',
			refresh: true
		});
		if (result.status === 200) {
			const buffer = Buffer.from(await result.arrayBuffer());
			const raw = execFileSync(
				ffmpeg,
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
				{ input: buffer, timeout: 5000 }
			);
			assert.equal(raw.length, pixels.length);
			levels = sample(raw);
			if (accepts(levels)) {
				console.log(
					JSON.stringify({ label, levels: count(levels), maxCodeError: maximumError(levels) })
				);
				return;
			}
		}
		await delay(80);
	}
	assert.fail(`${label}: ${JSON.stringify(levels)}\n${host.log()}`);
}

try {
	token = (await post('session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Picture',
		label: 'Shadow steps'
	});
	await edit({ kind: 'ConfigurePictureFile', reference, file });
	const { screen, surface } = await edit(
		{ kind: 'CreateScreen', label: 'Shadow steps Screen' },
		'screens'
	);
	const { snapshot } = await edit({ kind: 'InspectSurface', reference: surface }, 'screens');
	await edit(
		{
			kind: 'ConfigureSurface',
			reference: surface,
			definition: {
				...snapshot.definition,
				source: reference,
				quad: {
					corners: [
						{ x: 0, y: 0.1 },
						{ x: 1, y: 0.1 },
						{ x: 1, y: 0.9 },
						{ x: 0, y: 0.9 }
					]
				}
			}
		},
		'screens'
	);
	const configureScreen = (anti_aliasing) =>
		edit(
			{
				kind: 'ConfigureScreen',
				screen,
				definition: {
					enabled: true,
					anti_aliasing,
					target: { kind: 'Rectangle', bounds: { left: 0, top: 0, extent } }
				}
			},
			'screens'
		);
	await configureScreen('Raw');
	const channelSource = { kind: 'Channel', reference };
	const screenSource = { kind: 'Screen', screen };
	const preservesShadows = (levels) => maximumError(levels) <= 2 && count(levels) >= 42;
	const bandsShadows = (levels) =>
		levels.at(-1) >= 35 && maximumError(levels) >= 5 && count(levels) < 20;
	await frame('High Media default', channelSource, preservesShadows);
	await frame('High Raw Screen default', screenSource, preservesShadows);
	await configureScreen('Smooth2x');
	await frame('High Smooth Screen resolve', screenSource, preservesShadows);

	const nodes = await graph();
	const settings = nodes.find(({ decl_id }) => decl_id === 'project_settings');
	const quality = nodes.find(
		({ node_id, decl_id }) =>
			settings.children.includes(node_id) && decl_id === 'mapgyver_render_quality'
	);
	assert(quality);
	assert.equal(quality.meta.can_be_disabled, false);
	assert.equal(quality.meta.enabled, true);
	const controls = nodes.filter(
		({ node_id, decl_id }) => quality.children.includes(node_id) && decl_id?.endsWith('_precision')
	);
	assert.equal(controls.length, 1, 'one shared precision control');
	const [precision] = controls;
	assert.equal(precision.meta.label, 'Color precision');
	await intent({
		kind: 'setParam',
		node: precision.node_id,
		value: { Enum: 'Economy (8-bit)' },
		behaviour: 'Append'
	});
	await frame('Economy Media applies live', channelSource, bandsShadows);
	await frame('Economy Screen applies live', screenSource, bandsShadows);
	const project = path.join(directory, 'render-quality.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	await intent({ kind: 'undo' });
	await frame('Media quality Undo restores shadow steps', channelSource, preservesShadows);
	await frame('Screen quality Undo restores shadow steps', screenSource, preservesShadows);
	assert((await post('project-new', {})).ok);
	const fresh = (await graph()).find(({ meta }) => meta.label === 'Color precision');
	assert.deepEqual(fresh.data.param.value, { Enum: 'High (16-bit float)' });
	assert.equal((await post('project-load', { path: project })).path, project);
	await frame('Saved Screen precision survives reload', screenSource, bandsShadows);
	await frame('Saved Media precision survives reload', channelSource, bandsShadows);
} catch (error) {
	await writeFile(path.join(directory, 'failure.log'), host.log());
	throw error;
} finally {
	await host.close();
}
