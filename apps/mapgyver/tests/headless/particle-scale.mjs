// Startup automation and rendered witnesses for five million slots and full-sphere births.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { isEditorDraw } from '../browser/particle-qualification-analysis.mjs';
import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const maximum = 5_000_000;
const poolCount = 5;
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-particle-scale-'));
const saved = path.join(directory, 'omni-scale.mapgyver');
const traces = path.join(directory, 'traces');
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the build under test');
const portableView = process.argv.includes('--portable-view');
const nativeView = process.argv.includes('--native-view');
const pixels = process.argv.includes('--pixels') || portableView || nativeView;
const host = nativeView
	? await (
			await import('../browser/native-editor.mjs')
		).openNativeEditor({
			appDataDirectory: path.join(directory, 'profile'),
			environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces }
		})
	: await openInitialScreenHeadless(directory, {
			environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
		});
let token;

async function request(route, body) {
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
const json = async (route, body) => (await request(route, body)).json();
async function intent(payload) {
	const ack = await json('intent', payload);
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
const graph = async () => (await json('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (nodes, owner, key) => {
	const leaf = particleChild(nodes, owner, key);
	assert(leaf, `missing ${key}`);
	return leaf;
};
const find = (nodes, type) =>
	nodes.find(({ node_type }) => node_type === `mapgyver.particle.${type}`);
const write = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const create = async (scene, type, label) =>
	(
		await intent({
			kind: 'createUserItem',
			parent: scene.node_id,
			node_type: `mapgyver.particle.${type}`,
			label
		})
	).created_node;

const width = 640;
const height = 360;
function decode(jpeg) {
	const result = spawnSync(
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
	assert.ifError(result.error);
	assert.equal(result.status, 0, String(result.stderr));
	assert.equal(result.stdout.length, width * height * 3);
	return result.stdout;
}

async function witness(label, source, measure, accept, reset = async () => {}) {
	const deadline = Date.now() + 15000;
	let result;
	let after = null;
	let nextReset = 0;
	while (Date.now() < deadline) {
		if (Date.now() >= nextReset) {
			await reset();
			nextReset = Date.now() + 1200;
		}
		const response = await request('browser-preview', {
			source: JSON.stringify(source),
			quality: 'high',
			after
		});
		if (response.status === 200) {
			after = response.headers.get('etag');
			result = measure(decode(Buffer.from(await response.arrayBuffer())));
			if (accept(result)) return result;
		}
		await delay(80);
	}
	assert.fail(`${label}: no matching pixels (${JSON.stringify(result)})\n${host.log?.() ?? ''}`);
}

function hemispheres(rgb) {
	const red = [0, 0, 0, 0];
	const green = [0, 0, 0, 0];
	for (let i = 0; i < rgb.length; i += 3) {
		const pixel = i / 3;
		const x = (pixel % width) - width / 2;
		const y = Math.floor(pixel / width) - height / 2;
		if (Math.abs(x) < 20 || Math.abs(y) < 20) continue;
		const quadrant = 2 * Number(y > 0) + Number(x > 0);
		if (rgb[i] > 85 && rgb[i] > rgb[i + 1] + 35) red[quadrant]++;
		if (rgb[i + 1] > 85 && rgb[i + 1] > rgb[i] + 35) green[quadrant]++;
	}
	return [red, green];
}

function markers(rgb) {
	const columns = [];
	for (let x = 0; x < width; x++) {
		for (let y = 0; y < height; y++) {
			const i = 3 * (y * width + x);
			if (rgb[i] > 140 && rgb[i + 1] > 140 && rgb[i + 2] > 140) {
				if (columns.length === 0 || x - columns.at(-1).end > 3) columns.push({ start: x, end: x });
				else columns.at(-1).end = x;
				break;
			}
		}
	}
	return columns;
}

function gridRows(rgb) {
	return markers(rgb).map(({ start, end }) => {
		let last = -4;
		let rows = 0;
		for (let y = 0; y < height; y++) {
			for (let x = start; x <= end; x++) {
				const i = 3 * (y * width + x);
				if (rgb[i] <= 140 || rgb[i + 1] <= 140 || rgb[i + 2] <= 140) continue;
				if (y - last > 3) rows++;
				last = y;
				break;
			}
		}
		return rows;
	});
}

try {
	token = (await json('session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Omni'
	});
	const source = { kind: 'Channel', reference };
	let nodes = await graph();
	const scene = find(nodes, 'scene');
	const emitter = find(nodes, 'emitter');
	const leaf = (owner, key) => child(nodes, owner, key);
	const particles = leaf(scene, 'particles');
	const set = (owner, key, value) => write(leaf(owner, key), value);
	const refresh = async () => {
		nodes = await graph();
	};
	const read = (owner, key) => leaf(owner, key).data.param.value;
	await set(particles, 'paused', { Bool: true });
	await set(emitter, 'shape', { Enum: 'Omni' });
	await set(particles, 'capacity', { Int: maximum + 1 });
	await set(emitter, 'rate', { Float: maximum });
	await create(scene, 'emitter_group', 'Omni Group');
	await refresh();
	const template = leaf(find(nodes, 'emitter_group'), 'template');
	await set(template, 'shape', { Enum: 'Omni' });
	await set(template, 'active', { Bool: false });
	await refresh();
	assert.deepEqual(read(particles, 'capacity'), { Int: maximum });
	assert.deepEqual(read(emitter, 'rate'), { Float: maximum });
	assert.deepEqual(read(emitter, 'shape'), { Enum: 'Omni' });
	assert.deepEqual(read(template, 'shape'), { Enum: 'Omni' });
	assert.equal((await json('project-save', { path: saved })).ok, true);
	assert.equal(path.resolve((await json('project-load', { path: saved })).path), saved);
	await refresh();
	const owner = find(nodes, 'scene');
	const primary = leaf(owner, 'emitter');
	const loadedParticles = leaf(owner, 'particles');
	assert.deepEqual(read(loadedParticles, 'capacity'), { Int: maximum });
	assert.deepEqual(read(primary, 'shape'), { Enum: 'Omni' });
	assert.deepEqual(read(primary, 'rate'), { Float: maximum });
	assert.deepEqual(read(leaf(find(nodes, 'emitter_group'), 'template'), 'shape'), { Enum: 'Omni' });
	const result = { maximum, omniRoundTrip: true };

	if (pixels) {
		const reset = () => set(loadedParticles, 'reset', { Trigger: [] });
		const outputCamera = leaf(owner, 'camera');
		await set(loadedParticles, 'capacity', { Int: 16_384 });
		await set(loadedParticles, 'point_size', { Float: 5 });
		await set(loadedParticles, 'fade', { Float: 0 });
		await set(primary, 'position', { Vec3: [0, 0, 0] });
		await set(primary, 'lifetime', { Float: 1 });
		await set(primary, 'speed', { Float: 2 });
		await set(outputCamera, 'position', { Vec3: [0, 0, -6] });
		await set(outputCamera, 'lens_type', { Enum: 'Orthographic' });
		await create(owner, 'behavior_definition', 'GPU Probe');
		await refresh();
		const definition = find(nodes, 'behavior_definition');
		await set(definition, 'hook', { Enum: 'Spawn' });
		await set(definition, 'source', {
			Str: `void spawn(inout Particle p, Context ctx, Parameters inputs) {
    p.tint = p.velocity.z < 0.0 ? vec4(1, 0, 0, 1) : vec4(0, 1, 0, 1);
}`
		});
		await edit({ kind: 'InstantiateParticleBehavior', definition: definition.uuid });
		const coversSphere = (rows) => rows.flat().every((count) => count > 80);
		result.omniHemispherePixels = await witness(
			'Omni XYZ coverage',
			source,
			hemispheres,
			coversSphere,
			reset
		);
		await set(loadedParticles, 'point_size', { Float: 1 });
		await set(loadedParticles, 'capacity', { Int: maximum });
		result.fullPoolHemispherePixels = await witness(
			'5 million particles drawn',
			source,
			hemispheres,
			(rows) =>
				coversSphere(rows) && JSON.stringify(rows) !== JSON.stringify(result.omniHemispherePixels),
			reset
		);

		// The last row has one live particle from each pool. Only those indices
		// should be visible in the output and the independent editor view.
		await set(definition, 'source', {
			Str: `void spawn(inout Particle p, Context ctx, Parameters inputs) {
    if (ctx.index >= ${maximum - poolCount}u) {
        float x = float(ctx.index - ${maximum - poolCount}u) - 2.0;
        p.position = vec3(x * 0.46, 0, 0);
    } else {
        p.position = vec3(40, 0, 0);
    }
    p.tint = vec4(1);
    p.velocity = vec3(0);
}`
		});
		// Keep the full cloud small until the asynchronous program hides all but five slots.
		await set(loadedParticles, 'point_size', { Float: 9 });
		await set(loadedParticles, 'appearance', { Enum: 'Square' });
		result.channelPoolMarkers = await witness(
			'5 million slot indices',
			source,
			markers,
			(m) => m.length === poolCount,
			reset
		);
		// Give each isolated marker a fully covered center after editor downsampling and JPEG.
		await set(loadedParticles, 'point_size', { Float: 18 });
		if (portableView) {
			const view = { kind: 'BrowserParticleView', reference, view: randomUUID() };
			result.editorPoolMarkers = await witness(
				'5 million slot editor view',
				view,
				markers,
				(m) => m.length === poolCount
			);
		}
		if (nativeView) {
			const { page } = host;
			await page
				.getByRole('tab')
				.filter({ hasText: /^Medias$/ })
				.click({ timeout: 10000 });
			const manager = page.getByRole('region', { name: 'Medias', exact: true });
			await manager.getByRole('button', { name: 'Omni', exact: true }).click();
			await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
			const panel = page.locator('[data-panel-id="particle-editor"]');
			const native = panel.getByLabel('Live particle simulation');
			await native.and(page.locator('[data-preview-installed="true"]')).waitFor({ timeout: 15000 });
			await panel.locator(`[data-tree-node-id="${primary.node_id}"] .outliner-item-label`).click();
			await panel.locator('[data-particle-handle="translation-X"]').waitFor({ timeout: 8000 });
			assert.equal(await panel.locator('[data-particle-handle^="rotation-"]').count(), 0);

			// All five pools must feed the same editor attachment in one token.
			const { traceRows } = await import('../browser/native-particle-lifecycle.mjs');
			const expire = Date.now() + 12000;
			do {
				const logs = await traceRows(traces);
				result.nativeEditorPools = Math.max(
					0,
					...logs.flatMap((rows) =>
						[
							...Map.groupBy(
								rows.flatMap(({ event }) => event?.Procedure ?? []),
								({ token }) => JSON.stringify(token)
							).values()
						].map((passes) => {
							const simulation = passes.filter((p) => p.view_target === undefined);
							if (
								simulation.length !== poolCount ||
								simulation.some((p) => p.vertices_per_instance !== 0)
							)
								return 0;
							const owners = new Set(simulation.map((p) => p.storage));
							const views = Map.groupBy(
								passes.filter(
									(p) =>
										isEditorDraw(p) &&
										p.vertices_per_instance === 4 &&
										p.elements === maximum / poolCount + 9 &&
										!p.reset &&
										p.step_ns === 0 &&
										owners.has(p.storage)
								),
								(p) => p.view_target
							);
							return Math.max(
								0,
								...[...views.values()].map((view) => new Set(view.map((p) => p.storage)).size)
							);
						})
					)
				);
				if (result.nativeEditorPools === poolCount) break;
				await delay(80);
			} while (Date.now() < expire);
			assert.equal(result.nativeEditorPools, poolCount);
		}
		// Start empty and fill by advancing the simulation, independent of Reset prewarming.
		await set(primary, 'rate', { Float: 0 });
		await set(primary, 'lifetime', { Float: 4 });
		await reset();
		await witness('empty pool reset', source, markers, (m) => m.length === 0);
		await set(primary, 'rate', { Float: maximum });
		await set(loadedParticles, 'paused', { Bool: false });
		result.runtimeBirthMarkers = await witness(
			'live births reach the end of all five pools',
			source,
			markers,
			(m) => m.length === poolCount
		);

		// 9 control entries + 120 particles span a partial group, a full group and
		// one lane in a third group. Make every slot independently visible.
		await set(loadedParticles, 'paused', { Bool: true });
		await set(primary, 'rate', { Float: 0 });
		await set(loadedParticles, 'capacity', { Int: 120 });
		await set(loadedParticles, 'point_size', { Float: 24 });
		await set(definition, 'source', {
			Str: `void spawn(inout Particle p, Context ctx, Parameters inputs) {
    p.position = vec3(float(ctx.index % 15u) - 7.0, float(ctx.index / 15u) - 3.5, 0) * 0.32;
    p.velocity = vec3(0);
    p.tint = vec4(1);
}`
		});
		// The prior spawn shader hides every index below 4,999,995. An empty
		// preview alone cannot show whether the asynchronous edit has landed.
		const fullGrid = (columns) => columns.length === 15 && columns.every((rows) => rows === 8);
		await set(primary, 'rate', { Float: 300 });
		await witness('grid shader installed while paused', source, gridRows, fullGrid, reset);
		await set(primary, 'rate', { Float: 0 });
		await reset();
		await witness('empty birth grid', source, markers, (m) => m.length === 0);
		await set(primary, 'rate', { Float: 300 });
		await set(loadedParticles, 'paused', { Bool: false });
		result.birthGrid = await witness(
			'all 120 live slots across workgroup boundaries',
			source,
			gridRows,
			fullGrid
		);
	}
	console.log(JSON.stringify(result));
} finally {
	await host.close();
}
