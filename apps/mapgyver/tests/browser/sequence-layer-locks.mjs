import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-layer-locks-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(7500);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	const rejected = observeRejectedRequests(page, () => 'Sequence layer locks');
	await page.goto(host.base);
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp('^' + label + '$') });
	await tab('Medias').click();
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	await medias.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Compositing', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Sequence', exact: true }).click();
	await medias.getByRole('button', { name: 'Sequence', exact: true }).click();
	await tab('Sequence Editor').click();

	const editor = page.getByRole('group', { name: 'Sequence timeline' });
	async function addLayer(label) {
		await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		const row = editor.locator('[data-sequence-layer-row]').filter({
			has: page.getByRole('button', { name: label, exact: true })
		});
		await row.waitFor();
		return row;
	}
	let token;
	async function post(route, body) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(body)
		});
		const result = await response.json();
		assert.ok(response.ok, JSON.stringify(result));
		return result;
	}
	token = (await post('session', {})).token;
	const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
	async function times(type, field) {
		const { nodes } = await snapshot();
		return nodes
			.filter((node) => node.node_type === type)
			.map(
				(node) =>
					nodes.find((param) => node.children.includes(param.node_id) && param.decl_id === field)
						.data.param.value.Float
			)
			.sort((a, b) => a - b);
	}
	async function until(read, message) {
		const end = Date.now() + 5000;
		for (;;) {
			const result = await read();
			if (result) return result;
			assert.ok(Date.now() < end, message);
			await delay(30);
		}
	}
	const lock = (row) => row.getByRole('button', { name: 'Lock timeline', exact: true });
	const track = (row) => row.locator('.track');
	const triggerTimes = () => times('golden.timeline.trigger', 'time_ms');
	const keyTimes = () => times('animation_curve_key', 'position');
	async function checkCompact(row, type, timesMs) {
		await row.getByRole('button', { name: 'Compact row' }).click();
		const marker = row.locator(`[data-compact-marker="${type}"]`);
		await marker.first().waitFor();
		const offsets = (
			await marker.evaluateAll((marks) => marks.map((mark) => parseFloat(mark.style.left)))
		).sort((a, b) => a - b);
		assert.equal(offsets.length, timesMs.length);
		for (let i = 0; i < offsets.length; i++) {
			const expected = (timesMs[i] / 30000) * 100;
			assert.ok(
				Math.abs(offsets[i] - expected) < 0.0001,
				`${type} marker ${i}: ${offsets[i]}% rendered, ${expected}% authored`
			);
		}
		const shape = await marker.first().boundingBox();
		if (type === 'trigger') assert.ok(shape.height > 4 * shape.width);
		else assert.ok(Math.abs(shape.width - shape.height) < 0.1);
		assert.equal(await track(row).locator('canvas, .flag-label, button').count(), 0);
		await row.getByRole('button', { name: 'Expand row' }).click();
		await marker.first().waitFor({ state: 'detached' });
	}

	const trigger = await addLayer('Trigger Layer');
	const insertion = trigger.getByRole('button', { name: 'Trigger lane insertion area' });
	await insertion.dblclick({ position: { x: 95, y: 8 } });
	await insertion.dblclick({ position: { x: 245, y: 16 } });
	await until(async () => (await triggerTimes()).length === 2, 'Expected two triggers');
	const originalTriggers = await triggerTimes();
	await checkCompact(trigger, 'trigger', originalTriggers);
	await lock(trigger).click();
	assert.equal(await lock(trigger).getAttribute('aria-pressed'), 'true');
	await track(trigger).dblclick({ position: { x: 350, y: 18 } });
	await trigger.getByRole('button', { name: 'Trigger Layer', exact: true }).press('Delete');
	assert.deepEqual(await triggerTimes(), originalTriggers);
	const playhead = editor.getByRole('slider', { name: 'Sequence playhead' });
	const startPosition = Number(await playhead.getAttribute('aria-valuenow'));
	await playhead.press('ArrowRight');
	await until(
		async () => Number(await playhead.getAttribute('aria-valuenow')) > startPosition,
		'Lock should not prevent seeking'
	);

	const curve = await addLayer('Curve Layer');
	const canvas = track(curve).locator('canvas');
	const originalKeys = await keyTimes();
	await canvas.dblclick({ position: { x: 120, y: 42 } });
	const authoredKeys = await until(async () => {
		const keys = await keyTimes();
		return keys.length === originalKeys.length + 1 &&
			keys.some((time) => Number.isFinite(time) && time > 0 && !originalKeys.includes(time))
			? keys
			: null;
	}, 'Expected a key with its authored position');
	await checkCompact(
		curve,
		'key',
		authoredKeys.map((time) => time * 1000)
	);
	await lock(curve).click();
	assert.equal(await lock(curve).getAttribute('aria-pressed'), 'true');
	await track(curve).dblclick({ position: { x: 340, y: 28 } });
	assert.deepEqual(await keyTimes(), authoredKeys);
	await lock(curve).click();
	await canvas.dblclick({ position: { x: 340, y: 28 } });
	await until(
		async () => (await keyTimes()).length === authoredKeys.length + 1,
		'Unlock did not restore curve editing'
	);

	const media = await addLayer('Media Layer');
	const mediaLane = media.locator('.source-drop-zone');
	await mediaLane.click({ button: 'right', position: { x: 180, y: 17 } });
	const generators = page.getByRole('menuitem', { name: 'Generators', exact: true });
	await generators.hover();
	await page.getByRole('menuitem', { name: 'Solid Color', exact: true }).click();
	const clip = media.getByRole('group', { name: 'Solid Color', exact: true });
	await clip.waitFor();
	const clipBox = await clip.boundingBox();
	await lock(media).click();
	await track(media).click({ button: 'right', position: { x: 350, y: 17 } });
	assert.equal(await generators.count(), 0);
	await page.mouse.move(clipBox.x + clipBox.width / 2, clipBox.y + clipBox.height / 2);
	await page.mouse.down();
	await page.mouse.move(clipBox.x + clipBox.width / 2 + 70, clipBox.y + clipBox.height / 2, {
		steps: 5
	});
	await page.mouse.up();
	assert.equal(
		await media.locator('.block').evaluate((node) => node.getBoundingClientRect().x),
		clipBox.x
	);
	const group = await addLayer('Layer Group');
	const groupLane = track(group);
	const groupPosition = { x: 80, y: (await groupLane.boundingBox()).height / 2 };
	const mediaCard = media.locator('[data-sequence-layer-card]');
	const nested = group
		.locator('xpath=following-sibling::div[1]')
		.locator('[data-sequence-layer-row]');
	await mediaCard.dragTo(groupLane, {
		sourcePosition: { x: 80, y: 38 },
		targetPosition: groupPosition
	});
	assert.equal(await nested.count(), 0);
	await lock(media).click();
	await mediaCard.dragTo(groupLane, {
		sourcePosition: { x: 80, y: 38 },
		targetPosition: groupPosition
	});
	await nested.waitFor();
	await lock(group).click();
	assert.equal(await lock(nested).isDisabled(), true);
	assert.equal(await lock(nested).getAttribute('aria-pressed'), 'true');
	await lock(group).click();
	assert.equal(await lock(nested).getAttribute('aria-pressed'), 'false');

	await lock(trigger).click();
	await insertion.dblclick({ position: { x: 350, y: 18 } });
	await until(
		async () => (await triggerTimes()).length === 3,
		'Unlock did not restore trigger editing'
	);
	assert.deepEqual(rejected, []);
	assert.deepEqual(errors, []);
	console.log('Compact trigger and curve markers and per-layer timeline locks passed.');
} finally {
	await browser?.close();
	await host.close();
}
