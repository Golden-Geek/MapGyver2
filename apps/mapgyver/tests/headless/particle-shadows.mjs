import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

// A white sphere at the center receives red and green beams from opposite sides.
// Each beam passes through a different black sphere. Removing just one blocker
// catches a shader using the same atlas tile for both lights.
export async function checkShadowAtlas({
	scene,
	settings,
	front,
	back,
	light,
	create,
	set,
	intent,
	toggle,
	child,
	find,
	snapshot,
	frame,
	post,
	directory
}) {
	const samples = {};
	const sample = async (label, red, green, imageMatches = () => true) => {
		const lit = (value, on) => (on ? value > 65 : value < 14);
		const { center, pixelHash } = await frame(
			label,
			({ center: [r, g, b], pixelHash }) =>
				lit(r, red) && lit(g, green) && b < 14 && imageMatches(pixelHash)
		);
		samples[label] = center;
		return pixelHash;
	};
	const warning = async (expected) => {
		for (let i = 0; i < 40; ++i) {
			await snapshot();
			const warnings = find(scene.uuid).meta.presentation?.warnings ?? [];
			if (warnings.some((w) => w.id === 'particle-shadow-slots') === expected) return;
			await delay(50);
		}
		assert.fail(`Expected shadow overflow warning to be ${expected}`);
	};
	const reset = () => set(settings, 'reset', { Trigger: [] });
	const right = await create(scene, 'Emitter');
	const green = await create(scene, 'Light');
	await set(settings, 'capacity', { Int: process.argv.includes('--deferred') ? 131_072 : 768 });
	await set(settings, 'mesh_shape', { Enum: 'Sphere' });
	await set(settings, 'ambient', { Float: 0 });
	await set(back, 'birth_color', { Color: [1, 1, 1, 1] });
	for (const [caster, spot, sign, color] of [
		[front, light, -1, [1, 0, 0, 1]],
		[right, green, 1, [0, 1, 0, 1]]
	]) {
		await set(caster, 'position', { Vec3: [1.3 * sign, 0.5, 0] });
		await set(caster, 'birth_color', { Color: [0, 0, 0, 1] });
		await set(caster, 'rate', { Float: 1 });
		await set(caster, 'lifetime', { Float: 1 });
		await set(caster, 'speed', { Float: 0 });
		await set(spot, 'shape', { Enum: 'Spot' });
		await snapshot();
		await set(spot, 'position', { Vec3: [2.6 * sign, 0.5, -1.3] });
		await set(spot, 'rotation', { Vec3: [0, 45 * sign, 0] });
		await set(spot, 'cone_angle', { Float: 110 });
		await set(spot, 'range', { Float: 8 });
		await set(spot, 'color', { Color: color });
		await set(spot, 'intensity', { Float: 12 });
	}
	await toggle(light, true);
	await reset();
	await sample('unshadowed', true, true);
	await set(settings, 'cast_shadows', { Bool: true });
	await sample('both spots', false, false);
	await set(right, 'rate', { Float: 0 });
	await reset();
	await sample('left blocker', false, true);
	await set(right, 'rate', { Float: 1 });
	await set(front, 'rate', { Float: 0 });
	await reset();
	await sample('right blocker', true, false);
	await set(front, 'rate', { Float: 1 });
	await reset();
	await sample('both blockers', false, false);
	await set(settings, 'shadow_limit', { Int: 1 });
	await warning(true);
	await sample('one slot', false, true);
	await set(light, 'cast_shadows', { Bool: false });
	await warning(false);
	await sample('reassigned slot', true, false);
	await set(settings, 'shadow_limit', { Int: 2 });
	await set(light, 'cast_shadows', { Bool: true });
	await sample('two slots', false, false);
	for (const [resolution, softness] of [
		['512', 0],
		['2048', 4]
	]) {
		await set(settings, 'shadow_resolution', { Enum: resolution });
		await set(settings, 'shadow_softness', { Float: softness });
		await set(light, 'position', { Vec3: [-2.6, 2.5, -1.3] });
		await sample('red moved ' + resolution, true, false);
		await set(settings, 'cast_shadows', { Bool: false });
		await sample('red reference ' + resolution, true, true);
		const redDelta = Math.abs(
			samples['red moved ' + resolution][0] - samples['red reference ' + resolution][0]
		);
		assert(redDelta <= 8, `Unexpected self-shadow at ${resolution}: ${JSON.stringify(samples)}`);
		await set(settings, 'cast_shadows', { Bool: true });
		await sample('green blocked ' + resolution, true, false);
		await set(green, 'position', { Vec3: [2.6, 2.5, -1.3] });
		await sample('both moved ' + resolution, true, true);
		await set(light, 'position', { Vec3: [-2.6, 0.5, -1.3] });
		await sample('green moved ' + resolution, false, true);
		await set(green, 'position', { Vec3: [2.6, 0.5, -1.3] });
		await sample('returned ' + resolution, false, false);
	}
	// A 2048 px atlas holds eight tiles. Six Omni faces and a spot fit,
	// but a second Omni must keep lighting without a partial cube map.
	await set(light, 'shape', { Enum: 'Omni' });
	await set(green, 'shape', { Enum: 'Omni' });
	await warning(true);
	await sample('second Omni over budget', false, true);
	await set(green, 'shape', { Enum: 'Spot' });
	await warning(false);
	await sample('spot after Omni', false, false);
	await set(settings, 'shadow_resolution', { Enum: '512' });
	await set(green, 'shape', { Enum: 'Omni' });
	await set(front, 'rate', { Float: 0 });
	await reset();
	await warning(false);
	const omniPixels = await sample('second Omni casts', true, false);
	// Move the shadow across the receiver and wait for the new silhouette.
	await set(right, 'position', { Vec3: [1.3, 0.85, 0] });
	await reset();
	await sample('partially occluded receiver', true, false, (hash) => hash !== omniPixels);
	const filter = () => child(find(settings.uuid), 'shadow_filter');
	assert.deepEqual(filter().data.param.value, { Enum: 'Soft' });
	const filterUuid = filter().uuid;
	await set(settings, 'paused', { Bool: true });
	const softPixels = await sample('soft filter', true, false);
	await set(settings, 'shadow_filter', { Enum: 'Basic' });
	const basicPixels = await sample('basic filter', true, false, (hash) => hash !== softPixels);
	await set(settings, 'shadow_filter', { Enum: 'Contact Hardening' });
	const contactPixels = await sample('contact hardening filter', true, false, (hash) => hash !== basicPixels);
	await intent({ kind: 'undo' });
	await snapshot();
	assert.deepEqual(filter().data.param.value, { Enum: 'Basic' });
	await sample('undo contact hardening', true, false, (hash) => hash === basicPixels);
	await intent({ kind: 'redo' });
	await snapshot();
	assert.deepEqual(filter().data.param.value, { Enum: 'Contact Hardening' });
	await sample('redo contact hardening', true, false, (hash) => hash === contactPixels);
	const file = path.join(directory, 'shadows.mapgyver');
	assert.equal((await post('project-save', { path: file })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: file })).path, file);
	await snapshot();
	assert.deepEqual(child(find(settings.uuid), 'shadow_resolution').data.param.value, {
		Enum: '512'
	});
	assert.deepEqual(child(find(settings.uuid), 'shadow_softness').data.param.value, { Float: 4 });
	assert.equal(filter().uuid, filterUuid);
	assert.deepEqual(filter().data.param.value, { Enum: 'Contact Hardening' });
	await sample('reloaded contact hardening', true, false);
	console.log(JSON.stringify({
		atlas: samples,
		filterPixels: { soft: softPixels, basic: basicPixels, contact: contactPixels }
	}));
}
