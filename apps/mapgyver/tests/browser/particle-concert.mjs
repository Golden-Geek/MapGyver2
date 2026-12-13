import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { isEditorDraw } from './particle-qualification-analysis.mjs';

export const concertRig = {
	radius: 1.85,
	speed: 0.23,
	center: [0, 0.63, -4],
	rotation: [-7, 11, 0],
	cone: 49,
	range: 12,
	intensity: 15,
	color: [0.18, 0.71, 1, 1],
	shaftIntensity: 1.7,
	fillIntensity: 0.9,
	hazeDensity: 0.11,
	hazeHeight: 0.45,
	hazeFalloff: 0.55,
	hazeAnisotropy: 0.35,
	heldPoses: [0.223, 0.42]
};

export async function authorConcert({ scene, particles, child, find, refresh, set, intent, edit }) {
	const create = async (parent, type, label) => {
		const item = find(parent.uuid).creatable_user_items.find((entry) => entry.label === type);
		assert(item, 'missing ' + type);
		const { created_node } = await intent({
			kind: 'createUserItem',
			parent: parent.node_id,
			node_type: item.node_type,
			label,
			initial_params: item.initial_params ?? []
		});
		await refresh();
		return find(created_node.uuid);
	};
	const toggle = (node, enabled) =>
		intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });
	const stage = await create(scene, 'Folder', 'Concert lights');
	const group = await create(stage, 'Light Group', 'Orbiting Spots');
	const pattern = child(group, 'pattern');
	const phase = async () => {
		const { preview } = await edit('media', { kind: 'InspectParticlePatterns', scene: scene.uuid });
		const member = preview.phases.find(({ pattern: id }) => id === pattern.uuid);
		assert(member, 'the authored Spot pattern is observable');
		return { moving: preview.moving, offset: member.offset };
	};
	const holdPose = async (position) => {
		const motion = await phase();
		assert.equal(motion.moving, false, 'hold the simulation before applying a reference pose');
		await set(pattern, 'phase', { Float: position - motion.offset });
	};
	const spot = child(group, 'template');
	const fill = await create(stage, 'Light', 'Directional fill');
	const rig = concertRig;
	await set(pattern, 'count', { Int: 2 });
	await set(pattern, 'shape', { Enum: 'Circle' });
	await set(pattern, 'size', { Float: rig.radius });
	await set(pattern, 'speed', { Float: rig.speed });
	await set(pattern, 'animation_fade_time', { Float: 0 });
	await toggle(child(pattern, 'speed'), true);
	await set(spot, 'shape', { Enum: 'Spot' });
	await refresh();
	await set(spot, 'position', { Vec3: rig.center });
	await set(spot, 'rotation', { Vec3: rig.rotation });
	await set(spot, 'cone_angle', { Float: rig.cone });
	await set(spot, 'range', { Float: rig.range });
	await set(spot, 'color', { Color: rig.color });
	await set(spot, 'intensity', { Float: rig.intensity });
	await set(spot, 'volumetric_intensity', { Float: rig.shaftIntensity });
	await set(spot, 'cast_shadows', { Bool: true });
	await set(fill, 'color', { Color: [1, 1, 1, 1] });
	await set(fill, 'intensity', { Float: rig.fillIntensity });
	await set(fill, 'cast_shadows', { Bool: false });
	await set(particles, 'ambient', { Float: 0 });
	await set(particles, 'emissive', { Float: 0 });
	await set(particles, 'haze_height', { Float: rig.hazeHeight });
	await set(particles, 'haze_falloff', { Float: rig.hazeFalloff });
	await set(particles, 'haze_density', { Float: rig.hazeDensity });
	await set(particles, 'haze_anisotropy', { Float: rig.hazeAnisotropy });
	return {
		phase,
		holdPose: () => holdPose(rig.heldPoses[0]),
		async liveBlackout(capture, lastStep) {
			const lit = await lastStep();
			await delay(150);
			await toggle(stage, false);
			await delay(450);
			capture('live-blackout');
			const dark = await lastStep();
			await toggle(stage, true);
			await delay(450);
			capture('live-recovered');
			const recovered = await lastStep();
			return { lit, dark, recovered };
		},
		async pausedChecks(capture) {
			await set(particles, 'haze_density', { Float: 0 });
			await delay(350);
			capture('dry');
			await set(particles, 'emissive', { Float: 1 });
			await delay(350);
			capture('coverage');
			await set(particles, 'emissive', { Float: 0 });
			await set(particles, 'haze_density', { Float: rig.hazeDensity });
			await delay(350);
			capture('wet');
			await holdPose(rig.heldPoses[1]);
			await delay(350);
			capture('shifted');
			await set(particles, 'haze_density', { Float: 0 });
			await delay(350);
			capture('shifted-dry');
			await set(particles, 'haze_density', { Float: rig.hazeDensity });
			await delay(350);
			capture('shifted-wet');
			const before = await phase();
			await toggle(stage, false);
			await delay(350);
			capture('paused-blackout');
			const blackout = await phase();
			await toggle(stage, true);
			await delay(350);
			capture('paused-recovered');
			const after = await phase();
			return { before, blackout, after };
		}
	};
}

