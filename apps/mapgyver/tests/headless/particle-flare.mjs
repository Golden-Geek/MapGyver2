import assert from 'node:assert/strict';
import path from 'node:path';
import { directChildren } from '../particle-graph.mjs';

export async function checkFlare({
	group,
	scene,
	settings,
	front,
	back,
	light,
	create,
	set,
	toggle,
	child,
	find,
	snapshot,
	frame,
	intent,
	post,
	directory
}) {
	assert.equal(group.node_type, 'folder');
	assert.equal(group.meta.can_be_disabled, true);
	assert.equal(group.meta.enabled, false);
	const results = {};
	const check = async (label, accepts) => {
		const { coverage, beam, center, highlight, pixelHash } = await frame(label, accepts);
		return (results[label] = { coverage, beam, center, highlight, pixelHash });
	};
	const black = ({ highlight }) => highlight < 8;
	const red = ({ center: [r, g, b] }) => r > 35 && g < 12 && b < 12;
	const blueAt = (i) => ({ beam }) => beam[i][2] > 45 && beam[i][1] < 12 && beam[i][0] < 12;
	const place = async (emitter, position) => {
		await set(emitter, 'position', { Vec3: position });
		await set(settings, 'reset', { Trigger: [] });
	};
	await set(settings, 'metallic', { Float: 1 });
	await set(settings, 'ambient', { Float: 0 });
	await set(front, 'birth_color', { Color: [0, 0, 0, 1] });
	await set(back, 'position', { Vec3: [30, 30, 30] });
	await place(front, [30, 30, 30]);
	await set(light, 'shape', { Enum: 'Omni' });
	await set(light, 'position', { Vec3: [-1.3, 0.5, 0] });
	await set(light, 'intensity', { Float: 32 });
	await set(light, 'color', { Color: [1, 1, 1, 1] });
	await check('disabled', black);
	await toggle(group, true);
	await snapshot();
	await set(light, 'ghost_strength', { Float: 0 });
	await set(light, 'streak_color', { Color: [1, 0, 0, 1] });
	await set(light, 'streak_strength', { Float: 2 });
	const open = await check('horizontal streak', red);
	await set(light, 'streak_angle', { Float: 90 });
	await check('vertical streak', ({ center, highlight }) => Math.max(...center) < 8 && highlight > 60);
	await set(light, 'streak_angle', { Float: 0 });
	await check('angle restored', ({ pixelHash }) => pixelHash === open.pixelHash);
	await set(light, 'streak_glitch_rate', { Float: 0 });
	await set(light, 'streak_glitch', { Float: 0.85 });
	const glitch = await check('glitch', ({ coverage, pixelHash }) => coverage > 50 && pixelHash !== open.pixelHash);
	await check('held glitch', ({ pixelHash }) => pixelHash === glitch.pixelHash);
	await set(light, 'streak_glitch', { Float: 0 });
	await check('clean streak restored', ({ pixelHash }) => pixelHash === open.pixelHash);

	await place(front, [-1.3, 0.5, -1.5]);
	await check('occluder in front', black);
	await place(front, [-1.3, 0.5, 1.5]);
	await check('occluder behind light', red);
	await place(front, [30, 30, 30]);
	await set(light, 'position', { Vec3: [-20, 0.5, 0] });
	await check('offscreen source', black);
	await set(light, 'position', { Vec3: [-1.3, 0.5, 0] });
	await check('source returned', red);
	await set(light, 'intensity', { Float: 0 });
	await check('light blackout', black);
	await set(light, 'intensity', { Float: 32 });
	await check('light restored', red);

	await set(light, 'streak_strength', { Float: 0 });
	await check('no streak or ghosts', black);
	await set(light, 'ghost_count', { Int: 1 });
	await set(light, 'ghost_color', { Color: [0, 0, 1, 1] });
	await set(light, 'ghost_size', { Float: 0.14 });
	await set(light, 'ghost_spacing', { Float: 1.5 });
	await set(light, 'ghost_strength', { Float: 2 });
	await check('ghost across image center', blueAt(3));
	await set(light, 'ghost_spacing', { Float: 0.55 });
	await check('ghost nearer the source', ({ beam }) => blueAt(1)({ beam }) && Math.max(...beam[3]) < 8);
	await toggle(find(group.uuid), false);
	await check('flare disabled', black);
	await intent({ kind: 'undo' });
	const restored = await check('flare undo', blueAt(1));
	await intent({ kind: 'redo' });
	await check('flare redo', black);
	await intent({ kind: 'undo' });
	await check('flare restored', ({ pixelHash }) => pixelHash === restored.pixelHash);

	const save = path.join(directory, 'flare.mapgyver');
	assert.equal((await post('project-save', { path: save })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: save })).path, save);
	await snapshot();
	assert.equal(find(group.uuid).meta.enabled, true);
	assert.deepEqual(child(find(light.uuid), 'ghost_spacing').data.param.value, { Float: 0.55 });
	assert.deepEqual(child(find(light.uuid), 'ghost_count').data.param.value, { Int: 1 });
	await check('reloaded', ({ pixelHash }) => pixelHash === restored.pixelHash);

	await set(settings, 'volume_only', { Bool: true });
	await set(settings, 'haze_density', { Float: 0 });
	const volume = directChildren(await snapshot(), find(settings.uuid)).find(
		(node) => node.decl_id === 'volumetric_light'
	);
	await toggle(volume, true);
	await check('ghost in volume-only view', blueAt(1));
	await toggle(volume, false);
	await set(settings, 'volume_only', { Bool: false });

	const second = await create(find(scene.uuid), 'Light');
	await set(second, 'shape', { Enum: 'Omni' });
	await set(second, 'position', { Vec3: [1.05, 0.5, 0] });
	await set(second, 'intensity', { Float: 32 });
	await set(second, 'color', { Color: [1, 1, 1, 1] });
	const secondFlare = directChildren(await snapshot(), find(second.uuid)).find(
		(node) => node.decl_id === 'lens_flare'
	);
	await toggle(secondFlare, true);
	await snapshot();
	await set(second, 'ghost_strength', { Float: 0 });
	await set(second, 'streak_color', { Color: [0, 1, 0, 1] });
	await set(second, 'streak_angle', { Float: 90 });
	await set(second, 'streak_width', { Float: 0.035 });
	await set(second, 'streak_strength', { Float: 2 });
	await check('two independent flares', ({ beam }) => blueAt(1)({ beam }) && beam[3][1] > 45);
	await set(second, 'shape', { Enum: 'Directional' });
	await snapshot();
	await set(second, 'rotation', { Vec3: [0, 180, 0] });
	await check('directional flare aimed at the camera', ({ center }) => center[1] > 60);
	await set(second, 'rotation', { Vec3: [0, 0, 0] });
	await check('directional flare aimed away', ({ pixelHash }) => pixelHash === restored.pixelHash);
	console.log(JSON.stringify({ flare: results }));
}
