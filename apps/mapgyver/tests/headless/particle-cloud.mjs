import assert from 'node:assert/strict';
import path from 'node:path';
import { randomUUID } from 'node:crypto';

// Green surfaces and a red Omni light separate the cloud from its sources.
export async function checkCloud({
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
	const results = {};
	const check = async (label, accepts, source) => {
		const { coverage, center, highlight, x } = await frame(label, accepts, source);
		results[label] = { coverage, center, highlight, x };
		return results[label];
	};
	const reset = () => set(settings, 'reset', { Trigger: [] });
	const black = ({ highlight }) => highlight < 8;
	const red = ({ center: [r, g, b] }) => r > 50 && g < 12 && b < 12;
	assert.deepEqual(child(settings, 'particle_contribution').data.param.value, { Float: 0 });
	assert.deepEqual(child(settings, 'volume_only').data.param.value, { Bool: false });
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	await set(light, 'intensity', { Float: 24 });
	await set(light, 'range', { Float: 24 });
	await set(light, 'position', { Vec3: [0, 3, 0.65] });
	await set(settings, 'haze_density', { Float: 0 });
	await set(settings, 'haze_absorption', { Float: 0 });
	await set(settings, 'haze_anisotropy', { Float: 0 });
	await set(settings, 'volume_only', { Bool: true });
	await set(settings, 'capacity', { Int: 1_000_002 });
	await set(settings, 'emissive', { Float: 1 });
	await set(settings, 'cast_shadows', { Bool: true });
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await set(back, 'position', { Vec3: [20, 0.5, 1.3] });
	for (const emitter of [front, back]) await set(emitter, 'birth_color', { Color: [0, 1, 0, 1] });
	await reset();
	await toggle(group, true);
	await check('empty', black);
	await set(settings, 'particle_contribution', { Float: 0.5 });
	await check('directional leaves cloud unlit', black);
	await set(light, 'shape', { Enum: 'Omni' });
	const one = await check('one', (f) => red(f) && f.coverage > 600 && f.coverage < 1600);
	await set(back, 'position', { Vec3: [0, 0.5, 1.3] });
	await reset();
	const two = await check('two', (f) => red(f) && f.center[0] > one.center[0] + 16);
	await set(back, 'birth_color', { Color: [0, 1, 0, 0.5] });
	await reset();
	await check(
		'half opacity',
		(f) => red(f) && f.center[0] > one.center[0] + 5 && f.center[0] < two.center[0] - 5
	);
	await set(back, 'birth_color', { Color: [0, 1, 0, 0] });
	await reset();
	await check('transparent', (f) => red(f) && Math.abs(f.center[0] - one.center[0]) < 4);
	await set(settings, 'cloud_radius', { Float: 2 });
	const wide = (f) => red(f) && f.coverage > one.coverage * 3;
	await check('wider', wide);
	await set(settings, 'particle_contribution', { Float: 0 });
	await check('disabled', black);
	await intent({ kind: 'undo' });
	await check('undo', wide);
	await intent({ kind: 'redo' });
	await check('redo', black);
	await set(settings, 'particle_contribution', { Float: 0.5 });
	await set(front, 'position', { Vec3: [1.7, 0.5, 0] });
	await reset();
	await check(
		'moved',
		({ center, coverage, x }) =>
			coverage > 2000 && Math.max(...center) < 10 && Math.abs(x - 160) > 45
	);
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await reset();
	await check('returned', wide);
	await set(light, 'intensity', { Float: 0 });
	await check('blackout', black);
	await set(light, 'intensity', { Float: 24 });
	await check('recovery', wide);
	await set(settings, 'volume_only', { Bool: false });
	await check(
		'green surface and cloud',
		({ center, beam }) => center[1] > 100 && beam[3][0] > 30 && beam[3][1] < 12
	);
	await set(settings, 'volume_only', { Bool: true });
	await set(settings, 'mesh_shape', { Enum: 'Cube' });
	await set(settings, 'volume_tile', { Enum: '12' });
	await set(settings, 'volume_slices', { Enum: '32' });
	await set(camera, 'lens_type', { Enum: 'Perspective' });
	await set(light, 'color', { Color: [0, 0, 1, 1] });
	const blue = ({ center: [r, g, b], coverage }) => b > 50 && r < 12 && g < 12 && coverage > 500;
	await check('blue perspective', blue);
	if (process.argv.includes('--portable')) {
		await check('editor', ({ coverage, highlight }) => coverage > 200 && highlight > 40, {
			kind: 'BrowserParticleView',
			reference,
			view: randomUUID()
		});
	}
	const save = path.join(directory, 'cloud.mapgyver');
	assert.equal((await post('project-save', { path: save })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: save })).path, save);
	await snapshot();
	assert.equal(find(group.uuid).meta.enabled, true);
	for (const [key, value] of [
		['particle_contribution', { Float: 0.5 }],
		['cloud_radius', { Float: 2 }],
		['volume_only', { Bool: true }]
	]) {
		assert.deepEqual(child(find(settings.uuid), key).data.param.value, value);
	}
	await check('reloaded', blue);
	await toggle(find(group.uuid), false);
	await check('surfaces restored', ({ center: [r, g, b] }) => g > 180 && Math.max(r, b) < g / 8);
	console.log(JSON.stringify({ cloud: results }));
}

