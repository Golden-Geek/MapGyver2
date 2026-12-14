import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-matrix-video-progress-'));
const execute = promisify(execFile);
let native, token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function edit(payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

async function wait(read, expected) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const value = await read();
		if (expected(value)) return value;
		assert(Date.now() < deadline, `Unexpected feedback: ${JSON.stringify(value)}`);
		await delay(35);
	}
}

async function assertVisibleFill(bar, fraction, name) {
	const image = path.join(directory, `${name}.png`);
	await bar.screenshot({ path: image, scale: 'css' });
	const { stdout: row } = await execute(
		'ffmpeg',
		[
			'-loglevel',
			'error',
			'-i',
			image,
			'-vf',
			'crop=iw:1:0:floor(ih/2)',
			'-pix_fmt',
			'rgb24',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ encoding: 'buffer', windowsHide: true, timeout: 5000 }
	);
	const pixel = (offset) => {
		const x = Math.floor((row.length / 3) * offset);
		return [...row.subarray(x * 3, x * 3 + 3)];
	};
	const fill = pixel(0.1);
	const track = pixel(0.9);
	assert(
		fill.reduce((difference, value, i) => difference + Math.abs(value - track[i]), 0) > 80,
		`${name} needs distinct painted fill and track colors, got ${fill} and ${track}`
	);
	assert.deepEqual(pixel(fraction - 0.06), fill, `${name} fill should reach ${fraction}`);
	assert.deepEqual(pixel(fraction + 0.06), track, `${name} fill should stop at ${fraction}`);
}

function progressFrames(cell, duration) {
	return cell.evaluate(async (element, duration) => {
		const bars = [...element.querySelectorAll('progress')];
		const frames = [];
		const until = performance.now() + duration;
		do {
			await new Promise(requestAnimationFrame);
			frames.push(
				bars.map((bar) => ({
					target: bar.value / bar.max,
					paint: bar.nextElementSibling
						? bar.nextElementSibling.getBoundingClientRect().width /
							bar.getBoundingClientRect().width
						: bar.position
				}))
			);
		} while (performance.now() < until);
		return frames;
	}, duration);
}

function assertBetweenSamples(frames, index, direction, name) {
	const moving = frames.filter((frame, i) => {
		const previous = frames[i - 1]?.[index];
		const { target, paint } = frame[index];
		return previous?.target === target && (paint - previous.paint) * direction > 0.0001;
	});
	assert(
		moving.length >= 3,
		`${name} should move on multiple frames without a new transport sample`
	);
}

async function assertMotionPastNominalCadence(cell) {
	const movement = await wait(
		() =>
			cell.evaluate((element) => {
				const fills = [...element.querySelectorAll('progress + span')];
				const animations = fills.map((fill) => fill.getAnimations()[0]);
				if (animations.length !== 2 || animations.some((animation) => !animation)) return null;
				return animations.map((animation, index) => {
					const time = animation.currentTime;
					try {
						animation.currentTime = 110;
						const width = fills[index].getBoundingClientRect().width;
						animation.currentTime = 130;
						return fills[index].getBoundingClientRect().width - width;
					} finally {
						animation.currentTime = time;
					}
				});
			}),
		(value) => value !== null
	);
	assert(
		movement.every((width) => width > 0),
		'both fills keep moving past the 100 ms sample interval'
	);
}

