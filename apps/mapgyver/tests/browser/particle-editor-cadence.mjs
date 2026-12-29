import assert from 'node:assert/strict';
import { isEditorDraw } from './particle-qualification-analysis.mjs';

export function verifyEditorCadence(logs, cadence, end) {
	const { beforeLoad, thirty, twenty, fifteen, loadedUntil, recovering, recoveringUntil, recoveringThirty, recoveringThirtyUntil, restored } =
		cadence;
	const rows = logs.flatMap((log) => log.flatMap(({ event }) => (event ? [event] : [])));
	const sameDevice = (token) =>
		token.device.runtime === end.device.runtime &&
		token.device.generation === end.device.generation;
	for (const { serial, device } of [
		thirty,
		twenty,
		fifteen,
		loadedUntil,
		recovering,
		recoveringUntil,
		recoveringThirty,
		recoveringThirtyUntil,
		restored
	]) {
		assert(sameDevice({ device }));
		assert(serial < end.serial);
	}
	const intervals = [
		['initial reduction', thirty.serial, twenty.serial, 30],
		['second reduction', twenty.serial, fifteen.serial, 20],
		['under load', fifteen.serial, loadedUntil.serial, 15],
		['recovering', recovering.serial, recoveringUntil.serial, 20],
		['recovering at 30 fps', recoveringThirty.serial, recoveringThirtyUntil.serial, 30],
		['restored', restored.serial, end.serial, 60]
	];
	const storage = new Set();
	for (const { Procedure: row } of rows) {
		if (!row || row.vertices_per_instance !== 0 || !sameDevice(row.token)) continue;
		if (row.token.serial < beforeLoad.serial || row.token.serial > end.serial) continue;
		assert.equal(row.reset, false, 'editor cadence must preserve simulation time');
		storage.add(row.storage);
	}
	const results = intervals.map(([stage, begin, endSerial, targetFps]) => {
		const cameras = new Map(),
			owners = new Map(),
			slots = new Map();
		for (const { Procedure: procedure, Schedule: schedule, GpuPass: pass } of rows) {
			const token = (procedure ?? schedule ?? pass)?.token;
			if (
				!token ||
				!sameDevice(token) ||
				token.serial <= begin + 2 ||
				token.serial >= endSerial - 2
			)
				continue;
			const { serial } = token;
			if (procedure?.step_ns > 0) {
				assert(!procedure.reset && !procedure.presentation_only);
				assert.equal(procedure.elements, 1_000_009);
				const pools = owners.get(serial) ?? new Set();
				assert(!pools.has(procedure.storage), 'each pool advances once per content tick');
				pools.add(procedure.storage);
				storage.add(procedure.storage);
				owners.set(serial, pools);
			}
			if (schedule?.disposition === 'Submitted') {
				assert.equal(schedule.rate_numerator / schedule.rate_denominator, 60);
				slots.set(serial, schedule);
			}
			const render = pass?.work.Render;
			if (render?.stage?.Raster === 'Sprites') {
				const camera = isEditorDraw({ view_target: render.target }) ? 'editor' : 'main';
				assert.deepEqual(
					[render.width, render.height],
					camera === 'editor' ? [1280, 720] : [1920, 1080]
				);
				const drew = cameras.get(serial) ?? new Set();
				assert(!drew.has(camera));
				drew.add(camera);
				cameras.set(serial, drew);
			}
		}
		const measured = [...owners.keys()]
			.toSorted((a, b) => a - b)
			.map((serial) => {
				assert.equal(owners.get(serial).size, 5);
				const draws = cameras.get(serial);
				assert(draws?.has('main'), 'every advancing submission draws the main camera');
				assert(slots.has(serial));
				return { slot: slots.get(serial).frame_index, editor: draws.has('editor') };
			});
		const editor = measured.filter((p) => p.editor).map((p) => p.slot);
		assert(editor.length >= 2, stage + ' must observe at least two editor draws');
		// Primary schedule slots measure elapsed time even under admission pressure.
		const span = measured.at(-1).slot - measured[0].slot + 1;
		assert(
			editor.length <= Math.ceil((span * targetFps) / 60) + 1,
			stage + ' exceeded its raster cadence'
		);
		const gaps = {};
		for (let i = 1; i < editor.length; i++) {
			const gap = editor[i] - editor[i - 1];
			gaps[gap] = (gaps[gap] ?? 0) + 1;
		}
		if (stage.startsWith('recovering') || stage === 'restored') {
			assert.equal(span, measured.length, stage + ' must keep every live tick');
			assert.deepEqual(gaps, { [60 / targetFps]: editor.length - 1 });
		}
		return {
			stage,
			targetFps,
			advancing: measured.length,
			cadenceSlots: span,
			editorDraws: editor.length,
			gaps
		};
	});
	assert.equal(storage.size, 5, 'rate changes preserve the five live simulation buffers');
	return results;
}
