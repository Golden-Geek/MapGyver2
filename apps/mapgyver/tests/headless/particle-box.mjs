import assert from 'node:assert/strict';

// Under pure yaw, the inner cube projects to a rectangle. A circular
// bevel adds the four side strips and four quarter circles. Compare the
// resulting area with the actual preview throughout a quarter turn.
export async function checkBoxes({
	settings,
	front,
	back,
	light,
	roundness,
	set,
	toggle,
	frame,
	snapshot
}) {
	await set(front, 'position', { Vec3: [0, 0.5, 0] });
	await set(front, 'birth_color', { Color: [1, 1, 1, 1] });
	await set(back, 'position', { Vec3: [30, 0.5, 0] });
	await set(light, 'intensity', { Float: 0 });
	await set(settings, 'ambient', { Float: 0 });
	await set(settings, 'emissive', { Float: 1 });
	await set(settings, 'point_size', { Float: 300 });
	await set(settings, 'mesh_shape', { Enum: 'Cube' });
	await set(settings, 'reset', { Trigger: [] });
	const samples = [];
	const check = async (bevel, yaw) => {
		await set(settings, 'mesh_rotation', { Vec3: [0, yaw, 0] });
		const angle = (yaw * Math.PI) / 180;
		const length = Math.cos(angle) + Math.sin(angle);
		const core = 1 - bevel;
		const area =
			120 ** 2 * (length * core ** 2 + (length + 1) * core * bevel + (Math.PI / 4) * bevel ** 2);
		// Alternating intensities exclude stale frames even for symmetric poses.
		const level = samples.length % 2 ? 0.3 : 1;
		await set(settings, 'material_color', { Color: [level, level, level, 1] });
		const { coverage, center, x, y } = await frame(
			`bevel ${bevel} yaw ${yaw}`,
			(f) =>
				Math.abs(f.coverage / area - 1) < 0.028 &&
				(level === 1 ? f.center[0] > 235 : Math.abs(f.center[0] - 149) < 10)
		);
		assert(Math.abs(x - 159.5) < 1 && Math.abs(y - 89.5) < 1);
		samples.push({ bevel, yaw, expected: area, coverage, center });
	};
	for (const b of [0, 0.35, 0.85, 1]) {
		if (b === 0.35) await toggle(roundness, true);
		if (b) await set(settings, 'cube_roundness', { Float: b });
		for (const yaw of [0, 15, 30, 45, 60, 75, 90]) await check(b, yaw);
	}
	await set(settings, 'mesh_shape', { Enum: 'Faceted Cube' });
	// At full roundness the faceted silhouette is an inscribed octagon.
	const octagon = 120 ** 2 / Math.SQRT2;
	await set(settings, 'material_color', { Color: [0.3, 0.3, 0.3, 1] });
	const faceted = await frame(
		'faceted cube',
		(f) => Math.abs(f.coverage / octagon - 1) < 0.028 && Math.abs(f.center[0] - 149) < 10
	);
	await set(settings, 'mesh_shape', { Enum: 'Cube' });
	await check(1, 0);
	assert(samples.at(-1).coverage > faceted.coverage * 1.07);

	// A black rounded cube sits between the Spot and the white receiver.
	// Leave the camera ray clear while varying only the caster.
	await set(settings, 'point_size', { Float: 100 });
	await set(settings, 'cube_roundness', { Float: 0.35 });
	await set(settings, 'emissive', { Float: 0 });
	await set(front, 'position', { Vec3: [-1.3, 0.5, 0] });
	await set(front, 'birth_color', { Color: [0, 0, 0, 1] });
	await set(back, 'position', { Vec3: [0, 0.5, 1.3] });
	await set(back, 'birth_color', { Color: [1, 1, 1, 1] });
	await set(light, 'shape', { Enum: 'Spot' });
	await snapshot();
	await set(light, 'position', { Vec3: [-2.6, 0.5, -1.3] });
	await set(light, 'rotation', { Vec3: [0, -45, 0] });
	await set(light, 'cone_angle', { Float: 110 });
	await set(light, 'range', { Float: 8 });
	await set(light, 'color', { Color: [1, 0, 0, 1] });
	const reset = () => set(settings, 'reset', { Trigger: [] });
	await reset();
	await set(light, 'intensity', { Float: 12 });
	const red = ({ center: [r, g, b] }) => r > 65 && g < 14 && b < 14;
	const open = await frame('open spot on rounded cube', red);
	await set(settings, 'cast_shadows', { Bool: true });
	const dark = ({ center }) => Math.max(...center) < 10;
	const blocked = await frame('rounded cube shadow', dark);
	await set(front, 'birth_color', { Color: [0, 0, 0, 0.5] });
	await reset();
	const half = await frame(
		'half-opacity rounded cube shadow',
		({ center: [r] }) => r > open.center[0] * 0.55 && r < open.center[0] * 0.86
	);
	await set(front, 'position', { Vec3: [-1.3, 2.5, 0] });
	await reset();
	const moved = await frame(
		'moving the rounded cube clears its shadow',
		(f) => red(f) && Math.abs(f.center[0] - open.center[0]) < 4
	);
	await set(front, 'birth_color', { Color: [0, 0, 0, 1] });
	await set(front, 'position', { Vec3: [-1.3, 0.5, 0] });
	await reset();
	const returned = await frame('rounded cube shadow restored', dark);
	const shadow = [open, blocked, half, moved, returned].map((f) => f.center);
	console.log(JSON.stringify({ boxes: samples, faceted: faceted.coverage, octagon, shadow }));
}
