// Edit normal Golden scene nodes and measure each colored stream on the mapped Screen.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const EMITTER = 'mapgyver.particle.emitter';
const VORTEX = 'mapgyver.particle.vortex';
const DIRECTIONAL = 'mapgyver.particle.directional_force';

export async function verifyParticleScene({
	post,
	edit,
	owner,
	scene,
	captureScreen,
	directory,
	setStage
}) {
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const child = (nodes, parent, test) => {
		const node = nodes.find((node) => parent.children.includes(node.node_id) && test(node));
		assert(node, `expected child of ${parent.node_type}`);
		return node;
	};
	const declared = (nodes, owner, id) => {
		const result = particleChild(nodes, owner, id);
		assert(result, `missing ${id}`);
		return result;
	};
	const typed = (nodes, owner, type) => child(nodes, owner, (node) => node.node_type === type);
	const value = async (node) =>
		(await graph()).find(({ uuid }) => uuid === node.uuid)?.data.param.value;
	const intent = async (request) => {
		const ack = await post('intent', request);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	};
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const add = async (type, label) => {
		const { created_node } = await intent({
			kind: 'createUserItem',
			parent: scene.node_id,
			node_type: type,
			label,
			initial_params: []
		});
		assert(created_node, `created ${type}`);
		return (await graph()).find(({ uuid }) => uuid === created_node.uuid);
	};
	const within = async (phase, condition, timeout = 7000) => {
		const deadline = Date.now() + timeout;
		for (let index = 0; ; index++) {
			const sample = await captureScreen(`${phase}-${index}`);
			if (condition(sample)) return sample;
			assert(Date.now() < deadline, `${phase}: ${JSON.stringify(sample)}`);
			await delay(60);
		}
	};
	const twoStreams = (image) => image.red.count > 30 && image.green.count > 30;
	const shift = (image, baseline, name) =>
		Math.hypot(image[name].x - baseline[name].x, image[name].y - baseline[name].y);

	setStage('author two emitters and a vortex through Golden scene nodes');
	const nodes = await graph();
	const particles = declared(nodes, scene, 'particles');
	const pause = declared(nodes, particles, 'paused');
	const reset = declared(nodes, particles, 'reset');
	await set(pause, { Bool: true });
	const a = typed(nodes, scene, EMITTER);
	const b = await add(EMITTER, 'Green stream');
	const vortex = await add(VORTEX, 'Shared vortex');
	const updated = await graph();
	const fields = (item) => (id) => declared(updated, item, id);
	for (const [emitter, x, colour, group] of [
		[a, -0.9, [1, 0, 0, 1], 'Group 1'],
		[b, 0.9, [0, 1, 0, 1], 'Group 2']
	]) {
		const field = fields(emitter);
		await set(field('position'), { Vec3: [x, 0, 0] });
		await set(field('speed'), { Float: 0 });
		await set(field('birth_color'), { Color: colour });
		await set(field('group'), { Enum: group });
	}
	await set(fields(particles)('point_size'), { Float: 38 });
	await set(fields(particles)('appearance'), { Enum: 'Square' });
	const vortexStrength = fields(vortex)('strength');
	const vortexTarget = fields(vortex)('target');
	await set(vortexStrength, { Float: 20 });
	await set(vortexTarget, { Enum: 'Group 1' });
	await set(reset, { Trigger: [] });
	const origin = await within('scene-resting', twoStreams);
	assert(origin.red.x < origin.green.x - 50, 'separate default streams');
	const advance = async () => {
		await set(pause, { Bool: false });
		await delay(540);
		await set(pause, { Bool: true });
		await delay(160);
	};
	await advance();
	const targeted = await within(
		'group-vortex',
		(sample) => twoStreams(sample) && shift(sample, origin, 'red') > 10
	);
	assert(shift(targeted, origin, 'green') < 2, 'vortex must not accelerate the excluded group');

	setStage('undo a target edit and verify the vortex moves both groups');
	await set(vortexTarget, { Enum: 'All' });
	await intent({ kind: 'undo' });
	assert.deepEqual(await value(vortexTarget), { Enum: 'Group 1' });
	await intent({ kind: 'redo' });
	assert.deepEqual(await value(vortexTarget), { Enum: 'All' });
	await set(reset, { Trigger: [] });
	await advance();
	const both = await within(
		'all-vortex',
		(sample) =>
			twoStreams(sample) && shift(sample, origin, 'red') > 10 && shift(sample, origin, 'green') > 10
	);
	assert(Math.sign(both.red.y - origin.red.y) !== Math.sign(both.green.y - origin.green.y));

	setStage('drive directional acceleration with a live Golden binding');
	await set(vortexTarget, { Enum: 'Group 8' });
	await set(vortexStrength, { Float: 0 });
	const directional = await add(DIRECTIONAL, 'Bound lift');
	const directionalNodes = await graph();
	await set(declared(directionalNodes, directional, 'rotation'), { Vec3: [90, 0, 0] });
	await set(declared(directionalNodes, directional, 'target'), { Enum: 'Group 2' });
	const driven = declared(directionalNodes, directional, 'strength');
	await intent({
		kind: 'setParamControlState',
		node: driven.node_id,
		state: { mode: 'binding', spec: { mode: 'binding' } }
	});
	const drivenWithBinding = (await graph()).find(({ uuid }) => uuid === driven.uuid);
	await set(declared(await graph(), drivenWithBinding, 'reference'), {
		Reference: { uuid: vortexStrength.uuid }
	});
	await set(vortexStrength, { Float: 18 });
	assert.deepEqual(await value(driven), { Float: 18 });
	await set(reset, { Trigger: [] });
	await advance();
	const lifted = await within(
		'bound-directional',
		(sample) => twoStreams(sample) && sample.green.y < origin.green.y - 10
	);
	assert(shift(lifted, origin, 'red') < 2, 'directional acceleration respects its group');

	setStage('change projection and rotate the output camera without resetting the held state');
	const camera = typed(nodes, scene, 'mapgyver.particle.camera');
	const cameraRotation = fields(camera)('rotation');
	const projection = fields(camera)('projection');
	await set(projection, { Enum: 'Orthographic' });
	await set(cameraRotation, { Vec3: [0, 8, 0] });
	const reframed = await within(
		'camera-orthographic',
		(image) => twoStreams(image) && shift(image, lifted, 'red') > 10
	);
	await set(cameraRotation, { Vec3: [0, 0, 0] });
	await set(projection, { Enum: 'Perspective' });
	const restored = await within(
		'camera-restored',
		(image) =>
			twoStreams(image) && shift(image, lifted, 'red') < 1 && shift(image, lifted, 'green') < 1
	);
	assert(
		restored.green.y < origin.green.y - 10,
		'camera round trip did not restore prewarm positions'
	);

	setStage('disable emission without clearing particles, then let that stream expire');
	await set(vortexStrength, { Float: 0 });
	await set(reset, { Trigger: [] });
	await within('pre-disable', twoStreams);
	await set(fields(a)('active'), { Bool: false });
	await set(pause, { Bool: false });
	assert(twoStreams(await captureScreen('disabled-emitter-still-visible')));
	const expired = await within(
		'disabled-emitter-expired',
		({ red, green }) => red.count === 0 && green.count > 30
	);
	await set(pause, { Bool: true });

	setStage('duplicate and reload the scene with its typed settings and binding');
	const parent = nodes.find((node) => node.children.includes(owner.node_id));
	await intent({
		kind: 'duplicateNode',
		source: owner.node_id,
		new_parent: parent.node_id,
		new_prev_sibling: owner.node_id,
		initial_params: []
	});
	const copy = (await edit('media', { kind: 'InspectManager' })).snapshot.media.find(
		({ id }) => id !== owner.uuid
	);
	assert(copy, 'scene copy owns a different media id');
	function validateCopy(all) {
		const copiedMedia = all.find(({ uuid }) => uuid === copy.id);
		const copiedScene = typed(all, copiedMedia, 'mapgyver.particle.scene');
		const copiedEmitter = declared(all, copiedScene, 'emitter');
		assert.notEqual(copiedEmitter.uuid, a.uuid);
		assert.deepEqual(declared(all, copiedEmitter, 'active').data.param.value, { Bool: false });
		assert.equal(
			all.filter(
				(node) => copiedScene.children.includes(node.node_id) && node.node_type === EMITTER
			).length,
			2
		);
		const copiedVortex = typed(all, copiedScene, VORTEX);
		assert.deepEqual(declared(all, copiedVortex, 'target').data.param.value, { Enum: 'Group 8' });
		const copiedDirectional = typed(all, copiedScene, DIRECTIONAL);
		const copiedDriven = declared(all, copiedDirectional, 'strength');
		assert.equal(
			declared(all, copiedDriven, 'reference').data.param.value.Reference.uuid,
			declared(all, copiedVortex, 'strength').uuid
		);
	}
	validateCopy(await graph());
	const filename = path.join(directory, 'particle-scene.mapgyver');
	assert.equal((await post('project-save', { path: filename })).ok, true);
	const loaded = await post('project-load', { path: filename });
	assert.equal(path.resolve(loaded.path), filename);
	validateCopy(await graph());
	await within('reloaded-scene-output', ({ red, green }) => red.count === 0 && green.count > 30);
	return {
		origin,
		targeted,
		both,
		lifted,
		reframed,
		restored,
		expired,
		undo: true,
		binding: true,
		duplicateAndReload: true
	};
}