// The live switch must preserve the same simulation buffer and advance it once per
// admitted tick. Every observed shadow draw belongs to the two spots in one atlas.
export function concertBlackoutRuns(logs, { lit, dark, recovered }, physicalScreenSerials) {
	assert.deepEqual(lit.device, dark.device);
	assert.deepEqual(lit.device, recovered.device);
	assert(lit.serial < dark.serial && dark.serial < recovered.serial);
	const frames = new Map();
	for (const log of logs)
		for (const { event } of log) {
			const row = event?.Procedure ?? event?.GpuPass ?? event?.Output;
			const token = row?.token;
			if (
				!token ||
				token.serial < lit.serial ||
				token.serial > recovered.serial ||
				token.device.runtime !== lit.device.runtime ||
				token.device.generation !== lit.device.generation
			)
				continue;
			if (!frames.has(token.serial))
				frames.set(token.serial, { owners: [], views: [], renders: [], outputs: [] });
			const frame = frames.get(token.serial);
			if (event.Procedure?.view_target === undefined && event.Procedure) frame.owners.push(row);
			if (event.Procedure?.view_target !== undefined) frame.views.push(row);
			if (event.GpuPass?.work.Render) frame.renders.push(row.work.Render);
			if (event.Output?.outcome === 'Accepted') frame.outputs.push(row);
		}
	const runs = [];
	let storage;
	for (const [serial, frame] of [...frames].sort(([a], [b]) => a - b)) {
		const steps = frame.owners.filter((row) => row.step_ns > 0);
		if (!steps.length) continue;
		assert.equal(steps.length, 1);
		const [step] = steps;
		assert(!step.reset && !step.presentation_only);
		storage ??= step.storage;
		assert.equal(step.storage, storage);
		assert.equal(step.elements, 1_000_009);
		const cameras = frame.renders.filter(
			(r) => r.stage.Raster === 'Geometry' && !isEditorDraw({ view_target: r.target })
		);
		assert.equal(cameras.length, 1);
		assert.deepEqual([cameras[0].width, cameras[0].height], [1920, 1080]);
		assert(frame.renders.some((r) => r.stage.Raster?.Scattering === cameras[0].target));
		const atlas = frame.renders.filter((r) => r.stage.Raster === 'Shadows');
		assert(atlas.length <= 1);
		const lit = atlas.length === 1;
		if (lit) {
			assert.equal(atlas[0].width * atlas[0].height, 2 * 1024 * 1024);
			const shadowViews = frame.views.filter((p) => p.view_target === atlas[0].target);
			assert.equal(shadowViews.length, 2);
			assert(shadowViews.every((p) => p.storage === storage && p.step_ns === 0 && !p.reset));
		}
		if (runs.at(-1)?.lit !== lit)
			runs.push({ lit, first: serial, last: serial, ticks: 0, acceptedScreen: 0 });
		const run = runs.at(-1);
		run.ticks++;
		run.last = serial;
		run.acceptedScreen += Number(
			physicalScreenSerials?.has(serial) ?? frame.outputs.some((o) => o.spout_image)
		);
	}
	assert.deepEqual(
		runs.map((r) => r.lit),
		[true, false, true]
	);
	assert(runs[1].first <= dark.serial && dark.serial <= runs[1].last);
	assert(runs.every((r) => r.acceptedScreen > 0));
	return { storage, runs };
}