async function assertScrollbarFit(grid) {
	const { failures, positions } = await grid.evaluate(async (element) => {
		const root = document.documentElement;
		const originalFont = root.style.fontSize;
		const original = element.style.cssText;
		const rows = Number(element.getAttribute('aria-rowcount')) - 2;
		const columns = Number(element.getAttribute('aria-colcount')) - 2;
		const failures = [];
		const positions = new Set();
		function sample(expectedX, expectedY) {
			const x = element.scrollWidth - element.clientWidth;
			const y = element.scrollHeight - element.clientHeight;
			if (x > 0 !== expectedX || y > 0 !== expectedY)
				failures.push({
					expectedX,
					expectedY,
					x,
					y,
					width: element.style.width,
					height: element.style.height
				});
			const position = element.querySelector('progress[aria-label="Video position"]')?.value;
			if (position != null) positions.add(position);
		}
		try {
			for (const rem of [12, 16.8]) {
				root.style.fontSize = `${rem}px`;
				const minWidth = (14 + columns * 7.5 + 2.25) * rem;
				const minHeight = (3.5 + rows * 7.5 + 2.25) * rem;
				// Check each resize before the observer can apply geometry from the new viewport.
				for (let frame = 0; frame < 16; frame++) {
					await new Promise(requestAnimationFrame);
					element.style.width = `${minWidth + 80.1 - frame * 2.7}px`;
					element.style.height = `${minHeight + 80.4 - frame * 2.7}px`;
					sample(false, false);
				}
				for (const [horizontal, vertical] of [
					[false, true],
					[true, false],
					[false, false]
				]) {
					element.style.width = `${minWidth + (horizontal ? -20 : 40)}px`;
					element.style.height = `${minHeight + (vertical ? -20 : horizontal ? 40 : 1)}px`;
					for (let frame = 0; frame < 4; frame++) {
						sample(horizontal, vertical);
						await new Promise(requestAnimationFrame);
					}
				}
			}
		} finally {
			element.style.cssText = original;
			root.style.fontSize = originalFont;
		}
		return { failures, positions: positions.size };
	});
	assert(positions > 1, 'video position changes during scrollbar sampling');
	assert.equal(
		failures.length,
		0,
		`unexpected Matrix scroll range: ${JSON.stringify(failures[0])}`
	);
}

