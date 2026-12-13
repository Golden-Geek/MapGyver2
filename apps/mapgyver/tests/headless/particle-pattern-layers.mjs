import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-pattern-layers-'));
const withOutliner = process.argv.includes('--outliner');
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	frontend: withOutliner,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
const scope = 'mapgyver.particle.';
let token, browser;
async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route} returned ${response.status}`);
	return response.json();
}

async function intent(request) {
	const ack = await post('intent', request);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const find = (nodes, uuid) => nodes.find((node) => node.uuid === uuid);
const child = (nodes, owner, key) => {
	const node = particleChild(nodes, owner, key);
	assert(node, `missing ${key} on ${owner.node_type}`);
	return node;
};
const layers = (nodes, group) =>
	group.children
		.map((id) => nodes.find(({ node_id }) => node_id === id))
		.filter((node) => node?.node_type === scope + 'group_pattern_layer');

async function create(parent, label) {
	const item = parent.creatable_user_items.find((entry) => entry.label === label);
	assert(item, `${label} is missing from ${parent.meta.label}'s catalog`);
	return (
		await intent({
			kind: 'createUserItem',
			parent: parent.node_id,
			node_type: item.node_type,
			label,
			initial_params: item.initial_params ?? []
		})
	).created_node;
}

const set = (nodes, owner, key, value) =>
	intent({
		kind: 'setParam',
		node: child(nodes, owner, key).node_id,
		value,
		behaviour: 'Append'
	});

try {
	token = (await post('session', {})).token;
	const { result } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Pattern Layers' }
	});
	const media = result.value.reference.media;
	let nodes = await graph();
	const scene = child(nodes, find(nodes, media), 'particle_scene');
	const emitter = await create(scene, 'Emitter Group');
	const force = await create(scene, 'Force Group');
	nodes = await graph();

	let separated;
	if (withOutliner) {
		const { chromium } = createRequire(import.meta.url)('playwright-core');
		browser = await chromium.launch({ headless: true });
		const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
		await page.goto(host.base);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		const manager = page.getByRole('region', { name: 'Medias', exact: true });
		await manager.getByRole('button', { name: 'Pattern Layers', exact: true }).click();
		await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
		const outliner = page.getByRole('complementary', { name: 'Particle outliner' });
		await outliner.getByRole('button', { name: 'Emitter Group', exact: true }).click();
		const add = outliner
			.locator('[title="Add to this group"]')
			.getByRole('button', { name: 'Add child item', exact: true });
		await add.click();
		await outliner.getByRole('button', { name: 'Pattern Layer', exact: true }).waitFor();
		await outliner.getByRole('button', { name: 'Force Group', exact: true }).click();
		await add.click();
		await page.getByRole('menuitem', { name: 'Pattern Layer', exact: true }).click();
		const selector = `[data-particle-members="${emitter.uuid}"] .marker`;
		separated = (want) =>
			page.waitForFunction(
				({ selector, want }) => {
					const markers = Array.from(document.querySelectorAll(selector));
					if (markers.length !== 2) return false;
					const [a, b] = markers.map((marker) => [
						Number(marker.getAttribute('cx')),
						Number(marker.getAttribute('cy'))
					]);
					return Math.hypot(a[0] - b[0], a[1] - b[1]) > 1 === want;
				},
				{ selector, want }
			);
	} else {
		await create(find(nodes, emitter.uuid), 'Pattern Layer');
		await create(find(nodes, force.uuid), 'Pattern Layer');
	}
	const deadline = Date.now() + 5000;
	do {
		nodes = await graph();
		if (layers(nodes, find(nodes, force.uuid)).length) break;
		await delay(30);
	} while (Date.now() < deadline);
	const [emitterLayer] = layers(nodes, find(nodes, emitter.uuid));
	const [forceLayer] = layers(nodes, find(nodes, force.uuid));
	for (const [group, layer] of [
		[emitter, emitterLayer],
		[force, forceLayer]
	]) {
		assert(layer);
		assert.equal(
			child(nodes, find(nodes, group.uuid), 'pattern').node_type,
			scope + 'group_pattern'
		);
		assert(!particleChild(nodes, layer, 'count'));
		assert.deepEqual(child(nodes, layer, 'blend_mode').data.param.value, { Enum: 'Add' });
	}
	await separated?.(true);
	await set(nodes, emitterLayer, 'blend_mode', { Enum: 'Subtract' });
	await separated?.(false);
	await set(nodes, emitterLayer, 'weight', { Float: 0.5 });
	await separated?.(true);
	await set(nodes, emitterLayer, 'size', { Float: 0 });
	await set(nodes, emitterLayer, 'blend_mode', { Enum: 'Mix' });
	await set(nodes, emitterLayer, 'weight', { Float: 1 });
	await separated?.(false);
	await set(nodes, emitterLayer, 'weight', { Float: 0.75 });

	await set(nodes, forceLayer, 'shape', { Enum: 'Line' });
	await set(nodes, forceLayer, 'weight', { Float: 0.4 });
	await intent({
		kind: 'patchMeta',
		node: child(nodes, forceLayer, 'speed').node_id,
		patch: { enabled: true }
	});
	const phase = async () => {
		const ack = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'InspectParticlePatterns', scene: scene.uuid }
		});
		return ack.result.value.preview.phases.find(({ pattern }) => pattern === forceLayer.uuid)
			.offset;
	};
	const initialPhase = await phase();
	await delay(180);
	assert.notEqual(await phase(), initialPhase);

	const third = await create(find(nodes, force.uuid), 'Pattern Layer');
	nodes = await graph();
	const forceOrder = (tree) => layers(tree, find(tree, force.uuid)).map(({ uuid }) => uuid);
	await intent({
		kind: 'moveNode',
		node: third.node_id,
		new_parent: force.node_id,
		new_prev_sibling: child(nodes, find(nodes, force.uuid), 'pattern').node_id
	});
	assert.deepEqual(forceOrder(await graph()), [third.uuid, forceLayer.uuid]);
	await intent({ kind: 'undo' });
	assert.deepEqual(forceOrder(await graph()), [forceLayer.uuid, third.uuid]);
	await intent({ kind: 'redo' });

	const saved = path.join(directory, 'pattern-layers.mapgyver');
	assert((await post('project-save', { path: saved })).ok);
	assert((await post('project-new', {})).ok);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	nodes = await graph();
	assert.deepEqual(forceOrder(nodes), [third.uuid, forceLayer.uuid]);
	assert.deepEqual(child(nodes, find(nodes, emitterLayer.uuid), 'weight').data.param.value, {
		Float: 0.75
	});
	assert.deepEqual(child(nodes, find(nodes, emitterLayer.uuid), 'blend_mode').data.param.value, {
		Enum: 'Mix'
	});
	assert.deepEqual(child(nodes, find(nodes, forceLayer.uuid), 'shape').data.param.value, {
		Enum: 'Line'
	});
	assert.equal(child(nodes, find(nodes, forceLayer.uuid), 'speed').meta.enabled, true);
	assert.deepEqual(child(nodes, find(nodes, force.uuid), 'force_active').data.param.value, {
		Bool: true
	});
	console.log(
		JSON.stringify({
			emitterPatternLayers: true,
			forcePatternLayers: true,
			outliner: withOutliner,
			roundtrip: true
		})
	);
} finally {
	await browser?.close();
	await host.close();
}
