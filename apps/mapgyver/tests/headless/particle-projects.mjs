// Prove project compatibility independently of native rendering, on any supported host.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenDesktop, openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-particle-projects-'));
const historical = path.resolve('apps/mapgyver/tests/fixtures/particle-phase3.mapgyver');
const example = path.resolve('apps/mapgyver/examples/particle-spirals.mapgyver');
const saved = path.join(directory, 'saved.mapgyver');
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const desktop = process.argv.includes('--desktop');
const open = desktop ? openInitialScreenDesktop : openInitialScreenHeadless;
const host = await open(directory, {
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
	const data = await response.json();
	assert(response.ok, `${route}: ${JSON.stringify(data)}`);
	return data;
}
async function edit(namespace, payload) {
	const result = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(result.success, JSON.stringify(result));
	return result.result.value;
}

async function load(file) {
	assert.equal(path.resolve((await post('project-load', { path: file })).path), file);
	const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
	const [media, ...moreMedia] = (await edit('media', { kind: 'InspectManager' })).snapshot.media;
	assert.equal(moreMedia.length, 0);
	assert.equal(media.media_kind, 'ParticleSystem');
	const [channel, ...moreChannels] = media.channels;
	assert.equal(moreChannels.length, 0);
	const [screen] = (await edit('screens', { kind: 'InspectManager' })).snapshot.screens;
	assert.deepEqual(screen.surfaces[0].definition.source, channel.reference);
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const sub = (parent) => (parent.children ?? []).map((id) => byId.get(id));
	const child = (owner, key) => particleChild(nodes, owner, key);
	const read = (owner, key) => child(owner, key)?.data.param.value;
	const scene = child(
		nodes.find(({ uuid }) => uuid === media.id),
		'particle_scene'
	);
	const particles = child(scene, 'particles');
	assert.equal(particles.meta.label, 'Particles');
	assert.equal(particles.meta.can_be_disabled, false);
	assert.equal(child(scene, 'capacity'), undefined);
	const objects = (type) =>
		sub(scene).filter(({ node_type }) => node_type === `mapgyver.particle.${type}`);
	const [emitter] = objects('emitter');
	if (emitter) assert.equal(read(emitter, 'active').Bool, true);
	assert.equal(read(particles, 'capacity').Int, 768);
	assert.equal(read(particles, 'paused').Bool, false);
	assert.equal(child(scene, 'size_over_life_enabled'), undefined);
	const scale = child(particles, 'size_over_life');
	assert.equal(scale.meta.label, 'Scale Over Life');
	assert.equal(sub(scale).some(({ node_type }) => node_type === 'animation_curve_range'), false);
	const scaleKeys = sub(scale)
		.filter(({ node_type }) => node_type === 'animation_curve_key')
		.map((key) => {
			for (const decl of ['position', 'value']) {
				assert.deepEqual(child(key, decl).data.param.constraints.range, {
					kind: 'uniform', min: 0, max: 1
				});
			}
			return [read(key, 'position').Float, read(key, 'value').Float];
		})
		.sort((a, b) => a[0] - b[0]);
	assert.equal(child(particles, 'color_over_life').meta.label, 'Color Over Life');
	assert.equal(child(particles, 'color_over_speed').meta.label, 'Color Over Speed');
	for (const decl of ['color_override', 'color_over_life', 'color_over_speed']) {
		assert.equal(child(particles, decl).meta.enabled, false);
		assert.equal(child(particles, decl).meta.can_be_disabled, true);
	}
	assert.equal(objects('camera').length, 1);
	const definitions = objects('behavior_definition').map((owner) => ({
		uuid: owner.uuid,
		hook: read(owner, 'hook').Enum,
		source: read(owner, 'source').Str
	}));
	const instances = objects('behavior_instance').map((owner) => ({
		uuid: owner.uuid,
		definition: read(owner, 'definition').Reference.uuid,
		target: read(owner, 'target').Enum,
		inputs: sub(owner)
			.filter(({ decl_id }) => decl_id.startsWith('glsl/'))
			.map((leaf) => [leaf.decl_id, leaf.data.param.value])
			.sort(([left], [right]) => left.localeCompare(right)),
		binding: child(owner, 'glsl/strength')
			? (read(child(owner, 'glsl/strength'), 'reference')?.Reference?.uuid ?? null)
			: null
	}));
	return {
		media: media.id,
		channel: channel.reference,
		emitters: objects('emitter').length,
		birthColors: objects('emitter').map((owner) => read(owner, 'birth_color').Color),
		scaleOverLife: scale.meta.enabled,
		scaleKeys,
		definitions,
		instances
	};
}

try {
	token = (await post('session', {})).token;
	const before = await load(historical);
	assert.equal(before.emitters, 1);
	assert.deepEqual(before.birthColors, [[0.25, 0.75, 1, 0.9]]);
	assert.equal(before.scaleOverLife, false);
	assert.deepEqual(before.definitions, []);
	assert.deepEqual(before.instances, []);
	const doc = await load(example);
	assert.equal(doc.emitters, 2);
	assert.deepEqual(doc.birthColors, [[1, 0.12, 0.025, 1], [0.02, 0.85, 0.25, 1]]);
	assert.deepEqual(doc.definitions.map(({ hook }) => hook).sort(), ['Force', 'Spawn']);
	assert(doc.definitions.some(({ source }) => source.includes('void spawn(')));
	assert(doc.definitions.some(({ source }) => source.includes('vec3 force(')));
	assert.deepEqual(doc.instances.map(({ target }) => target).sort(), ['All', 'Group 1', 'Group 2']);
	assert.equal(
		new Set(
			doc.instances.filter(({ target }) => target !== 'All').map(({ definition }) => definition)
		).size,
		1
	);
	assert(
		doc.instances.find(({ target }) => target === 'Group 2').binding,
		'the second attractor has its saved strength binding'
	);
	assert.equal((await post('project-save', { path: saved })).ok, true);
	assert((await readFile(saved, 'utf8')).includes('glsl/center'));
	assert.deepEqual(await load(saved), doc);
	const legacy = JSON.parse(await readFile(historical, 'utf8'));
	const findScene = (node) =>
		node.type === 'mapgyver.particle.scene' ? node : node.children?.map(findScene).find(Boolean);
	const oldScene = findScene(legacy.root);
	const addLegacy = (type, decl, value) =>
		(oldScene.children ??= []).push({
			uuid: randomUUID(),
			type,
			meta: { decl_id: decl },
			data: { value }
		});
	addLegacy('bool', 'size_over_life_enabled', { Bool: true });
	oldScene.children.push({
		uuid: randomUUID(),
		type: 'animation_curve',
		meta: { decl_id: 'size_over_life', label: 'Size Over Life' },
		children: [[0.1, 2.5], [0.8, 0.35]].map(([position, scale]) => ({
			uuid: randomUUID(),
			type: 'animation_curve_key',
			user_role: 'itemRoot',
			meta: { decl_id: 'key' },
			children: [['position', position, 1], ['value', scale, 4]].map(([decl_id, value, max]) => ({
				uuid: randomUUID(),
				type: 'float',
				meta: { decl_id },
				data: { value: { Float: value }, constraints: { range: { kind: 'uniform', min: 0, max } } }
			}))
		}))
	});
	addLegacy('color', 'color', { Color: [0.5, 0.25, 0.6, 0.8] });
	for (const [decl_id, label] of [
		['color_over_life', 'color_over_life'],
		['color_over_speed', 'colov_over_speed']
	]) {
		oldScene.children.push({ uuid: randomUUID(), type: 'gradient', meta: { decl_id, label } });
	}
	const oldControls = path.join(directory, 'legacy-controls.mapgyver');
	await writeFile(oldControls, JSON.stringify(legacy));
	const migrated = await load(oldControls);
	assert.equal(migrated.scaleOverLife, true);
	assert.deepEqual(migrated.scaleKeys, [[0.1, 1], [0.8, 0.35]]);
	assert.deepEqual(migrated.birthColors, [[0.5, 0.25, 0.6, 0.8]]);

	const intent = async (input, success = true) => {
		const ack = await post('intent', input);
		assert.equal(ack.success, success, JSON.stringify(ack));
		return ack;
	};
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const ofType = (nodes, kind) => nodes.find(({ node_type }) => node_type === 'mapgyver.particle.' + kind);
	const byId = (nodes, node) => nodes.find(({ uuid }) => uuid === node.uuid);
	const add = async (parent, kind, label) =>
		(await intent({
			kind: 'createUserItem', parent, node_type: 'mapgyver.particle.' + kind,
			label, initial_params: []
		})).created_node;
	let nodes = await graph();
	const scene = ofType(nodes, 'scene');
	const emitter = ofType(nodes, 'emitter');
	const settings = ofType(nodes, 'particles');
	const camera = ofType(nodes, 'camera');
	const folder = await add(scene.node_id, 'folder', 'Streams');
	const nested = await add(folder.node_id, 'folder', 'Foreground');
	await intent({ kind: 'moveNode', node: settings.node_id, new_parent: folder.node_id }, false);
	await intent({ kind: 'moveNode', node: camera.node_id, new_parent: folder.node_id }, false);
	await intent({ kind: 'moveNode', node: emitter.node_id, new_parent: nested.node_id });
	await intent({ kind: 'patchMeta', node: folder.node_id, patch: { enabled: false } });
	const group = await add(nested.node_id, 'emitter_group', 'Additional streams');
	nodes = await graph();
	const byDecl = (owner, key) =>
		particleChild(nodes, owner, key);
	const count = byDecl(byDecl(byId(nodes, group), 'pattern'), 'count');
	await intent({ kind: 'setParam', node: count.node_id, value: { Int: 8 }, behaviour: 'Append' }, false);
	const grouped = path.join(directory, 'grouped.mapgyver');
	assert.equal((await post('project-save', { path: grouped })).ok, true);
	assert.equal((await post('project-load', { path: grouped })).path, grouped);
	nodes = await graph();
	assert.equal(byId(nodes, folder).meta.enabled, false);
	assert.equal(byId(nodes, nested).meta.enabled, true);
	assert(byId(nodes, nested).children.includes(byId(nodes, emitter).node_id));
	assert.equal(byId(nodes, emitter).meta.enabled, true);
	assert.equal(nodes.filter(({ node_type }) => node_type === 'mapgyver.particle.emitter').length, 2);

	assert.equal((await post('project-new', {})).ok, true);
	await edit('media', { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Empty scene' });
	nodes = await graph();
	const initial = ofType(nodes, 'emitter');
	assert(initial?.meta.user_permissions.can_remove_and_duplicate);
	await intent({ kind: 'removeNode', node: initial.node_id });
	assert(!ofType(await graph(), 'emitter'));
	await intent({ kind: 'undo' });
	assert(ofType(await graph(), 'emitter'));
	await intent({ kind: 'redo' });
	assert(!ofType(await graph(), 'emitter'));
	const empty = path.join(directory, 'empty.mapgyver');
	assert.equal((await post('project-save', { path: empty })).ok, true);
	assert.equal((await load(empty)).emitters, 0);
	console.log(
		JSON.stringify({
			platform: process.platform,
			arch: process.arch,
			host: desktop ? 'desktop' : 'headless',
			historical: true,
			bundledExample: true,
			roundtrip: true,
			folderRoundtrip: true,
			emptySceneRoundtrip: true,
			renderingQualified: false
		})
	);
} finally {
	await host.close();
}
