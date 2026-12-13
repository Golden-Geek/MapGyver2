import assert from 'node:assert/strict';
import path from 'node:path';
import { randomUUID } from 'node:crypto';

// An orthographic side view of a red Spot shining along +X. The black
// particle at -1.4 covers the cone but never overlaps the center sample.
export async function checkVolume({
	group,
	settings,
	front,
	back,
	camera,
	light,
	set,
	toggle,
	child,
	find,
	snapshot,
	frame,
	intent,
	post,
	directory,
	reference
}) {
	assert.equal(group.node_type, 'folder');
	assert.equal(group.meta.can_be_disabled, true);
	assert.equal(group.meta.enabled, false);
	const results = {};
	const check = async (label, accepts, source) => {
		const { coverage, beam, vertical, highlight } = await frame(label, accepts, source);
		results[label] = { coverage, beam, vertical, highlight };
		return results[label];
	};
	const black = ({ highlight }) => highlight < 8;
	const beam = ({ center: [r, g, b], coverage }) => r > 48 && g < 10 && b < 10 && coverage > 700;
	await set(front, 'position', { Vec3: [-1.4, 0.5, 0] });
	await set(front, 'birth_color', { Color: [0, 0, 0, 1] });
	await set(back, 'position', { Vec3: [30, 30, 30] });
	await set(light, 'shape', { Enum: 'Spot' });
	await snapshot();
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	await set(light, 'intensity', { Float: 32 });
	await set(light, 'range', { Float: 8 });
	await set(light, 'rotation', { Vec3: [0, -90, 0] });
	await set(light, 'position', { Vec3: [-3, 0.5, 0] });
	await set(light, 'cone_angle', { Float: 28 });
	await set(settings, 'metallic', { Float: 1 });
	await set(settings, 'ambient', { Float: 0 });
	await set(settings, 'haze_anisotropy', { Float: 0 });
	await set(settings, 'haze_absorption', { Float: 0 });
	await set(settings, 'reset', { Trigger: [] });
	// A black metallic caster still reflects a grazing highlight. Check the
	// empty beam and leave the caster itself out of the darkness assertion.
	await check(
		'disabled',
		({ beam, coverage }) => coverage < 10 && beam.every((rgb) => Math.max(...rgb) < 8)
	);
	await toggle(group, true);
	const open = await check('open', beam);
	assert(open.beam[0][0] > 40 && open.beam[4][0] > 24);
	await set(settings, 'haze_anisotropy', { Float: 0.75 });
	await check(
		'forward scattering viewed from the side',
		({ center: [r] }) => r > 3 && r < open.beam[2][0] * 0.8
	);
	await set(settings, 'haze_anisotropy', { Float: 0 });
	const darkBehind = ({ beam, center }) => beam[0][0] > 40 && center[0] < 10 && beam[3][0] < 10;
	await set(settings, 'cast_shadows', { Bool: true });
	await check('shadow', darkBehind);
	await set(front, 'birth_color', { Color: [0, 0, 0, 0.5] });
	await set(settings, 'reset', { Trigger: [] });
	await check(
		'half caster',
		({ center: [r] }) => r > open.beam[2][0] * 0.55 && r < open.beam[2][0] * 0.86
	);
	await set(front, 'position', { Vec3: [-1.4, 2.5, 0] });
	await set(settings, 'reset', { Trigger: [] });
	await check('moved caster', beam);
	await set(light, 'volumetric_intensity', { Float: 0 });
	await check('beam intensity zero', black);
	await intent({ kind: 'undo' });
	await check('undo', beam);
	await intent({ kind: 'redo' });
	await check('redo', black);
	await set(light, 'volumetric_intensity', { Float: 1 });
	await check('restored', beam);
	await set(light, 'intensity', { Float: 0 });
	await check('blackout', black);
	await set(light, 'intensity', { Float: 32 });
	await check('recovery', beam);
	await set(settings, 'haze_height', { Float: 0.5 });
	await set(settings, 'haze_falloff', { Float: 8 });
	await check(
		'height falloff',
		({ vertical: [above, below] }) => below > 30 && above < below * 0.55
	);
	await set(settings, 'haze_height', { Float: 1.5 });
	await check(
		'raised base height',
		({ vertical: [above, below] }) => below > 30 && above > below * 0.8
	);
	await set(settings, 'haze_falloff', { Float: 0 });
	assert.deepEqual(child(settings, 'limit_haze_distance').data.param.value, { Bool: false });
	await set(settings, 'limit_haze_distance', { Bool: true });
	await set(settings, 'haze_distance', { Float: 8 });
	await set(settings, 'haze_distance_fade', { Float: 0 });
	const hard = await check('manual range without fade', beam);
	await set(settings, 'haze_distance_fade', { Float: 4 });
	await check('manual range with fade', ({ center: [r] }) => r > 20 && r < hard.beam[2][0] * 0.85);
	await set(settings, 'haze_distance', { Float: 3 });
	await check('distance limit', black);
	await set(settings, 'limit_haze_distance', { Bool: false });
	await check('automatic range restored', beam);

	// This beam starts well past the previous fixed 12-unit range. The
	// manual cutoff remains at three while the automatic grid covers the light.
	await set(light, 'position', { Vec3: [-3, 0.5, 36] });
	await set(light, 'volumetric_intensity', { Float: 8 });
	await set(settings, 'haze_density', { Float: 0.03 });
	await set(light, 'color', { Color: [0, 1, 0, 1] });
	await check(
		'automatic far beam',
		({ center: [r, g, b], beam, coverage }) =>
			g > 32 && r < 10 && b < 10 && beam[3][1] > 45 && coverage > 2000
	);
	await set(settings, 'limit_haze_distance', { Bool: true });
	await check('far beam outside manual range', black);
	await set(settings, 'limit_haze_distance', { Bool: false });
	await set(light, 'volumetric_intensity', { Float: 1 });
	await set(light, 'position', { Vec3: [-3, 0.5, 0] });
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	await set(settings, 'haze_density', { Float: 0 });
	await check('zero density', black);
	await set(settings, 'haze_density', { Float: 0.1 });
	await check('density restored', beam);
	// Choose the triangle pipeline as well as the analytic strip pipeline.
	// A color change after the quality edit rules out a stale camera frame.
	await set(settings, 'mesh_shape', { Enum: 'Faceted Cube' });
	await set(settings, 'volume_tile', { Enum: '4' });
	await set(settings, 'volume_slices', { Enum: '96' });
	await set(light, 'color', { Color: [0, 0, 1, 1] });
	await check('fine blue beam', ({ center: [r, g, b] }) => b > 48 && r < 10 && g < 10);
	await set(front, 'birth_color', { Color: [0, 0, 0, 1] });
	await set(front, 'position', { Vec3: [-1.4, 0.5, 0] });
	await set(settings, 'reset', { Trigger: [] });
	await check(
		'cube blocker',
		({ beam, center }) => beam[0][2] > 40 && center[2] < 10 && beam[3][2] < 10
	);
	await set(front, 'position', { Vec3: [-1.4, 2.5, 0] });
	await set(settings, 'reset', { Trigger: [] });
	await check('cube moved', ({ center: [r, g, b] }) => b > 48 && r < 10 && g < 10);
	await set(light, 'rotation', { Vec3: [0, 90, 0] });
	await check('beam turned away', ({ center, beam }) => center[2] < 10 && beam[3][2] < 10);
	await set(light, 'rotation', { Vec3: [0, -90, 0] });
	await set(settings, 'mesh_shape', { Enum: 'Sphere' });
	await set(settings, 'volume_tile', { Enum: '12' });
	await set(settings, 'volume_slices', { Enum: '32' });
	await set(light, 'volumetric_softness', { Float: 2 });
	await set(camera, 'lens_type', { Enum: 'Perspective' });
	await set(light, 'color', { Color: [0, 1, 0, 1] });
	const green = ({ center: [r, g, b] }) => g > 40 && r < 10 && b < 10;
	await check('green perspective', green);
	if (process.argv.includes('--portable')) {
		await check('editor', ({ coverage, highlight }) => coverage > 200 && highlight > 40, {
			kind: 'BrowserParticleView',
			reference,
			view: randomUUID()
		});
	}
	const save = path.join(directory, 'haze.mapgyver');
	assert.equal((await post('project-save', { path: save })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: save })).path, save);
	await snapshot();
	assert.equal(find(group.uuid).meta.enabled, true);
	assert.deepEqual(child(find(settings.uuid), 'volume_slices').data.param.value, { Enum: '32' });
	assert.deepEqual(child(find(settings.uuid), 'limit_haze_distance').data.param.value, { Bool: false });
	assert.deepEqual(child(find(settings.uuid), 'haze_distance').data.param.value, { Float: 3 });
	assert.deepEqual(child(find(settings.uuid), 'haze_distance_fade').data.param.value, { Float: 4 });
	assert.deepEqual(child(find(light.uuid), 'volumetric_softness').data.param.value, { Float: 2 });
	await check('reloaded', green);
	await toggle(find(group.uuid), false);
	await check('switched off', black);
	console.log(JSON.stringify({ volume: results }));
}
