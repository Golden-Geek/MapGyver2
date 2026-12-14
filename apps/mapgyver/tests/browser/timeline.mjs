import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { videoFile } from './video-file-fixture.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';

const directory = await mkdtemp(path.resolve('target/timeline-editor-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	const rejected = observeRejectedRequests(page, () => 'Sequence authoring');
	await page.goto(host.base);
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp('^' + label + '$') });
	await tab('Medias').click();
	const media = page.getByRole('region', { name: 'Medias', exact: true });
	await media.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Compositing', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Sequence', exact: true }).click();
	await media.getByRole('button', { name: 'Sequence', exact: true }).click();
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	await inspector.locator('.inspector-header').getByText('Sequence', { exact: true }).waitFor();
	await inspector
		.locator('.inspector-content')
		.getByText('Channels', { exact: true })
		.first()
		.waitFor();
	for (const label of [
		'Sequence transport',
		'Current time',
		'Visible time range',
		'Sequence playhead'
	]) {
		assert.equal(await inspector.locator(`[aria-label="${label}"]`).count(), 0, label);
	}
	let token;
	token = (await post('/api/ui/session', {})).token;
	async function expectRate(expected) {
		const deadline = Date.now() + 5000;
		while (true) {
			const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
			const seq = nodes.find((n) => n.node_type === 'golden.timeline.sequence');
			if (
				nodes.find((n) => seq.children.includes(n.node_id) && n.decl_id === 'fps')?.data.param.value
					.Int === expected
			)
				return;
			assert.ok(Date.now() < deadline, 'Inspector FPS edit did not reach the engine');
			await new Promise((resolve) => setTimeout(resolve, 30));
		}
	}
	const fpsField = inspector
		.locator('.parameter-inspector')
		.filter({ has: page.getByText('FPS', { exact: true }) })
		.locator('input.number-field');
	await inspector.getByText('Timeline', { exact: true }).first().waitFor();
	if (!(await fpsField.isVisible()))
		await inspector.getByText('Timeline', { exact: true }).first().click();
	await fpsField.waitFor();
	assert.equal(Number(await fpsField.inputValue()), 60);
	assert.equal(await fpsField.getAttribute('step'), '1');
	assert.equal(
		await inspector
			.locator('.parameter-inspector')
			.filter({ has: page.getByText('FPS', { exact: true }) })
			.getByRole('slider')
			.count(),
		0
	);
	await fpsField.fill('1001');
	await fpsField.press('Enter');
	await expectRate(60);
	await fpsField.fill('25');
	await fpsField.press('Enter');
	await expectRate(25);
	await fpsField.fill('60');
	await fpsField.press('Enter');
	await expectRate(60);
	assert.equal(await inspector.getByText('Preview Position', { exact: true }).count(), 0);
	assert.equal(await inspector.getByText('Cancel Position Preview', { exact: true }).count(), 0);
	if (process.env.MAPGYVER_SEQUENCE_INSPECTOR_SCREENSHOT)
		await inspector.screenshot({ path: process.env.MAPGYVER_SEQUENCE_INSPECTOR_SCREENSHOT });
	await tab('Sequence Editor').click();
	const editor = page.locator('[data-panel-id="timeline"]');
	const seek = editor.getByRole('slider', { name: 'Sequence playhead' });
	const overview = editor.getByRole('slider', { name: 'Visible time range' });
	const clock = editor.locator('[aria-label="Current time"]');
	assert.ok(await clock.evaluate((n) => parseFloat(getComputedStyle(n).fontSize) >= 20));
	const transport = editor.getByRole('group', { name: 'Sequence transport' });
	const corner = await transport.boundingBox();
	if (process.env.MAPGYVER_TRANSPORT_SCREENSHOT)
		await transport.screenshot({ path: process.env.MAPGYVER_TRANSPORT_SCREENSHOT });
	const seekStrip = await overview.boundingBox();
	assert.ok(
		corner.x + corner.width <= seekStrip.x + 1 && corner.y < seekStrip.y + seekStrip.height
	);
	const frame = editor.locator('[aria-label="Current frame"]');
	assert.ok(
		Math.abs(
			(await frame.boundingBox()).y +
				(await frame.boundingBox()).height / 2 -
				((await clock.boundingBox()).y + (await clock.boundingBox()).height / 2)
		) < 2
	);
	const total = editor.getByRole('button', { name: 'Total time' });
	const timeEquals = async (label, text) =>
		editor.getByRole('button', { name: label }).filter({ hasText: text }).waitFor();
	const editTime = async (label, text) => {
		await editor.getByRole('button', { name: label }).dblclick();
		const input = editor.getByRole('textbox', { name: label });
		await input.fill(text);
		await input.press('Enter');
	};
	const dragTime = async (control, delta) => {
		const box = await control.boundingBox();
		await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
		await page.mouse.down();
		await page.mouse.move(box.x + box.width / 2 + delta, box.y + box.height / 2, { steps: 5 });
		await page.mouse.up();
	};
	await timeEquals('Current time', '00:00:00.000');
	const originalWidths = [(await clock.boundingBox()).width, (await total.boundingBox()).width];
	assert.equal(await total.innerText(), '00:00:30.000');
	await editTime('Current time', '.5');
	await timeEquals('Current time', '00:00:00.500');
	await dragTime(clock, 30);
	await timeEquals('Current time', '00:00:00.667');
	await dragTime(total, 30);
	await timeEquals('Total time', '00:00:30.167');
	await editTime('Total time', '5:');
	await timeEquals('Total time', '00:05:00.000');
	assert.deepEqual(
		[(await clock.boundingBox()).width, (await total.boundingBox()).width],
		originalWidths
	);
	await editTime('Total time', '30');
	await timeEquals('Total time', '00:00:30.000');
	await editor.getByRole('button', { name: 'Stop', exact: true }).click();
	await timeEquals('Current time', '00:00:00.000');
	for (const label of ['Loop', 'Magnet']) {
		const toggle = editor.getByRole('button', { name: label, exact: true });
		assert.equal(await toggle.locator('svg, img').count(), 1);
		const initial = await toggle.getAttribute('aria-pressed');
		await toggle.click();
		await editor
			.locator('[aria-label="' + label + '"][aria-pressed="' + (initial === 'false') + '"]')
			.waitFor();
		if (label === 'Magnet') {
			assert.equal(initial, 'true');
			assert.equal(
				await toggle.locator('img').evaluate((node) => getComputedStyle(node).filter),
				'grayscale(1)'
			);
		}
		await toggle.click();
		await editor.locator('[aria-label="' + label + '"][aria-pressed="' + initial + '"]').waitFor();
		if (label === 'Magnet')
			assert.equal(
				await toggle.locator('img').evaluate((node) => getComputedStyle(node).filter),
				'none'
			);
	}
	const play = editor.getByRole('button', { name: 'Play', exact: true });
	const pause = editor.getByRole('button', { name: 'Pause', exact: true });
	const stop = editor.getByRole('button', { name: 'Stop', exact: true });
	const playheadPosition = async () => Number(await seek.getAttribute('aria-valuenow'));
	const waitForPlayhead = (position, within) =>
		page.waitForFunction(
			([position, within]) =>
				Math.abs(
					Number(
						document
							.querySelector('[aria-label="Sequence playhead"]')
							?.getAttribute('aria-valuenow')
					) - position
				) < within,
			[position, within]
		);
	const scrubRuler = await seek.boundingBox();
	await play.click();
	await pause.waitFor();
	await page.mouse.move(
		scrubRuler.x + scrubRuler.width * 0.3,
		scrubRuler.y + scrubRuler.height / 2
	);
	await page.mouse.down();
	await play.waitFor();
	await waitForPlayhead(9000, 100);
	await page.mouse.move(
		scrubRuler.x + scrubRuler.width * 0.4,
		scrubRuler.y + scrubRuler.height / 2
	);
	await waitForPlayhead(12000, 100);
	const held = await playheadPosition();
	await new Promise((resolve) => setTimeout(resolve, 200));
	assert.equal(await playheadPosition(), held);
	await page.mouse.up();
	await pause.waitFor();
	await page.waitForFunction(
		(held) =>
			Number(
				document.querySelector('[aria-label="Sequence playhead"]')?.getAttribute('aria-valuenow')
			) >
			held + 100,
		held
	);

	const scrubClock = await clock.boundingBox();
	await page.mouse.move(scrubClock.x + scrubClock.width / 2, scrubClock.y + scrubClock.height / 2);
	await page.mouse.down();
	await play.waitFor();
	const heldClock = await playheadPosition();
	await new Promise((resolve) => setTimeout(resolve, 200));
	assert.equal(await playheadPosition(), heldClock);
	await page.mouse.up();
	await pause.waitFor();

	await page.mouse.down();
	await play.waitFor();
	const clockDragStart = await playheadPosition();
	await page.mouse.move(
		scrubClock.x + scrubClock.width / 2 + 30,
		scrubClock.y + scrubClock.height / 2
	);
	await waitForPlayhead(clockDragStart + 1000 / 6, 34);
	await page.mouse.up();
	await pause.waitFor();
	await clock.dblclick();
	await editor.getByRole('textbox', { name: 'Current time' }).press('Escape');
	const beforeResume = await playheadPosition();
	await page.waitForFunction(
		(before) =>
			Number(
				document.querySelector('[aria-label="Sequence playhead"]')?.getAttribute('aria-valuenow')
			) >
			before + 100,
		beforeResume
	);
	await stop.click();
	await timeEquals('Current time', '00:00:00.000');

	await page.mouse.move(
		scrubRuler.x + scrubRuler.width * 0.3,
		scrubRuler.y + scrubRuler.height / 2
	);
	await page.mouse.down();
	await page.mouse.up();
	await waitForPlayhead(9000, 100);
	await play.waitFor();
	await stop.click();
	await timeEquals('Current time', '00:00:00.000');
	console.log(
		'Sequence transport holds during scrubbing, resumes on release, and dims Magnet when off'
	);

	await seek.focus();
	await seek.press('ArrowRight');
	await page.waitForFunction(
		() =>
			Number(
				document
					.querySelector('[data-panel-id="timeline"] [aria-label="Sequence playhead"]')
					?.getAttribute('aria-valuenow')
			) > 0
	);
	await editor.getByRole('button', { name: 'Stop', exact: true }).click();
	async function addLayer(editor, label) {
		await editor
			.getByRole('group', { name: 'Add layer', exact: true })
			.getByRole('button', { name: 'Add child item' })
			.click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
	}
	await addLayer(editor, 'Media Layer');
	await editor.getByRole('button', { name: 'Media Layer', exact: true }).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Add Media Block', exact: true }).click();
	async function finishRename(field, value) {
		const name = editor.getByRole('textbox', { name: field, exact: true });
		await name.fill(value);
		await name.press('Enter');
		await editor.getByRole('button', { name: value, exact: true }).waitFor();
	}
	async function renameLabel(control, field, value) {
		await control.dblclick();
		await finishRename(field, value);
	}
	const block = editor.getByRole('group', { name: 'Media Block', exact: true });
	await block.waitFor();
	const body = block.getByRole('button', { name: 'Media Block', exact: true });
	await body.locator('[data-block-label]').dblclick();
	assert.equal(await editor.getByRole('textbox', { name: 'Block name', exact: true }).count(), 0);
	await body.press('F2');
	await finishRename('Block name', 'Clip');
	await editor.getByRole('button', { name: 'Clip', exact: true }).press('F2');
	await finishRename('Block name', 'Media Block');
	const bounds = await body.boundingBox();
	await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
	await page.mouse.down();
	await page.mouse.move(bounds.x + bounds.width / 2 + 84, bounds.y + bounds.height / 2, {
		steps: 5
	});
	await page.mouse.up();
	await page.waitForFunction(
		(x) =>
			(document.querySelector('[data-panel-id="timeline"] .track .block')?.getBoundingClientRect()
				.x ?? 0) >
			x + 40,
		bounds.x
	);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await page.waitForFunction(
		(x) =>
			Math.abs(
				(document.querySelector('[data-panel-id="timeline"] .track .block')?.getBoundingClientRect()
					.x ?? 0) - x
			) < 3,
		bounds.x
	);
	const trim = await block.getByRole('button', { name: 'Trim end', exact: true }).boundingBox();
	await page.mouse.move(trim.x + trim.width / 2, trim.y + trim.height / 2);
	await page.mouse.down();
	await page.mouse.move(trim.x + 65, trim.y + trim.height / 2, { steps: 4 });
	await page.mouse.up();
	await page.waitForFunction(
		(before) =>
			document.querySelector('[data-panel-id="timeline"] .track .block').getBoundingClientRect()
				.width >
			before + 40,
		bounds.width
	);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await page.waitForFunction(
		(before) =>
			Math.abs(
				document.querySelector('[data-panel-id="timeline"] .track .block').getBoundingClientRect()
					.width - before
			) < 4,
		bounds.width
	);
	for (const [edge, direction] of [
		['in', 1],
		['out', -1]
	]) {
		const fade = block.getByRole('button', { name: 'Fade ' + edge, exact: true });
		const circle = fade.locator('.fade-grip circle');
		const handle = await fade.boundingBox();
		const x = handle.x + handle.width / 2;
		const y = handle.y + handle.height / 2;
		await page.mouse.move(x, y);
		assert.equal(await fade.evaluate((node) => getComputedStyle(node).cursor), 'ew-resize');
		assert.equal(await circle.evaluate((node) => getComputedStyle(node).fill), 'rgb(255, 227, 77)');
		assert.deepEqual(
			await fade.evaluate((node) => {
				const style = getComputedStyle(node);
				return [style.backgroundColor, style.outlineStyle];
			}),
			['rgba(0, 0, 0, 0)', 'none'],
			'Hover highlights the circle without a visible hit box'
		);
		await page.mouse.down();
		await page.mouse.move(x + direction * 8, y, { steps: 4 });
		const line = block.locator(`[data-fade="${edge}"]`);
		await line.waitFor();
		const center = await circle.evaluate((node) =>
			new DOMPoint(node.cx.baseVal.value, node.cy.baseVal.value)
				.matrixTransform(node.getScreenCTM())
				.toJSON()
		);
		const end = await line.evaluate((node) =>
			new DOMPoint(node.x2.baseVal.value, node.y2.baseVal.value)
				.matrixTransform(node.getScreenCTM())
				.toJSON()
		);
		assert.ok(
			Math.hypot(center.x - end.x, center.y - end.y) < 1,
			'Fade line meets the grip center'
		);
		await page.mouse.up();
		await line.waitFor();
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await line.waitFor({ state: 'detached' });
	}
	const parked = await seek.getAttribute('aria-valuenow');
	const ruler = await seek.boundingBox();
	const nav = await overview.boundingBox();
	assert.ok(nav.y + nav.height <= ruler.y + 1);
	const dragRange = async (control, left, right) => {
		const b = await control.boundingBox();
		await page.mouse.move(b.x + left * b.width, b.y + b.height / 2);
		await page.mouse.down({ button: 'right' });
		await page.mouse.move(b.x + right * b.width, b.y + b.height / 2, { steps: 6 });
		await control.locator('.selection').waitFor();
		await page.mouse.up({ button: 'right' });
	};
	const rangeIs = async (start, end) =>
		page.waitForFunction(
			([start, end]) => {
				const value = document
					.querySelector('[aria-label="Visible time range"]')
					?.getAttribute('aria-valuetext')
					?.replace(' milliseconds', '')
					?.split(' to ')
					?.map(Number);
				return value && Math.abs(value[0] - start) < 65 && Math.abs(value[1] - end) < 65;
			},
			[start, end]
		);
	for (const bar of [overview, seek]) {
		const box = await bar.boundingBox();
		await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
		await page.mouse.wheel(0, -300);
		await rangeIs(7500, 22500);
		await page.keyboard.down('Shift');
		try {
			await page.mouse.wheel(0, box.width / 5);
			await rangeIs(10500, 25500);
			await page.mouse.wheel(0, -box.width / 5);
			await rangeIs(7500, 22500);
		} finally {
			await page.keyboard.up('Shift');
		}
		await page.mouse.wheel(0, 300);
		await rangeIs(0, 30000);
		assert.equal(await seek.getAttribute('aria-valuenow'), parked);
	}
	await dragRange(overview, 0.75, 0.25);
	await rangeIs(7500, 22500);
	await dragRange(seek, 0.25, 0.75);
	await rangeIs(11250, 18750);
	assert.equal(await seek.getAttribute('aria-valuenow'), parked);
	await overview.click({ button: 'right' });
	await rangeIs(0, 30000);
	await dragRange(overview, 0.25, 0.75);
	await rangeIs(7500, 22500);
	await overview.dblclick();
	await rangeIs(0, 30000);
	// Wait for the final full-view frame before starting a new gesture.
	await page.waitForFunction(
		() =>
			document.querySelector('[aria-label="Visible time range"]').getAttribute('aria-valuenow') ===
			'0'
	);
	const grabX = nav.x + nav.width / 2,
		grabY = nav.y + nav.height / 2;
	await page.mouse.move(grabX, grabY);
	await page.mouse.down();
	await page.mouse.move(grabX, grabY + 90, { steps: 6 });
	await page.mouse.up();
	const rect = overview.locator('.window');
	assert.ok(Math.abs((await rect.boundingBox()).width - nav.width / 2) < 2);
	const playheadNear = (time) =>
		page.waitForFunction((expected) => {
			const value = document
				.querySelector('[data-panel-id="timeline"] [aria-label="Sequence playhead"]')
				?.getAttribute('aria-valuenow');
			return value != null && Math.abs(Number(value) - expected) < 100;
		}, time);
	assert.equal(await seek.getAttribute('aria-valuenow'), parked);
	const beforePan = await rect.boundingBox();
	await page.mouse.move(grabX, grabY);
	await page.mouse.down();
	await page.mouse.move(grabX + 60, grabY, { steps: 4 });
	await page.mouse.up();
	const afterPan = await rect.boundingBox();
	assert.ok(
		Math.abs(afterPan.x - beforePan.x - 60) < 2 && Math.abs(afterPan.width - beforePan.width) < 2
	);
	assert.equal(await seek.getAttribute('aria-valuenow'), parked);
	await page.mouse.down();
	await page.mouse.move(grabX, grabY, { steps: 4 });
	await page.mouse.up();
	assert.ok(Math.abs((await rect.boundingBox()).x - beforePan.x) < 2);
	assert.equal(await seek.getAttribute('aria-valuenow'), parked);
	await seek.click({ position: { x: 120, y: 8 } });
	const cueTime = 7500 + (15000 * 120) / ruler.width;
	await playheadNear(cueTime);
	const cueBar = editor.getByRole('button', { name: 'Cue bar insertion area' });
	await cueBar.dblclick({ position: { x: 165, y: 7 } });
	const cue = editor.getByRole('button', { name: 'Opening cue', exact: true });
	await renameLabel(
		editor.getByRole('button', { name: 'Cue', exact: true }),
		'Cue name',
		'Opening cue'
	);
	const originalCue = await cue.boundingBox();
	assert.ok(
		await cue.evaluate((element) => {
			const style = getComputedStyle(element);
			return parseFloat(style.borderRadius) >= 5 && style.boxShadow !== 'none';
		})
	);
	await page.mouse.move(originalCue.x + 5, originalCue.y + 8);
	await page.mouse.down();
	await page.mouse.move(originalCue.x + 60, originalCue.y + 8, { steps: 6 });
	const sample = await cue.evaluateHandle((element) => {
		const positions = [];
		const observer = new MutationObserver(() => positions.push(element.style.left));
		observer.observe(element, { attributeFilter: ['style'] });
		return { observer, positions, landing: element.style.left };
	});
	await page.mouse.up();
	try {
		const deadline = Date.now() + 5000;
		while (true) {
			const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
			const moved = nodes.find(
				(n) => n.node_type === 'golden.timeline.cue' && n.meta.label === 'Opening cue'
			);
			assert.ok(moved, 'Expected a cue authored through the Timeline ruler');
			const manager = nodes.find((n) => n.children?.includes(moved.node_id));
			assert.equal(manager.node_type, 'golden.timeline.cues');
			assert.equal(manager.meta.label, 'Cues');
			const time = nodes.find((n) => moved.children.includes(n.node_id) && n.decl_id === 'time_ms')
				.data.param.value.Float;
			if (time > 7500 + (15000 * 190) / ruler.width) break;
			assert.ok(Date.now() < deadline, 'cue move did not reach the engine');
			await new Promise((resolve) => setTimeout(resolve, 30));
		}
		assert.ok(
			await sample.evaluate(({ positions, landing }) =>
				positions.every((value) => Math.abs(parseFloat(value) - parseFloat(landing)) < 0.01)
			)
		);
	} finally {
		await sample.evaluate(({ observer }) => observer.disconnect());
		await sample.dispose();
	}
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await page.waitForFunction(
		(x) =>
			Math.abs(document.querySelector('[aria-label="Opening cue"]').getBoundingClientRect().x - x) <
			2,
		originalCue.x
	);
	await playheadNear(cueTime);
	await editor.getByRole('button', { name: 'Stop', exact: true }).click();
	await playheadNear(0);
	await editor.getByRole('button', { name: 'Next cue', exact: true }).click();
	await playheadNear(7500 + (15000 * 165) / ruler.width);
	await editor.getByRole('button', { name: 'Play', exact: true }).click();
	await editor.getByRole('button', { name: 'Pause', exact: true }).click();
	await editor.getByRole('button', { name: 'Play', exact: true }).waitFor();
	await addLayer(editor, 'Layer Group');
	const groupLabel = editor.getByRole('button', { name: 'Layer Group', exact: true });
	const groupRow = editor
		.locator('.row')
		.filter({ has: page.getByRole('button', { name: 'Layer Group', exact: true }) });
	await groupRow.locator('.label').click({ position: { x: 120, y: 13 } });
	assert.equal(await groupLabel.getAttribute('aria-current'), 'true');
	await addLayer(editor, 'Audio Layer');
	const audio = editor.getByRole('button', { name: 'Audio Layer', exact: true });
	await audio.waitFor();
	const groupChildren = groupRow.locator('xpath=following-sibling::*[1]');
	const groupPanel = groupRow.locator('xpath=..').locator(':scope > .group-panel');
	await groupPanel.waitFor();
	const expectGroupWrap = () =>
		groupPanel.evaluate((panel) => {
			const bounds = panel.getBoundingClientRect();
			const group = panel.parentElement.getBoundingClientRect();
			const label = panel.parentElement.querySelector('.label').getBoundingClientRect();
			return (
				Math.abs(bounds.top - group.top - 1) < 0.5 &&
				Math.abs(bounds.bottom - group.bottom + 1) < 0.5 &&
				Math.abs(bounds.right - label.right) < 0.5 &&
				parseFloat(getComputedStyle(panel).borderBottomRightRadius) >= 5
			);
		});
	assert.ok(await expectGroupWrap());
	const groupNameBox = await groupLabel.boundingBox();
	const groupAddBox = await groupRow.getByRole('button', { name: 'Add child item' }).boundingBox();
	assert.ok(
		Math.abs(groupNameBox.y + groupNameBox.height / 2 - groupAddBox.y - groupAddBox.height / 2) < 3
	);
	await groupLabel.click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Watch in Inspector', exact: true }).waitFor();
	await page.keyboard.press('Escape');
	const { nodes: groupNodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const groupNode = groupNodes.find((n) => n.node_type === 'golden.timeline.group');
	await intent({
		kind: 'patchMeta',
		node: groupNode.node_id,
		patch: {
			presentation: { ...groupNode.meta.presentation, color: { r: 0.2, g: 0.7, b: 0.5, a: 1 } }
		}
	});
	await page.waitForFunction(() => {
		const panel = document.querySelector('[data-panel-id="timeline"] .group-panel');
		return (
			panel && /51, 17[89], 128/.test(getComputedStyle(panel).getPropertyValue('--group-color'))
		);
	});
	const layerLabel = editor.getByRole('button', { name: 'Media Layer', exact: true });
	const groupDrop = groupRow.locator('.label');
	const groupHeight = (await groupDrop.boundingBox()).height;
	await layerLabel.dragTo(groupDrop, { targetPosition: { x: 50, y: groupHeight / 2 } });
	await groupChildren.getByRole('button', { name: 'Media Layer', exact: true }).waitFor();
	assert.ok(await expectGroupWrap());
	const wrap = await groupPanel.boundingBox();
	const groupTrack = await groupRow.locator('.track').boundingBox();
	const nestedCards = groupChildren.locator('.row > .label');
	assert.equal(await nestedCards.count(), 2);
	for (const card of await nestedCards.all()) {
		const bounds = await card.boundingBox();
		assert.ok(bounds.x >= wrap.x + 8 && bounds.x + bounds.width <= wrap.x + wrap.width - 5);
		assert.ok(bounds.y >= wrap.y && bounds.y + bounds.height <= wrap.y + wrap.height - 4);
		assert.notEqual(await card.evaluate((element) => getComputedStyle(element).boxShadow), 'none');
		assert.equal((await card.locator('xpath=..').locator('.track').boundingBox()).x, groupTrack.x);
	}
	const audioCard = nestedCards.filter({ has: page.getByRole('button', { name: 'Audio Layer' }) });
	const audioName = await audio.boundingBox();
	const audioAdd = await audioCard.getByRole('button', { name: 'Add child item' }).boundingBox();
	assert.ok(Math.abs(audioAdd.y + audioAdd.height / 2 - audioName.y - audioName.height / 2) < 3);
	const cardFill = () =>
		audioCard.evaluate(async (card) => {
			await Promise.all(card.getAnimations().map((animation) => animation.finished));
			return getComputedStyle(card).backgroundColor;
		});
	await page.mouse.move(0, 0);
	const restFill = await cardFill();
	await audioCard.hover({ position: { x: 90, y: 40 } });
	assert.notEqual(await cardFill(), restFill);
	await page.mouse.move(0, 0);
	assert.equal(await cardFill(), restFill);
	await audioCard.click({ position: { x: 90, y: 40 } });
	assert.equal(await audio.getAttribute('aria-current'), 'true');
	await inspector.locator('.inspector-header').getByText('Audio Layer', { exact: true }).waitFor();
	assert.ok(
		await audioCard.evaluate((card) => {
			const theme = document.createElement('span');
			theme.style.color = 'var(--gc-color-selection)';
			card.append(theme);
			const style = getComputedStyle(card);
			const outlined =
				style.outlineStyle === 'solid' && style.outlineColor === getComputedStyle(theme).color;
			theme.remove();
			return outlined;
		})
	);
	if (process.env.MAPGYVER_SEQUENCE_GROUP_SCREENSHOT)
		await editor.screenshot({ path: process.env.MAPGYVER_SEQUENCE_GROUP_SCREENSHOT });
	await layerLabel.dragTo(groupDrop, { targetPosition: { x: 50, y: 2 } });
	await groupChildren
		.getByRole('button', { name: 'Media Layer', exact: true })
		.waitFor({ state: 'detached' });
	assert.equal(
		await editor
			.locator('.row')
			.first()
			.getByRole('button', { name: 'Media Layer', exact: true })
			.count(),
		1
	);
	const collapsedGroup = async () => {
		await groupChildren.locator('xpath=self::*[@inert]').waitFor({ state: 'attached' });
		await page.waitForFunction(() => {
			const group = document.querySelector('[data-panel-id="timeline"] .group-children.closed');
			return group?.getBoundingClientRect().height <= 1;
		});
		assert.ok(await expectGroupWrap());
	};
	await groupRow.getByRole('button', { name: 'Compact row' }).click();
	assert.equal(await groupLabel.getAttribute('aria-current'), null);
	await collapsedGroup();
	await groupRow.getByRole('button', { name: 'Expand row' }).click();
	await audio.waitFor();
	const fold = editor.getByRole('button', { name: 'Collapse or expand group' });
	await fold.click();
	await collapsedGroup();
	await fold.click();
	await audio.waitFor();
	const row = editor.locator('.row').filter({
		has: page.getByRole('button', { name: 'Audio Layer', exact: true })
	});
	const initialHeight = (await row.boundingBox()).height;
	await row.getByRole('button', { name: 'Compact row' }).click();
	await row.locator('[aria-label="Expand row"]').waitFor();
	await page.waitForFunction(() => {
		const compact = document.querySelector('[data-panel-id="timeline"] .row.mini');
		return compact?.getBoundingClientRect().height <= 28.5;
	});

	await row.getByRole('button', { name: 'Expand row' }).click();
	await page.waitForFunction((initial) => {
		const row = document.querySelector('[aria-label="Resize Audio Layer"]')?.closest('.row');
		return row && Math.abs(row.getBoundingClientRect().height - initial) < 0.01;
	}, initialHeight);
	const divider = row.getByRole('separator');
	const edge = await divider.boundingBox();
	const expectDividerOpacity = (opacity) =>
		page.waitForFunction(
			(expected) =>
				Number(
					getComputedStyle(document.querySelector('[aria-label="Resize Audio Layer"]'), '::after')
						.opacity
				) === expected,
			opacity
		);
	await page.mouse.move(edge.x + 8, edge.y - 8);
	await expectDividerOpacity(0);
	const hoverTransitions = await divider.evaluateHandle((element) => {
		const transitions = [];
		function onTransition(event) {
			if (event.pseudoElement === '::after' && event.propertyName === 'opacity')
				transitions.push(getComputedStyle(element, '::after').opacity);
		}
		element.addEventListener('transitionrun', onTransition);
		return {
			transitions,
			disconnect: () => element.removeEventListener('transitionrun', onTransition)
		};
	});
	await page.mouse.move(edge.x + 8, edge.y + 2);
	await expectDividerOpacity(1);
	assert.deepEqual(await divider.boundingBox(), edge);
	await page.mouse.move(edge.x + 8, edge.y - 8);
	await expectDividerOpacity(0);
	assert.equal(
		await hoverTransitions.evaluate(({ transitions, disconnect }) => {
			disconnect();
			return transitions.length;
		}),
		2
	);
	await hoverTransitions.dispose();
	await page.mouse.move(edge.x + 8, edge.y + 2);
	await page.mouse.down();
	await page.mouse.move(edge.x + 8, edge.y + 30);
	await page.mouse.up();
	assert.ok((await row.boundingBox()).height > initialHeight + 20);
	const enabled = row.getByRole('switch');
	await enabled.click();
	await row.locator('[role="switch"][aria-checked="false"]').waitFor();
	await enabled.click();
	await audio.dblclick();
	const name = editor.getByRole('textbox', { name: 'Layer name' });
	await name.fill('Backing track');
	await name.press('Enter');
	await editor.getByRole('button', { name: 'Backing track', exact: true }).waitFor();
	await addLayer(editor, 'Trigger Layer');
	const triggerLane = editor.getByRole('group', { name: 'Trigger lane', exact: true });
	await triggerLane
		.getByRole('button', { name: 'Trigger lane insertion area' })
		.dblclick({ position: { x: 90, y: 8 } });
	const marker = triggerLane.getByRole('button', { name: 'Timed Trigger', exact: true });
	await marker.waitFor();
	const pole = marker.locator('.pole'),
		flag = marker.locator('.flag-label');
	const triggerRow = editor
		.locator('.row')
		.filter({ has: page.getByRole('group', { name: 'Trigger lane' }) });
	const resize = triggerRow.getByRole('separator');
	await resize.focus();
	await resize.press('ArrowDown');
	await resize.press('ArrowDown');
	await page.waitForFunction(() => {
		const row = document.querySelector('[aria-label="Resize Trigger Layer"]')?.closest('.row');
		return row && Math.abs(row.getBoundingClientRect().height - parseFloat(row.style.height)) < 0.1;
	});
	const trackBounds = await triggerLane.boundingBox(),
		poleBounds = await pole.boundingBox(),
		from = await flag.boundingBox();
	assert.ok(
		Math.abs(trackBounds.height - poleBounds.height) < 2 && from.height < trackBounds.height / 2
	);
	assert.ok(await flag.evaluate((el) => parseFloat(getComputedStyle(el).borderTopRightRadius) > 3));
	const dx = 62,
		dy = 19;
	await page.mouse.move(from.x + 9, from.y + 6);
	await page.mouse.down();
	await page.mouse.move(from.x + 9 + dx, from.y + 6 + dy, { steps: 6 });
	await page.mouse.up();
	await page.waitForFunction(({ x, y }) => {
		const flag = document
			.querySelector('[data-panel-id="timeline"] .flag-label')
			.getBoundingClientRect();
		return flag.x > x + 40 && flag.y > y + 10;
	}, from);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await page.waitForFunction(({ x, y }) => {
		const flag = document
			.querySelector('[data-panel-id="timeline"] .flag-label')
			.getBoundingClientRect();
		return Math.abs(flag.x - x) < 2 && Math.abs(flag.y - y) < 2;
	}, from);
	await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
	await page.waitForFunction(({ x, y }) => {
		const flag = document
			.querySelector('[data-panel-id="timeline"] .flag-label')
			.getBoundingClientRect();
		return flag.x > x + 40 && flag.y > y + 10;
	}, from);
	await renameLabel(flag, 'Trigger name', 'Pulse');
	await triggerLane
		.getByRole('button', { name: 'Pulse', exact: true })
		.locator('.flag-label')
		.click();
	const flagPosition = inspector
		.locator('.parameter-inspector')
		.filter({ has: page.getByText('Flag Position', { exact: true }) })
		.locator('input.number-field');
	await flagPosition.fill('.5');
	await flagPosition.press('Enter');
	const floatDeadline = Date.now() + 5000;
	while (true) {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const marker = nodes.find((n) => n.node_type === 'golden.timeline.trigger');
		const field = nodes.find((n) => marker.children.includes(n.node_id) && n.decl_id === 'flag_y');
		if (field?.data.param.value.Float === 0.5) break;
		assert.ok(Date.now() < floatDeadline, 'Inspector did not commit .5 as 0.5');
		await new Promise((resolve) => setTimeout(resolve, 30));
	}
	await addLayer(editor, 'Curve Layer');
	const canvas = editor.locator('.track canvas');
	await canvas.waitFor();
	assert.ok(
		await canvas.evaluate(
			(el) =>
				Math.abs(
					el.getBoundingClientRect().height - el.closest('.track').getBoundingClientRect().height
				) < 3
		)
	);

	async function post(route, payload) {
		const response = await fetch(host.base + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(payload)
		}).catch((cause) => {
			throw new Error(JSON.stringify({ route, payload, log: host.log().slice(-1800) }), { cause });
		});
		const result = await response.json();
		assert.ok(response.ok, JSON.stringify(result));
		return result;
	}
	async function intent(edit) {
		const ack = await post('/api/ui/intent', edit);
		assert.ok(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	}
	const edit = (payload, namespace = 'mapgyver.media') =>
		intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
	const keyPositions = async () => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		return nodes
			.filter((n) => n.node_type === 'animation_curve_key')
			.map(
				(k) =>
					nodes.find((n) => k.children.includes(n.node_id) && n.decl_id === 'position').data.param
						.value.Float
			);
	};
	const movieFile = await videoFile(directory, 'blocks.mp4', 'red', 'blue');
	const mediaLane = editor.locator('.source-drop-zone').first();
	const boundsMedia = await mediaLane.boundingBox();
	await mediaLane.click({ button: 'right', position: { x: 200, y: 15 } });
	await page.getByRole('menuitem', { name: 'Generators', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Solid Color', exact: true }).click();
	await mediaLane.getByRole('button', { name: 'Solid Color', exact: true }).waitFor();
	const clearTarget = editor.locator('.header .corner');
	await clearTarget.click({ position: { x: 2, y: 2 } });
	assert.equal(await mediaLane.locator('.block.selected').count(), 0);
	async function locateBlock(label) {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const block = nodes.find(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && n.meta.label === label
		);
		const child = (parent, key) =>
			nodes.find((n) => parent.children.includes(n.node_id) && n.decl_id === key);
		return {
			block,
			start: child(child(child(block, 'parameters'), 'parameters/timing'), 'start_ms'),
			length: child(child(child(block, 'parameters'), 'parameters/timing'), 'length_ms'),
			offset: child(child(child(block, 'parameters'), 'parameters/timing'), 'offset_ms'),
			nodes
		};
	}
	const colorBlock = await locateBlock('Solid Color');
	await mediaLane
		.getByRole('group', { name: 'Solid Color', exact: true })
		.locator('.filmstrip:not(.movie) img')
		.first()
		.waitFor();
	assert.ok(
		Math.abs(colorBlock.start.data.param.value.Float - (7500 + (15000 * 200) / boundsMedia.width)) <
			160
	);
	await intent({ kind: 'removeNode', node: colorBlock.block.node_id });
	await page.evaluate((path) => {
		window.isTauri = true;
		window.__TAURI_INTERNALS__ = {
			async invoke(command) {
				if (command !== 'open_file_dialog') return null;
				window.isTauri = false;
				return path;
			}
		};
	}, movieFile);
	await mediaLane.dblclick({ position: { x: 245, y: 20 } });
	const movieBlock = mediaLane.getByRole('group', { name: 'blocks', exact: true });
	await movieBlock.waitFor();
	const imported = await locateBlock('blocks');
	const source = imported.nodes.find(
		(n) => imported.block.children.includes(n.node_id) && n.node_type === 'mapgyver.media'
	);
	assert.ok(source);
	const movieDeadline = Date.now() + 10000;
	while (true) {
		const result = await edit({ kind: 'InspectSequenceBlock', block: imported.block.uuid });
		if (result.duration_ms === 4500) break;
		assert.ok(Date.now() < movieDeadline, JSON.stringify(result));
		await new Promise((resolve) => setTimeout(resolve, 70));
	}
	await page.waitForFunction(
		() => {
			const view = document.querySelector('[aria-label="Sequence playhead"]');
			const block = document.querySelector('.block[aria-label="blocks"]');
			if (!view || !block) return false;
			// This fixture has a 15-second viewport and a 4.5-second clip.
			return (
				Math.abs(block.getBoundingClientRect().width / view.getBoundingClientRect().width - 0.3) <
				0.01
			);
		},
		null,
		{ timeout: 10000 }
	);
	await intent({
		kind: 'setParam',
		node: imported.length.node_id,
		value: { Float: 12000 },
		behaviour: 'Append'
	});
	assert.equal((await locateBlock('blocks')).length.data.param.value.Float, 4500);
	const movieTimingIs = async (start, length, offset) => {
		const deadline = Date.now() + 5000;
		for (;;) {
			const current = await locateBlock('blocks');
			const actual = [current.start, current.length, current.offset].map(
				(child) => child.data.param.value.Float
			);
			const expected = [start, length, offset];
			if (actual.every((value, i) => Math.abs(value - expected[i]) < 0.00001)) return;
			assert.ok(Date.now() < deadline, JSON.stringify({ expected, actual }));
			await new Promise((resolve) => setTimeout(resolve, 25));
		}
	};
	const movieStart = imported.start.data.param.value.Float;
	const dragMovie = async (control, delta, atLimit) => {
		const box = await control.boundingBox();
		const x = box.x + box.width / 2;
		const y = box.y + box.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x + delta, y, { steps: 4 });
		const preview = await movieBlock.boundingBox();
		if (atLimit === 'source')
			assert.ok(
				Math.abs(preview.width / boundsMedia.width - 4500 / 15000) < 0.01,
				JSON.stringify({ preview, trackWidth: boundsMedia.width })
			);
		if (atLimit === 'sequence end')
			assert.ok(
				Math.abs(parseFloat(await movieBlock.evaluate((block) => block.style.left)) - 120) < 0.01
			);
		await page.mouse.up();
	};
	// A left extension must set source offset and length together, and stop on the source
	// in-point while the pointer is still down. The right edge stays at the same time.
	await intent({
		kind: 'setParam',
		node: imported.length.node_id,
		value: { Float: 3500 },
		behaviour: 'Append'
	});
	await intent({
		kind: 'setParam',
		node: imported.offset.node_id,
		value: { Float: 1000 },
		behaviour: 'Append'
	});
	await page.waitForFunction(() => {
		const block = document.querySelector('.block[aria-label="blocks"]');
		const ruler = document.querySelector('[aria-label="Sequence playhead"]');
		return (
			block &&
			ruler &&
			Math.abs(
				block.getBoundingClientRect().width / ruler.getBoundingClientRect().width - 3500 / 15000
			) < 0.01
		);
	});
	await dragMovie(
		movieBlock.getByRole('button', { name: 'Trim start', exact: true }),
		-500,
		'source'
	);
	await movieTimingIs(movieStart - 1000, 4500, 0);
	await intent({ kind: 'undo' });
	await movieTimingIs(movieStart, 3500, 1000);
	await intent({ kind: 'redo' });
	await movieTimingIs(movieStart - 1000, 4500, 0);
	await movieBlock.locator('.filmstrip.movie img').first().waitFor();
	await page.waitForFunction(() => {
		const block = document.querySelector('.block[aria-label="blocks"]');
		return block && Math.abs(parseFloat(block.style.width) - 30) < 0.01;
	});
	await dragMovie(movieBlock.getByRole('button', { name: 'Trim end', exact: true }), 170, 'source');
	await movieTimingIs(movieStart - 1000, 4500, 0);
	const movieBody = movieBlock.getByRole('button', { name: 'blocks', exact: true });
	await dragMovie(movieBody, 1000, 'sequence end');
	await movieTimingIs(30000 - 4500, 4500, 0);
	await intent({
		kind: 'setParam',
		node: imported.start.node_id,
		value: { Float: movieStart },
		behaviour: 'Append'
	});
	await page.waitForFunction(
		() => {
			const images = [
				...document.querySelectorAll('[data-panel-id="timeline"] .filmstrip img')
			].filter((i) => i.complete && i.naturalWidth);
			const canvas = document.createElement('canvas');
			canvas.width = 1;
			canvas.height = 1;
			const ctx = canvas.getContext('2d');
			const colors = images.map((img) => {
				ctx.drawImage(img, 0, 0, 1, 1);
				return [...ctx.getImageData(0, 0, 1, 1).data];
			});
			return (
				colors.some(([r, g, b]) => r > 150 && b < 80) &&
				colors.some(([r, g, b]) => b > 150 && r < 80)
			);
		},
		null,
		{ timeout: 20000 }
	);
	if (process.env.MAPGYVER_SEQUENCE_WORKBENCH_SCREENSHOT)
		await editor.screenshot({ path: process.env.MAPGYVER_SEQUENCE_WORKBENCH_SCREENSHOT });
	const film = movieBlock.locator('.filmstrip.movie');
	assert.equal(
		await film
			.locator('img')
			.first()
			.evaluate((img) => getComputedStyle(img).objectFit),
		'contain'
	);
	assert.equal(await movieBlock.locator('[data-block-label] img').count(), 1);
	assert.equal(await film.evaluate((node) => getComputedStyle(node, '::before').height), '3px');
	const shots = async () =>
		film.locator('img').evaluateAll((images) => images.map((img) => img.src));
	const originalShots = await shots();
	const unrelated = await locateBlock('Media Block');
	const unrelatedStart = unrelated.start.data.param.value.Float;
	await intent({
		kind: 'setParam',
		node: unrelated.start.node_id,
		value: { Float: unrelatedStart + 250 },
		behaviour: 'Append'
	});
	await page.waitForTimeout(420);
	const afterMove = new Set(await shots());
	assert.ok(
		originalShots.every((url) => afterMove.has(url)),
		'Other clip edits must not clear a decoded filmstrip'
	);
	await intent({
		kind: 'setParam',
		node: unrelated.start.node_id,
		value: { Float: unrelatedStart },
		behaviour: 'Append'
	});
	const movieRect = await movieBlock.boundingBox();
	const rulerRect = await seek.boundingBox();
	const thumbnailReply = async (route) =>
		route.request().postData()?.includes(source.uuid)
			? route.fulfill({ status: 204 })
			: route.continue();
	await page.route('**/browser-preview', thumbnailReply);
	const beforeZoom = await overview.getAttribute('aria-valuetext');
	await page.mouse.move(movieRect.x + movieRect.width / 2, rulerRect.y + rulerRect.height / 2);
	await page.mouse.wheel(0, -160);
	await page.waitForFunction(
		(before) =>
			document
				.querySelector('[aria-label="Visible time range"]')
				?.getAttribute('aria-valuetext') !== before,
		beforeZoom
	);
	await page.waitForTimeout(250);
	assert.ok(
		(await shots()).some((url) => originalShots.includes(url)),
		'Zoom must show cached frames while fresh requests cannot complete'
	);
	await page.unroute('**/browser-preview', thumbnailReply);
	await intent({ kind: 'removeNode', node: imported.block.node_id });
	const { nodes: rulerNodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const rulerSequence = rulerNodes.find((n) => n.node_type === 'golden.timeline.sequence');
	const durationParam = rulerNodes.find(
		(n) => rulerSequence.children.includes(n.node_id) && n.decl_id === 'duration_ms'
	);
	async function showDuration(ms) {
		await intent({
			kind: 'setParam',
			node: durationParam.node_id,
			value: { Float: ms },
			behaviour: 'Append'
		});
		await page.waitForFunction(
			(value) =>
				Number(
					document
						.querySelector('[data-panel-id="timeline"] [aria-label="Visible time range"]')
						.getAttribute('aria-valuemax')
				) === value,
			ms
		);
		await overview.press('Home');
		await rangeIs(0, ms);
	}
	const strip = editor.locator('.ruler');
	const minuteBadge = strip.locator('.major .minute-label').first();
	await showDuration(240000);
	const badgeColor = await minuteBadge.evaluate((el) => getComputedStyle(el).backgroundColor);
	assert.equal(
		badgeColor,
		await strip.locator('.minute').evaluate((el) => getComputedStyle(el).backgroundColor)
	);
	const secondTick = strip.locator('.tick:not(.major)').first();
	assert.notEqual(
		await secondTick.evaluate((el) => getComputedStyle(el, '::before').backgroundColor),
		await secondTick.evaluate((el) => getComputedStyle(el).color)
	);
	if (process.env.MAPGYVER_RULER_SCREENSHOT)
		await strip.screenshot({ path: process.env.MAPGYVER_RULER_SCREENSHOT });
	await showDuration(3600000);
	assert.notEqual(
		await minuteBadge.evaluate((el) => getComputedStyle(el).backgroundColor),
		badgeColor
	);
	await showDuration(30000);
	await page.mouse.move(grabX, grabY);
	await page.mouse.down();
	await page.mouse.move(grabX, grabY + 90, { steps: 6 });
	await page.mouse.up();
	await rangeIs(7500, 22500);
	const destination = rulerNodes.find((n) => n.node_type === 'golden.timeline.cue');
	const rulerCues = rulerNodes.find(
		(n) => rulerSequence.children.includes(n.node_id) && n.node_type === 'golden.timeline.cues'
	);
	const cueAction = rulerNodes.find(
		(n) => destination.children.includes(n.node_id) && n.decl_id === 'action'
	);
	await intent({
		kind: 'setParam',
		node: cueAction.node_id,
		value: { Enum: 'Pause' },
		behaviour: 'Append'
	});
	await intent({
		kind: 'createUserItem',
		parent: rulerCues.node_id,
		node_type: 'golden.timeline.cue',
		label: 'Return',
		initial_params: [
			{ decl_id: 'time_ms', value: { Float: 18000 } },
			{ decl_id: 'action', value: { Enum: 'Jump' } },
			{ decl_id: 'target', value: { Reference: { uuid: destination.uuid } } }
		]
	});
	const lane = strip.getByRole('group', { name: 'Cue bar', exact: true });
	await lane.locator('.pause svg').waitFor();
	await lane.locator('.jump svg').waitFor();
	assert.ok((await lane.boundingBox()).height > (await seek.boundingBox()).height);
	const connection = lane.locator('.jump-link.backward');
	await connection.waitFor();
	assert.equal(await connection.getAttribute('data-target'), destination.uuid);
	assert.ok((await connection.boundingBox()).width > 40);
	const expectArrow = (link, backward) =>
		link.evaluate((element, backward) => {
			const head = getComputedStyle(element, '::after');
			const bounds = element.getBoundingClientRect();
			const lane = element.parentElement.getBoundingClientRect();
			return (
				bounds.height >= 2 &&
				lane.bottom - bounds.bottom >= 4 &&
				parseFloat(head.borderTopWidth) >= 2 &&
				parseFloat(head.width) >= 6 &&
				(backward ? head.left : head.right) === '1px'
			);
		}, backward);
	assert.ok(await expectArrow(connection, true));
	assert.notEqual(
		await lane.locator('.pause').evaluate((n) => getComputedStyle(n).borderLeftColor),
		await lane.locator('.jump').evaluate((n) => getComputedStyle(n).borderLeftColor)
	);
	if (process.env.MAPGYVER_CUE_SCREENSHOT)
		await strip.screenshot({ path: process.env.MAPGYVER_CUE_SCREENSHOT });
	const jumpId = await connection.getAttribute('data-source');
	const { nodes: jumpNodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const jump = jumpNodes.find((n) => n.uuid === jumpId);
	const jumpTime = jumpNodes.find(
		(n) => jump.children.includes(n.node_id) && n.decl_id === 'time_ms'
	);
	await intent({
		kind: 'setParam',
		node: jumpTime.node_id,
		value: { Float: 9000 },
		behaviour: 'Append'
	});
	const forward = lane.locator('.jump-link:not(.backward)');
	await forward.waitFor();
	assert.ok(await expectArrow(forward, false));
	await lane.getByRole('button', { name: /^Return - Jump/ }).press('Enter');
	const targetField = inspector.locator('.parameter-inspector').filter({
		has: page.getByText('Jump to Cue', { exact: true })
	});
	await targetField.locator('button.picker-trigger').click();
	const picker = page.getByRole('dialog', { name: 'Select reference target', exact: true });
	await picker.getByRole('treeitem', { name: 'Cues', exact: true }).waitFor();
	await picker.getByRole('treeitem', { name: destination.meta.label, exact: true }).waitFor();
	assert.equal(await picker.getByRole('treeitem', { name: 'Root', exact: true }).count(), 0);
	await picker.getByRole('button', { name: 'Close', exact: true }).click();
	await intent({ kind: 'removeNode', node: jump.node_id });
	await intent({
		kind: 'setParam',
		node: cueAction.node_id,
		value: { Enum: 'Marker' },
		behaviour: 'Append'
	});
	await connection.waitFor({ state: 'detached' });
	const keysBefore = await keyPositions();
	const canvasBox = await canvas.boundingBox();
	await canvas.dblclick({ position: { x: canvasBox.width / 2, y: canvasBox.height / 2 } });
	const deadline = Date.now() + 5000;
	for (;;) {
		const keys = await keyPositions();
		if (keys.length === keysBefore.length + 1 && keys.some((x) => Math.abs(x - 15) < 0.15)) break;
		assert.ok(Date.now() < deadline, JSON.stringify({ keysBefore, keys }));
		await new Promise((resolve) => setTimeout(resolve, 30));
	}
	const curveRow = editor.locator('.row').filter({ has: page.locator('canvas') });
	await curveRow.getByRole('button', { name: 'Remove Curve Layer' }).click();
	await canvas.waitFor({ state: 'hidden' });
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await canvas.waitFor();
	const readCurve = async () => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const curve = nodes.find((n) => n.node_type === 'golden.timeline.curve');
		const field = (name) =>
			nodes.find((n) => curve.children.includes(n.node_id) && n.decl_id === name);
		return { value: field('value').data.param.value.Float, policy: field('seek_policy').node_id };
	};
	await intent({
		kind: 'setParam',
		node: (await readCurve()).policy,
		value: { Enum: 'OnCommit' },
		behaviour: 'Append'
	});
	await editor.getByRole('button', { name: 'Stop', exact: true }).click();
	await playheadNear(0);
	const baseline = (await readCurve()).value;
	const scrub = await seek.boundingBox();
	await page.mouse.move(scrub.x + scrub.width * 0.1, scrub.y + scrub.height / 2);
	await page.mouse.down();
	await page.mouse.move(scrub.x + scrub.width * 0.3, scrub.y + scrub.height / 2, { steps: 4 });
	await playheadNear(12000);
	assert.equal((await readCurve()).value, baseline);
	await page.mouse.up();
	const commitDeadline = Date.now() + 5000;
	while (Math.abs((await readCurve()).value - baseline) < 0.001) {
		assert.ok(
			Date.now() < commitDeadline,
			'Curve value should follow the committed ruler position'
		);
		await new Promise((resolve) => setTimeout(resolve, 30));
	}
	const label = 'Timeline Color';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'SolidColor', label });
	const setColor = (rgba) =>
		edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	await setColor([1, 0, 0, 1]);
	async function dropAt(fraction, copy) {
		await tab('Medias').click();
		const source = media
			.getByRole('treeitem', { name: label, exact: true })
			.first()
			.getByRole('button', { name: label, exact: true });
		await source.waitFor();
		const transfer = await page.evaluateHandle(() => new DataTransfer());
		try {
			await source.dispatchEvent('dragstart', { dataTransfer: transfer });
			await tab('Sequence Editor').click();
			const target = editor.locator('.track .source-drop-zone').first();
			const bounds = await target.boundingBox();
			const event = {
				dataTransfer: transfer,
				clientX: bounds.x + fraction * bounds.width,
				clientY: bounds.y + bounds.height / 2,
				altKey: copy
			};
			await target.dispatchEvent('dragenter', event);
			const hint = target.getByRole('status');
			const deadline = Date.now() + 5000;
			do {
				await target.dispatchEvent('dragover', event);
				if (await hint.isVisible()) break;
				assert.ok(Date.now() < deadline, 'Media layer did not accept the dragged media');
				await new Promise((resolve) => setTimeout(resolve, 35));
			} while (true);
			await target.dispatchEvent('drop', event);
			try {
				await editor
					.getByRole('group', { name: /^Timeline Color/ })
					.nth(copy ? 1 : 0)
					.waitFor();
			} catch (error) {
				throw new Error(JSON.stringify({ copy, editor: await editor.innerText(), rejected }), {
					cause: error
				});
			}
		} finally {
			await transfer.dispose();
		}
	}
	await dropAt(0.35, false);
	await dropAt(0.37, true);
	await setColor([0, 0, 1, 1]);
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const child = (parent, key) =>
		parent.children.map((id) => nodes.find((n) => n.node_id === id)).find((n) => n.decl_id === key);
	const dropped = nodes
		.filter(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && n.meta.label.startsWith(label)
		)
		.map((n) => child(child(child(n, 'parameters'), 'parameters/timing'), 'start_ms'))
		.sort((a, b) => a.data.param.value.Float - b.data.param.value.Float);
	const starts = dropped.map((n) => n.data.param.value.Float);
	assert.equal(starts.length, 2);
	assert.ok(starts[1] > starts[0] && starts[1] < starts[0] + 1000, JSON.stringify(starts));
	const timeline = nodes.find((n) => n.node_type === 'golden.timeline.sequence');
	const position = child(timeline, 'position_ms');
	await tab('Medias').click();
	await media.getByRole('button', { name: 'Sequence', exact: true }).click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Media Preview(?::|$)/ })
		.click();
	const samples = [
		[starts[0] + 1, [0, 0, 255]],
		[(starts[1] + starts[0] + 1000) / 2, [188, 0, 188]],
		[starts[0] + 1001, [255, 0, 0]]
	];
	const seekTo = (ms) =>
		intent({
			kind: 'setParam',
			node: position.node_id,
			value: { Float: ms },
			behaviour: 'Append'
		});
	const expectCenter = (selector, rgb) =>
		page.waitForFunction(
			({ selector, rgb }) => {
				const image = document.querySelector(selector);
				if (!image) return false;
				const pixel = image
					.getContext('2d')
					.getImageData(image.width >> 1, image.height >> 1, 1, 1).data;
				return rgb.every((value, i) => Math.abs(value - pixel[i]) < 16);
			},
			{ selector, rgb }
		);
	for (const [ms, rgb] of samples) {
		await seekTo(ms);
		await expectCenter(
			'[data-panel-id="media-preview"] canvas[data-preview-state="available"]',
			rgb
		);
	}
	const { snapshot } = await edit({ kind: 'InspectManager' });
	const final = snapshot.media.find((item) => item.media_kind === 'Sequence').channels[0].reference;
	const screenEdit = (payload) => edit(payload, 'mapgyver.screens');
	const {
		snapshot: {
			screens: [screen]
		}
	} = await screenEdit({ kind: 'InspectManager' });
	const [surface] = screen.surfaces;
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			enabled: true,
			target: {
				kind: 'Spout',
				sender: 'Timeline Test ' + process.pid,
				extent: { width: 160, height: 90 }
			}
		}
	});
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: final, calibration: 'Off' }
	});
	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: surface.label, exact: true })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Screen Warping(?::|$)/ })
		.click();
	const screenCanvas = '[aria-label="Screen view"] canvas[data-preview-state="available"]';
	for (const [ms, rgb] of samples) {
		await seekTo(ms);
		await expectCenter(screenCanvas, rgb);
	}
	await intent({
		kind: 'createUserItem',
		parent: child(timeline, 'cues').node_id,
		node_type: 'golden.timeline.cue',
		initial_params: [
			{ decl_id: 'time_ms', value: { Float: starts[0] + 1050 } },
			{ decl_id: 'action', value: { Enum: 'Pause' } }
		]
	});
	await seekTo(starts[0]);
	await expectCenter(screenCanvas, [0, 0, 255]);
	await intent({
		kind: 'setParam',
		node: child(timeline, 'play').node_id,
		value: { Trigger: [] },
		behaviour: 'Append'
	});
	await expectCenter(screenCanvas, [255, 0, 0]);
	const playing = child(timeline, 'playing').node_id;
	const stopped = async () => {
		const until = Date.now() + 5000;
		for (;;) {
			const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
			if (!nodes.find((n) => n.node_id === playing).data.param.value.Bool) return nodes;
			assert.ok(Date.now() < until, 'Sequence did not pause at the cue');
			await new Promise((resolve) => setTimeout(resolve, 25));
		}
	};
	const after = await stopped();
	const playhead = after.find((n) => n.node_id === position.node_id);
	assert.ok(Math.abs(playhead.data.param.value.Float - starts[0] - 1050) < 0.00001);
	const empty = nodes.find(
		(n) => n.node_type === 'mapgyver.sequence.media_block' && n.meta.label === 'Media Block'
	);
	await intent({ kind: 'removeNode', node: empty.node_id });
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	await set(dropped[0], { Float: 0 });
	await set(dropped[1], { Float: 600 });
	await set(child(timeline, 'duration_ms'), { Float: 1500 });
	await set(child(timeline, 'looping'), { Bool: true });
	await seekTo(1100);
	await set(child(timeline, 'play'), { Trigger: [] });
	for (const rgb of [
		[0, 0, 255],
		[255, 0, 0],
		[0, 0, 255]
	])
		await expectCenter(screenCanvas, rgb);
	await set(child(timeline, 'stop'), { Trigger: [] });
	const firstTiming = nodes.find((n) => n.children?.includes(dropped[0].node_id));
	await seekTo(200);
	await expectCenter(screenCanvas, [0, 0, 255]);
	await set(child(firstTiming, 'fade_in_ms'), { Float: 400 });
	await expectCenter(screenCanvas, [0, 0, 188]);
	// Two instances of one nested sequence share a movie file. Each must sample its own
	// position, even while the child sequence and the library movie are parked elsewhere.
	const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
	const fields = (graph, parent) =>
		parent.children.map((id) => graph.find((n) => n.node_id === id));
	const field = (graph, parent, key) => fields(graph, parent).find((n) => n.decl_id === key);
	const { reference: movie } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Block Movie'
	});
	await edit({
		kind: 'ConfigureVideoFile',
		reference: movie,
		file: movieFile
	});
	const videoState = async () =>
		(await edit({ kind: 'InspectVideo', media: movie.media })).snapshot;
	const untilReady = Date.now() + 10000;
	while (!(await videoState()).ready) {
		assert.ok(Date.now() < untilReady, 'Library movie metadata did not load');
		await new Promise((resolve) => setTimeout(resolve, 50));
	}
	await edit({ kind: 'Video', media: movie.media, edit: { kind: 'Pause' } });
	await edit({ kind: 'Video', media: movie.media, edit: { kind: 'Seek', position_ms: 3200 } });
	async function addSequence(label) {
		const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Sequence', label });
		await edit({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent: { width: 160, height: 90 } }
		});
		let nodes = await graph();
		const timeline = field(
			nodes,
			nodes.find((n) => n.uuid === reference.media),
			'timeline'
		);
		await intent({
			kind: 'createUserItem',
			parent: timeline.node_id,
			node_type: 'mapgyver.sequence.media_layer',
			initial_params: []
		});
		nodes = await graph();
		const layer = fields(
			nodes,
			nodes.find((n) => n.uuid === timeline.uuid)
		).find((n) => n.node_type === 'mapgyver.sequence.media_layer');
		return { reference, timeline, layer, position: field(nodes, timeline, 'position_ms') };
	}
	async function dropSource(layer, source, start_ms, offset, length) {
		const before = new Set((await graph()).map((n) => n.uuid));
		await edit({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: source.channel,
			start_ms,
			copy: false
		});
		const nodes = await graph();
		const block = nodes.find(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && !before.has(n.uuid)
		);
		const timing = field(nodes, field(nodes, block, 'parameters'), 'parameters/timing');
		await set(field(nodes, timing, 'length_ms'), { Float: length });
		await set(field(nodes, timing, 'offset_ms'), { Float: offset });
	}
	const { reference: composition } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Composition',
		label: 'Movie Composition'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: composition.media,
		size: { kind: 'Fixed', extent: { width: 160, height: 90 } }
	});
	await edit({
		kind: 'Composition',
		reference: composition,
		edit: { kind: 'AddInstances', sources: [movie] }
	});
	const inner = await addSequence('Nested Movie');
	await dropSource(inner.layer, composition, 0, 0, 4100);
	await set(inner.position, { Float: 3600 });
	const outer = await addSequence('Movie Crossfade');
	await dropSource(outer.layer, inner.reference, 0, 0, 1000);
	await dropSource(outer.layer, inner.reference, 500, 2000, 1000);
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: outer.reference, calibration: 'Off' }
	});
	for (const [ms, rgb] of [
		[250, [255, 0, 0]],
		[750, [188, 0, 188]],
		[1100, [0, 0, 255]],
		[250, [255, 0, 0]]
	]) {
		await set(outer.position, { Float: ms });
		await expectCenter(screenCanvas, rgb);
	}
	assert.equal((await videoState()).position_ms, 3200);
	assert.equal(
		(await graph()).find((n) => n.uuid === inner.position.uuid).data.param.value.Float,
		3600
	);
	// The incoming block's 2250 ms wraps to 750 ms in the child. Both legs now show red.
	await set(outer.position, { Float: 750 });
	await expectCenter(screenCanvas, [188, 0, 188]);
	await set(field(await graph(), inner.timeline, 'duration_ms'), { Float: 1500 });
	await set(field(await graph(), inner.timeline, 'looping'), { Bool: true });
	await expectCenter(screenCanvas, [255, 0, 0]);
	await set(field(await graph(), inner.timeline, 'duration_ms'), { Float: 4100 });
	await set(field(await graph(), inner.timeline, 'looping'), { Bool: false });
	await expectCenter(screenCanvas, [188, 0, 188]);
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: inner.reference, calibration: 'Off' }
	});
	await set(inner.position, { Float: 1100 });
	await expectCenter(screenCanvas, [255, 0, 0]);
	await intent({
		kind: 'createUserItem',
		parent: field(await graph(), inner.timeline, 'cues').node_id,
		node_type: 'golden.timeline.cue',
		initial_params: [
			{ decl_id: 'time_ms', value: { Float: 3650 } },
			{ decl_id: 'action', value: { Enum: 'Pause' } }
		]
	});
	await set(field(await graph(), inner.timeline, 'play'), { Trigger: [] });
	await expectCenter(screenCanvas, [0, 0, 255]);
	assert.equal(field(await graph(), inner.timeline, 'playing').data.param.value.Bool, true);
	assert.equal((await videoState()).position_ms, 3200);
	assert.deepEqual(errors, []);
	assert.deepEqual(rejected, []);
	console.log(
		'Sequence editing, reference and Alt-copy drops, Final and Screen crossfade pixels, a pause cue, repeated Screen loops and independent nested movie playheads passed.'
	);
} finally {
	await browser?.close();
	await host.close();
}
