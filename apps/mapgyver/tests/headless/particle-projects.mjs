// Prove project compatibility independently of native rendering, on any supported host.
import assert from 'node:assert/strict';
import { mkdtemp, readFile } from 'node:fs/promises';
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
	const sub = (parent) => nodes.filter(({ node_id }) => parent.children?.includes(node_id));
	const child = (owner, key) => sub(owner).find(({ decl_id }) => decl_id === key);
	const read = (owner, key) => child(owner, key)?.data.param.value;
	const scene = child(
		nodes.find(({ uuid }) => uuid === media.id),
		'particle_scene'
	);
	const objects = (type) =>
		sub(scene).filter(({ node_type }) => node_type === `mapgyver.particle.${type}`);
	const [emitter] = objects('emitter');
	assert.equal(read(emitter, 'active').Bool, true);
	assert.equal(read(scene, 'capacity').Int, 768);
	assert.equal(read(scene, 'paused').Bool, false);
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
			.map((leaf) => [leaf.decl_id, leaf.data.param.value]),
		binding: child(owner, 'glsl/strength')
			? (read(child(owner, 'glsl/strength'), 'reference')?.Reference?.uuid ?? null)
			: null
	}));
	return {
		media: media.id,
		channel: channel.reference,
		emitters: objects('emitter').length,
		definitions,
		instances
	};
}

try {
	token = (await post('session', {})).token;
	const before = await load(historical);
	assert.equal(before.emitters, 1);
	assert.deepEqual(before.definitions, []);
	assert.deepEqual(before.instances, []);
	const doc = await load(example);
	assert.equal(doc.emitters, 2);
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
	console.log(
		JSON.stringify({
			platform: process.platform,
			arch: process.arch,
			host: desktop ? 'desktop' : 'headless',
			historical: true,
			bundledExample: true,
			roundtrip: true,
			renderingQualified: false
		})
	);
} finally {
	await host.close();
}