try {
	const clip = path.join(directory, 'pattern.mp4');
	await execute(
		'ffmpeg',
		[
			'-hide_banner',
			'-loglevel',
			'error',
			'-f',
			'lavfi',
			'-i',
			'testsrc2=s=160x120:r=24:d=4',
			'-c:v',
			'libx264',
			'-pix_fmt',
			'yuv420p',
			clip
		],
		{ windowsHide: true, timeout: 15000 }
	);
	native = await openNativeEditor();
	token = (await post('/api/ui/session', {})).token;
	const label = 'Matrix playback position';
	const { reference: owner } = await edit({ kind: 'CreateMedia', media_kind: 'Matrix', label });
	const { reference: source } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Position test video'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: owner.media, edit: operation });
	const video = (operation) => edit({ kind: 'Video', media: source.media, edit: operation });
	const {
		items: [layer],
		columns: [column, idleColumn]
	} = (await matrix({ kind: 'Inspect' })).snapshot;
	await edit({ kind: 'ConfigureVideoFile', reference: source, file: clip });
	await wait(
		() => edit({ kind: 'InspectVideo', media: source.media }),
		({ snapshot }) => snapshot.length_ms === 4000
	);
	await video({ kind: 'Loop', looping: true });
	await video({ kind: 'LoopStart', start_ms: 1000 });
	await matrix({
		kind: 'SetCells',
		assignments: [
			{ layer: layer.id.id, column: column.id, source },
			{ layer: layer.id.id, column: idleColumn.id, source }
		]
	});
	const { cells } = (await matrix({ kind: 'Inspect' })).snapshot;
	const { page } = native;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: label, exact: true })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Matrix(?::|$)/ })
		.click();
	const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
	const cellFor = (columnId) =>
		grid.locator(
			`[data-cell-id="${cells.find(({ definition }) => definition.column === columnId).id}"]`
		);
	const cell = cellFor(column.id);
	const idle = cellFor(idleColumn.id);
	await cell.getByRole('img', { name: 'Loop enabled' }).waitFor();
	assert.equal(await idle.getByRole('progressbar').count(), 0);
	await grid.getByRole('button', { name: `Launch ${column.label}`, exact: true }).click();
	const position = cell.getByRole('progressbar', { name: 'Video position' });
	const repeat = cell.getByRole('progressbar', { name: 'Loop position' });
	await position.waitFor();
	await repeat.waitFor();
	await page.locator('.cell-previews img').first().waitFor();
	await video({ kind: 'Pause' });
	await video({ kind: 'Seek', position_ms: 2500 });
	const value = (bar) => bar.evaluate((bar) => bar.value);
	await wait(
		() => value(position),
		(position) => position === 2500
	);
	await wait(
		() => value(repeat),
		(progress) => Math.abs(progress - 0.5) < 0.005
	);
	await assertVisibleFill(position, 0.625, 'video-2500');
	await assertVisibleFill(repeat, 0.5, 'loop-2500');
	await video({ kind: 'Seek', position_ms: 1750 });
	await wait(
		() => value(position),
		(position) => position === 1750
	);
	await wait(
		() => value(repeat),
		(progress) => Math.abs(progress - 0.25) < 0.005
	);
	await assertVisibleFill(position, 0.4375, 'video-1750');
	await assertVisibleFill(repeat, 0.25, 'loop-1750');
	assert.equal(await idle.getByRole('progressbar').count(), 0);
	await video({ kind: 'Play' });
	await wait(
		async () => [await value(position), await value(repeat)],
		([position, progress]) => position > 1850 && progress > 0.28
	);
	const forward = await progressFrames(cell, 500);
	assertBetweenSamples(forward, 0, 1, 'forward Video fill');
	assertBetweenSamples(forward, 1, 1, 'forward loop fill');
	await assertMotionPastNominalCadence(cell);
	await video({ kind: 'Pause' });
	await video({ kind: 'Seek', position_ms: 3700 });
	await wait(
		() => value(position),
		(position) => position === 3700
	);
	await video({ kind: 'Play' });
	const wrapping = await progressFrames(cell, 800);
	const seam = wrapping.find((frame, i) => wrapping[i - 1]?.[0].target - frame[0].target > 0.5);
	assert(
		seam,
		`forward playback crosses the loop seam: ${[...new Set(wrapping.map(([position]) => position.target))]}`
	);
	assert(seam[1].target < 0.1, 'loop progress also wraps at the seam');
	for (const { paint, target } of seam) {
		assert(
			Math.abs(paint - target) < 0.001,
			`loop wrap snaps to the new sample instead of rewinding: ${JSON.stringify(seam)}`
		);
	}
	await assertScrollbarFit(grid);
	await video({ kind: 'Pause' });
	await video({ kind: 'Seek', position_ms: 3500 });
	await video({ kind: 'Speed', speed: -1 });
	await video({ kind: 'Play' });
	const reverse = await progressFrames(cell, 500);
	assertBetweenSamples(reverse, 0, -1, 'reverse Video fill');
	assertBetweenSamples(reverse, 1, 1, 'reverse loop fill');
	await page.emulateMedia({ reducedMotion: 'reduce' });
	const reduced = await progressFrames(cell, 350);
	assert(
		new Set(reduced.map(([position]) => position.target)).size > 1,
		'reduced motion still receives feedback'
	);
	assert(
		reduced.every((frame) => frame.every(({ paint, target }) => Math.abs(paint - target) < 0.001)),
		'reduced motion always paints the exact sampled fills'
	);
	await page.emulateMedia({ reducedMotion: null });
	await video({ kind: 'Speed', speed: 1 });
	await video({ kind: 'Loop', looping: false });
	await repeat.waitFor({ state: 'detached' });
	await cell.getByRole('img', { name: 'Loop enabled' }).waitFor({ state: 'detached' });
	assert(await position.isVisible());
	await grid.getByRole('button', { name: 'Trigger Stop All', exact: true }).click();
	const playing = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column;
	await wait(playing, (id) => id === null);
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const parameters = nodes
		.find((node) => node.uuid === owner.media)
		.children.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	const playAtLoad = parameters.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters/matrix_play_at_load');
	assert(playAtLoad);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: label, exact: true })
		.click();
	await page
		.locator(`.parameter-inspector[data-node-id="${playAtLoad.node_id}"]`)
		.getByRole('checkbox')
		.check();
	const loadSetting = async () =>
		(await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes.find(
			(node) => node.uuid === playAtLoad.uuid
		)?.data.param.value.Bool;
	await wait(loadSetting, (enabled) => enabled === true);
	assert.equal(
		await playing(),
		null,
		'authoring Play at Load does not trigger an immediate launch'
	);
	const file = path.join(directory, 'play-at-load.mapgyver');
	assert((await post('/api/ui/project-save', { path: file })).ok);
	const loaded = await post('/api/ui/project-load', { path: file });
	assert.equal(loaded.path, file, JSON.stringify(loaded));
	assert.equal(await loadSetting(), true, 'the saved Matrix retains Play at Load');
	await wait(playing, (id) => id === column.id);
	console.log(
		'Matrix Video fills paint exact pauses, animate between samples in both directions, snap at loop wrap, respect reduced motion, and preserve scrollbar fit and Play at Load'
	);
} finally {
	try {
		await native?.close();
	} finally {
		assert.equal(path.dirname(directory), path.resolve(tmpdir()));
		assert(path.basename(directory).startsWith('mapgyver-matrix-video-progress-'));
		await rm(directory, { recursive: true, force: true });
	}
}