export async function checkDenseCloud({ group, settings, front, back, camera, light, set, toggle, snapshot, frame }) {
	const results = {};
	const check = async (label, accepts) => {
		const { center, verticalRgb, pixelHash } = await frame(label, accepts);
		return (results[label] = { center, verticalRgb, pixelHash });
	};
	await toggle(back, false);
	await set(front, 'shape', { Enum: 'Box' });
	await snapshot();
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await set(front, 'rotation', { Vec3: [0, 0, 0] });
	await set(front, 'extent', { Vec3: [7, 3.8, 1] });
	await set(front, 'rate', { Float: 300000 });
	await set(front, 'lifetime', { Float: 1 });
	await set(front, 'birth_color', { Color: [1, 1, 1, 1] });
	await set(camera, 'background_color', { Color: [0, 0, 1, 1] });
	await set(light, 'shape', { Enum: 'Omni' });
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	await set(light, 'position', { Vec3: [0, 2.5, -2] });
	await set(light, 'intensity', { Float: 24 });
	await set(light, 'range', { Float: 24 });
	await set(settings, 'capacity', { Int: 300000 });
	await set(settings, 'point_size', { Float: 16 });
	await set(settings, 'paused', { Bool: true });
	await set(settings, 'volume_only', { Bool: true });
	await set(settings, 'haze_density', { Float: 0 });
	await set(settings, 'haze_absorption', { Float: 0 });
	await set(settings, 'haze_anisotropy', { Float: 0 });
	await toggle(group, true);
	// This held Box fills all 300,000 slots during prewarm.
	await set(settings, 'reset', { Trigger: [] });
	await check('contribution off', ({ center: [r, g, b] }) => r < 8 && g < 8 && b > 240);
	await set(settings, 'particle_contribution', { Float: 0.05 });
	const low = await check('low contribution', ({ center: [r, g, b] }) => r > 20 && g < 12 && b > 170);
	await set(settings, 'particle_contribution', { Float: 0.3 });
	const medium = await check(
		'medium contribution',
		({ center: [r, g, b] }) => r > low.center[0] + 20 && g < 12 && b > 80 && b < low.center[2] - 12
	);
	await set(settings, 'volume_slices', { Enum: '32' });
	await set(light, 'color', { Color: [0, 1, 0, 1] });
	await check(
		'32 depth slices',
		({ center: [r, g, b] }) => r < 12 && g > 80 && b > 80 && b < 210
	);
	await set(settings, 'volume_slices', { Enum: '96' });
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	await check(
		'96 depth slices',
		({ center: [r, g, b] }) => r > 80 && g < 12 && b > 80 && b < 210
	);
	await set(settings, 'volume_slices', { Enum: '64' });
	await check('64 depth slices restored', ({ pixelHash }) => pixelHash === medium.pixelHash);
	await set(settings, 'particle_contribution', { Float: 0.5 });
	await check('high contribution', ({ center: [r, , b] }) => r > medium.center[0] + 8 && b < medium.center[2] - 8);
	await set(settings, 'particle_contribution', { Float: 0.05 });
	await check('low contribution restored', ({ pixelHash }) => pixelHash === low.pixelHash);
	await set(settings, 'haze_density', { Float: 0.4 });
	const uniform = await check('cloud and uniform haze', ({ verticalRgb }) => verticalRgb.every((rgb) => rgb[2] < 50));
	await set(settings, 'haze_height', { Float: 0.5 });
	await set(settings, 'haze_falloff', { Float: 8 });
	await check(
		'cloud and height falloff',
		({ verticalRgb: [above, below] }) => above[2] > uniform.verticalRgb[0][2] + 40 &&
			Math.abs(below[2] - uniform.verticalRgb[1][2]) < 8
	);
	console.log(JSON.stringify({ denseCloud: results }));
}
