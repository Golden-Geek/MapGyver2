import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { openProjectOutliner } from './project-outliner.mjs';
import { screenParameterControls } from './screen-parameters.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');

async function verifyReferenceDropUi({ base, edit }) {
	const { reference: solid } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Drag source'
	});
	const { reference: alternate } = await edit({
		kind: 'AddChannel',
		media: solid.media,
		label: 'Exact drag channel'
	});
	const { reference: shader } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Drag shader'
	});
	const { media: reference } = await edit({
		kind: 'CreateReference',
		target: null,
		label: 'Drag reference'
	});
	const browser = await chromium.launch({ headless: true });
	try {
		const page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
		page.setDefaultTimeout(6000);
		const errors = [];
		const probes = [];
		const writes = [];
		page.on('pageerror', (error) => errors.push(String(error)));
		page.on('request', (request) => {
			if (request.url().endsWith('/api/ui/reference-drop')) probes.push(request.postDataJSON());
		});
		page.on('websocket', (socket) =>
			socket.on('framesent', ({ payload }) => {
				try {
					const { intent } = JSON.parse(String(payload));
					if (intent?.kind === 'setParam') writes.push(intent.value.Reference?.uuid);
				} catch {}
			})
		);
		const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
		const mediaLabel = (label) =>
			page
				.locator('section[aria-label="Medias"]')
				.getByRole('button', { name: label, exact: true });
		const { parameter } = screenParameterControls(page);
		const field = (label) => parameter(label).locator('[data-reference-parameter]');
		const shaderInput = async () =>
			(await edit({ kind: 'InspectChannel', reference: shader })).snapshot.definition.source
				.textures[0];
		const referenceInput = async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find((item) => item.id === reference)
				.channels[0].definition.source.target;
		const undo = () => page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		const redo = () => page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
		async function drag(source, target, status, message, cancel = false) {
			await source.scrollIntoViewIfNeeded();
			await target.scrollIntoViewIfNeeded();
			assert.equal(await source.getAttribute('draggable'), 'true');
			const start = await source.boundingBox();
			const end = await target.boundingBox();
			assert(start && end);
			const x = end.x + end.width / 2;
			const y = end.y + end.height / 2;
			await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
			await page.mouse.down();
			try {
				await page.mouse.move(x, y, { steps: 10 });
				await page.mouse.move(x + 2, y);
				await target.getByRole('status').filter({ hasText: message }).waitFor();
				assert.equal(await target.getAttribute('data-reference-drop'), status);
				if (cancel) await page.keyboard.press('Escape');
			} finally {
				await page.mouse.up();
			}
			await target.getByRole('status').waitFor({ state: 'detached' });
		}

		await page.goto(base);
		await tab('Medias').click();
		await mediaLabel('Drag shader').click();
		const texture = field('Texture 0');
		await drag(mediaLabel('Drag source'), texture, 'allowed', 'Link to Drag source');
		await texture.getByRole('button', { name: 'Drag source', exact: true }).waitFor();
		assert.equal(await shaderInput(), solid.media);
		assert.deepEqual(probes, [
			{ parameter: await texture.getAttribute('data-reference-parameter'), target: solid.media }
		]);
		await undo();
		await texture.getByRole('button', { name: 'Empty reference', exact: true }).waitFor();
		assert.equal(await shaderInput(), null);
		await redo();
		await texture.getByRole('button', { name: 'Drag source', exact: true }).waitFor();
		assert.equal(await shaderInput(), solid.media);

		const outliner = await openProjectOutliner(page);
		const channel = await outliner('Exact drag channel');
		const tree = page.getByRole('tree', { name: 'Project tree' });
		for (const label of ['Drag source', 'Channels']) {
			const row = tree.getByRole('treeitem', { name: label, exact: true });
			await row.waitFor();
			if ((await row.getAttribute('aria-expanded')) === 'false') await row.press('ArrowRight');
		}
		await drag(channel, texture, 'allowed', 'Link to Exact drag channel');
		await texture.getByRole('button', { name: 'Exact drag channel', exact: true }).waitFor();
		assert.equal(await shaderInput(), alternate.channel);
		await tab('Medias').click();
		await drag(mediaLabel('Drag shader'), texture, 'refused', 'Choose another Media or Channel');
		assert.equal(await shaderInput(), alternate.channel);
		await drag(
			mediaLabel('Drag shader'),
			texture,
			'refused',
			'Choose another Media or Channel',
			true
		);
		assert.equal(await shaderInput(), alternate.channel);

		await mediaLabel('Drag reference').click();
		const target = field('Media');
		await drag(mediaLabel('Drag source'), target, 'allowed', 'Link to Drag source');
		await target.getByRole('button', { name: /Drag source/ }).waitFor();
		assert.deepEqual(
			await referenceInput(),
			solid,
			'The same edit also chooses the default channel'
		);
		await undo();
		await target.getByRole('button', { name: /None/ }).waitFor();
		assert.equal(await referenceInput(), null);
		await redo();
		await target.getByRole('button', { name: /Drag source/ }).waitFor();
		assert.deepEqual(await referenceInput(), solid);
		await tab('Outliner').click();
		await drag(
			await outliner('Exact drag channel'),
			target,
			'refused',
			'does not accept nodes of type'
		);
		assert.deepEqual(await referenceInput(), solid);
		const channelTarget = field('Channel');
		await drag(channel, channelTarget, 'allowed', 'Link to Exact drag channel');
		await channelTarget.getByRole('button', { name: /Exact drag channel/ }).waitFor();
		assert.deepEqual(await referenceInput(), alternate);

		const group = tab('Outliner').locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
		await group.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
		await page.getByRole('menuitem', { name: 'General', exact: true }).hover();
		await page.getByRole('menuitem', { name: 'General', exact: true }).hover();
		await page.getByRole('menuitem', { name: 'Logger', exact: true }).click();
		const warnings = page.getByLabel('Log history').locator('.record.level-warning').filter({
			hasText: 'Could not link'
		});
		await warnings.filter({ hasText: 'Choose another Media or Channel' }).waitFor();
		await warnings.filter({ hasText: 'does not accept nodes of type' }).waitFor();
		assert.equal(await warnings.count(), 2, 'Refused drops log once, canceled hover does not log');
		assert.deepEqual(writes, [solid.media, alternate.channel, solid.media, alternate.channel]);
		assert.deepEqual(errors, []);
	} finally {
		await browser.close();
	}
}

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-reference-drop-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let token;
async function post(route, body) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(10000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
try {
	token = (await post('/api/ui/session', {})).token;
	await verifyReferenceDropUi({
		base: host.base,
		async edit(payload) {
			const result = await post('/api/ui/intent', {
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'edit',
				payload
			});
			assert(result.success, JSON.stringify(result));
			return result.result.value;
		}
	});
	console.log('Reference drops passed through the bundled workbench');
} finally {
	await host.close();
}
