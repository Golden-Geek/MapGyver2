import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
let token;

async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route}: ${response.status}`);
	return response.json();
}

async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

const media = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const solidMedia = async (label) =>
	(await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label })).reference;

try {
	browser = await chromium.launch({ headless: true });
	token = (await post('session', {})).token;
	const sequenceLabel = 'Sequence with a longer card label';
	const solid = await solidMedia('Source');
	const sequence = (
		await media({ kind: 'CreateMedia', media_kind: 'Sequence', label: sequenceLabel })
	).reference;
	const folder = await media({ kind: 'CreateFolder', parent: null, label: 'Folder' });
	const nested = await solidMedia('Nested');
	const nestedFolder = (await graph()).find(
		(node) => node.node_type === 'mapgyver.media.folder' && node.meta.label === 'Folder'
	);
	assert(folder && nestedFolder);
	await media({ kind: 'MoveEntry', entry: nested.media, parent: nestedFolder.uuid });
	const nodes = await graph();
	const sequenceNode = nodes.find(({ uuid }) => uuid === sequence.media);
	const timeline = nodes.find(
		(node) => sequenceNode.children.includes(node.node_id) && node.decl_id === 'timeline'
	);
	const { created_node: layer } = await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer'
	});
	await media({
		kind: 'DropSequenceSource',
		layer: layer.uuid,
		source: solid.channel,
		start_ms: 0,
		copy: false
	});
	const block = (await graph()).find((node) => node.node_type === 'mapgyver.sequence.media_block');
	const changeTimeline = (length_ms) =>
		media({
			kind: 'SetSequenceBlockTiming',
			block: block.uuid,
			start_ms: null,
			length_ms,
			offset_ms: null,
			fade_in_ms: null,
			fade_out_ms: null
		});
	const project = path.join(directory, 'media-thumbnails.mapgyver');
	await post('project-save', { path: project });

	const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
	page.setDefaultTimeout(25000);
	const requests = new Map();
	const delivered = new Set();
	const errors = [];
	page.on('pageerror', (error) => errors.push(error.message));
	page.on('request', (request) => {
		if (!request.url().endsWith('/browser-preview')) return;
		const { source } = request.postDataJSON();
		if (source.startsWith('media-thumbnail:')) {
			requests.set(source, JSON.parse(source.slice(source.indexOf('{'))).reference.media);
		}
	});
	page.on('response', (response) => {
		if (!response.url().endsWith('/browser-preview') || response.status() !== 200) return;
		const { source } = response.request().postDataJSON();
		if (requests.has(source)) delivered.add(source);
	});
	const renders = (id) => [...delivered].filter((source) => requests.get(source) === id).length;
	const panel = page.locator('section[aria-label="Medias"]');
	const card = (label) => panel.locator('.media-grid-card').filter({ hasText: label });
	const thumbnail = (label) => card(label).locator('img.media-thumbnail');
	const openGrid = async () => {
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		const grid = panel.getByRole('button', { name: 'Grid view', exact: true });
		if ((await grid.getAttribute('aria-pressed')) === 'false') await grid.click();
	};
	const waitForThumbnail = (label, previous = '') =>
		thumbnail(label).evaluate(async (img, old) => {
			for (let n = 0; n < 180; n++) {
				if (img.src !== old && img.complete && img.naturalWidth > 0) return img.src;
				await new Promise((resolve) => setTimeout(resolve, 50));
			}
			throw Error('Expected a new decoded thumbnail');
		}, previous);

	await page.goto(host.base);
	await openGrid();
	const slide = panel.getByRole('slider', { name: 'Thumbnail size' });
	await slide.focus();
	await slide.press('End');
	const editor = card(sequenceLabel).locator('button.media-tree-open-editor').first();
	assert(await editor.isVisible());
	await slide.press('Home');
	let sequenceImage = await waitForThumbnail(sequenceLabel);
	assert.equal(await editor.isVisible(), false);
	const solidImage = await waitForThumbnail('Source');
	assert.equal(await card('Folder').locator('.outliner-item-supplement button').count(), 0);
	assert.equal(
		await card('Folder')
			.getByRole('button', { name: /thumbnail/ })
			.count(),
		0
	);
	assert(
		await card(sequenceLabel).evaluate((element) => {
			const bounds = element.getBoundingClientRect();
			const label = element.querySelector('.outliner-item-label');
			const { whiteSpace, textOverflow } = getComputedStyle(label);
			const image = element.querySelector('img.media-thumbnail').getBoundingClientRect();
			return (
				bounds.width === 96 &&
				label.clientWidth > 60 &&
				label.scrollWidth > label.clientWidth &&
				whiteSpace === 'nowrap' &&
				textOverflow === 'ellipsis' &&
				image.height > bounds.height / 2 &&
				[...element.querySelectorAll('button')].every((button) => {
					const box = button.getBoundingClientRect();
					return box.width === 0 || (box.left >= bounds.left && box.right <= bounds.right);
				})
			);
		})
	);
	assert.deepEqual(
		[renders(solid.media), renders(sequence.media), renders(nested.media)],
		[1, 1, 0]
	);

	await changeTimeline(2500);
	sequenceImage = await waitForThumbnail(sequenceLabel, sequenceImage);
	assert.equal(await thumbnail('Source').getAttribute('src'), solidImage);
	assert.deepEqual([renders(solid.media), renders(sequence.media)], [1, 2]);

	const mode = panel.getByRole('button', { name: 'Automatically generate thumbnails' });
	await mode.click();
	assert.equal(await mode.getAttribute('aria-pressed'), 'false');
	const manualRequests = requests.size;
	await changeTimeline(3000);
	await delay(700);
	assert.equal(await thumbnail(sequenceLabel).getAttribute('src'), sequenceImage);
	assert.equal(requests.size, manualRequests);
	const refresh = card(sequenceLabel).getByRole('button', { name: /regenerate thumbnail/i });
	await page.mouse.move(0, 0);
	assert.equal(await refresh.evaluate((button) => getComputedStyle(button).opacity), '0');
	await card(sequenceLabel).hover();
	assert.equal(await refresh.evaluate((button) => getComputedStyle(button).opacity), '1');
	await refresh.click();
	await waitForThumbnail(sequenceLabel, sequenceImage);
	assert.deepEqual([renders(solid.media), renders(sequence.media)], [1, 3]);

	await panel.getByRole('button', { name: 'Generate all thumbnails' }).click();
	await waitForThumbnail('Source', solidImage);
	await card('Folder').getByRole('button', { name: 'Open folder Folder' }).click();
	await waitForThumbnail('Nested');
	assert.deepEqual(
		[renders(solid.media), renders(sequence.media), renders(nested.media)],
		[2, 4, 1]
	);
	await post('project-save', { path: project });
	const renderCount = requests.size;
	await post('project-load', { path: project });
	await page.reload();
	await openGrid();
	assert.equal(await mode.getAttribute('aria-pressed'), 'false');
	await waitForThumbnail('Source');
	await waitForThumbnail(sequenceLabel);
	await card('Folder').getByRole('button', { name: 'Open folder Folder' }).click();
	await waitForThumbnail('Nested');
	await mode.click();
	await panel.getByRole('button', { name: 'Parent folder' }).click();
	await delay(700);
	assert.equal(requests.size, renderCount);

	const cachedSolid = await waitForThumbnail('Source');
	const cachedSequence = await waitForThumbnail(sequenceLabel);
	await media({
		kind: 'ConfigureChannel',
		reference: solid,
		source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] }
	});
	await waitForThumbnail('Source', cachedSolid);
	await waitForThumbnail(sequenceLabel, cachedSequence);
	assert.deepEqual(
		[renders(solid.media), renders(sequence.media), renders(nested.media)],
		[3, 5, 1]
	);
	assert.deepEqual(errors, []);
	console.log(
		'Grid layout, sequence-scoped refresh, manual and bulk generation, and project cache passed.'
	);
} finally {
	await browser?.close();
	await host.close();
}
