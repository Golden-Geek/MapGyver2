import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';

const [archive, output, chalkArchive] = process.argv.slice(2);
assert(archive && output, 'Pass the Pressure Marks archive and a fresh evidence directory');
const directory = path.resolve(output);
await mkdir(directory);
const packageId = 'studio.pressure-marks';
const chalkId = 'studio.chalk-dots';
const project = path.join(directory, 'drawing.mapgyver');
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const install = async (archive, id) => [
	'--install-extension',
	path.resolve(archive),
	'--enable-extension',
	id,
	sha(await readFile(archive))
];
const native = await openNativeEditor({
	launchArguments: [
		...(await install(archive, packageId)),
		...(chalkArchive ? await install(chalkArchive, chalkId) : [])
	]
});
const frontend = [];
native.page.on('console', (message) => {
	if (message.type() === 'error') frontend.push(message.text());
});
native.page.on('response', async (response) => {
	if (response.url().endsWith('/extension-views')) {
		frontend.push({
			status: response.status(),
			views: await response.json().catch(() => undefined)
		});
	}
});

try {
	const { page } = native;
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	const cdp = await page.context().newCDPSession(page);
	let token;
	async function request(route, payload) {
		const response = await fetch(`${native.base}/api/ui/${route}`, {
			method: payload === undefined ? 'GET' : 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: payload === undefined ? undefined : JSON.stringify(payload),
			signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, `${route} ${response.status} ${response.ok ? '' : await response.text()}`);
		return response;
	}
	const post = async (route, payload) => (await request(route, payload)).json();
	const edit = async (intent) => {
		const value = await post('intent', intent);
		assert(value.success, JSON.stringify(value));
		return value;
	};
	token = (await post('session', {})).token;
	const media = async (label, id = packageId) =>
		(
			await edit({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'edit',
				payload: {
					kind: 'CreateMediaByType',
					media_type: `blueprint::extensions::${id}:source`,
					label
				}
			})
		).result.value.reference;
	const first = await media('Drawing A');
	const second = await media('Drawing B');
	const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
	const child = (graph, parent, id) =>
		graph.nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === id);
	const children = (graph, parent) =>
		(parent.children ?? []).map((id) => graph.nodes.find((node) => node.node_id === id));
	const owner = (graph, reference) => graph.nodes.find((node) => node.uuid === reference.media);
	const settings = (graph, reference) =>
		child(graph, child(graph, owner(graph, reference), 'parameters'), 'extension_settings');
	const strokes = (graph, reference = first) =>
		children(graph, child(graph, settings(graph, reference), 'strokes'));
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	const manager = async (id) => {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		const details = extensionDetails(dialog, id);
		if ((await details.getAttribute('aria-expanded')) !== 'true') await details.click();
	};
	async function approve(id, scope) {
		await manager(id);
		await button('Disable').click();
		await extensionCard(dialog, id).getByText('Disabled', { exact: true }).waitFor();
		for (const permission of [
			new RegExp(`command.*${scope}`, 'i'),
			new RegExp(`project write.*${scope}`, 'i')
		]) {
			await dialog.getByRole('checkbox', { name: permission }).check();
		}
		await button('Save Approvals').click();
		await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
		await button('Apply').click();
		await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
		await button('Close').click();
	}
	const clear = page.getByRole('button', { name: 'Clear', exact: true });
	const canvas = page.locator('[data-extension-viewport-canvas]:visible');
	const open = async (reference, label = 'Pressure Marks', clearButton = clear) => {
		const graph = await snapshot();
		frontend.push({
			media: owner(graph, reference).node_type,
			settings: settings(graph, reference).authored_type
		});
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		const row = page
			.getByRole('region', { name: 'Medias', exact: true })
			.locator(`[data-tree-node-id="${owner(graph, reference).node_id}"]`);
		await row.getByRole('button', { name: `Open ${label}`, exact: true }).click();
		await canvas.waitFor();
		await clearButton.waitFor();
	};
	const initialViews = await post('extension-views');
	const pressureView = initialViews.find(({ id }) => id === `${packageId}:editor`);
	assert(pressureView, JSON.stringify(initialViews));
	assert.equal(pressureView.actions, undefined, 'write controls require scoped approval');
	await approve(packageId, 'editor');
	if (chalkArchive) await approve(chalkId, 'board');
	await open(first);
	await clear.waitFor();
	const views = await post('extension-views');
	const view = views.find(({ id }) => id === `${packageId}:editor`);
	assert.deepEqual(
		view.actions.map(({ id }) => id),
		['brush', 'clear']
	);

	const beforeBrush = await snapshot();
	const brush = child(beforeBrush, settings(beforeBrush, first), 'brush');
	await edit({
		kind: 'setParam',
		node: child(beforeBrush, brush, 'radius').node_id,
		value: { Float: 0.125 },
		behaviour: 'Append'
	});
	const start = await snapshot();
	const target = settings(start, first);
	const projection = {
		id: view.id,
		generation: view.generation,
		projectGeneration: String(start.project_generation),
		target: target.uuid,
		targetNode: String(target.node_id),
		includeSource: true
	};
	const attached = await post('extension-view', projection);
	const denied = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: 'golden.extension-viewport',
		operation: 'gesture',
		payload: {
			phase: 'action',
			action: 'clear',
			input: { kind: 'command' },
			view: { ...projection, includeSource: false, attachment: attached.attachment }
		}
	});
	assert.equal(
		denied.error_code,
		'permission_denied',
		'HTTP intents cannot submit workbench viewport actions'
	);

	async function waitGraph(predicate) {
		for (let attempt = 0; attempt < 120; attempt += 1) {
			const graph = await snapshot();
			if (predicate(graph)) return graph;
			await delay(50);
		}
		assert.fail(
			`drawing did not settle: ${await page.getByRole('status', { name: 'Extension viewport status' }).allTextContents()}`
		);
	}
	async function draw({ cancel = false, beforeRelease } = {}) {
		const box = await canvas.boundingBox();
		assert(box && box.width > 40);
		const pen = (type, x, force, buttons) =>
			cdp.send('Input.dispatchMouseEvent', {
				type,
				x: box.x + box.width * x,
				y: box.y + box.height * 0.5,
				button: type === 'mouseMoved' ? 'none' : 'left',
				buttons,
				clickCount: 1,
				pointerType: 'pen',
				force
			});
		await pen('mousePressed', 0.2, 0.2, 1);
		await pen('mouseMoved', 0.45, 0.8, 1);
		await canvas.locator('.overlay').waitFor();
		await beforeRelease?.();
		if (cancel) await page.keyboard.press('Escape');
		await pen('mouseReleased', 0.7, 0, 0);
		await canvas.locator('.overlay').waitFor({ state: 'hidden' });
	}
	async function frameDigest(reference, expected = () => true) {
		for (let attempt = 0; attempt < 100; attempt += 1) {
			const result = await request('browser-preview', {
				source: JSON.stringify({ kind: 'Channel', reference }),
				quality: 'high',
				refresh: true
			});
			if (result.status === 200) {
				const digest = sha(Buffer.from(await result.arrayBuffer()));
				if (expected(digest)) return digest;
			}
			await delay(80);
		}
		assert.fail('drawing preview did not settle');
	}
	const empty = await frameDigest(first);
	await draw({ cancel: true });
	assert.equal(strokes(await snapshot()).length, 0);
	await draw({ beforeRelease: async () => assert.equal(strokes(await snapshot()).length, 0) });
	const painted = await waitGraph((graph) => strokes(graph).length === 1);
	assert.equal(painted.history.undo_len, start.history.undo_len + 1);
	const [stroke] = strokes(painted);
	assert.equal(child(painted, stroke, 'radius').data.param.value.Float, 0.125);
	const samples = children(painted, child(painted, stroke, 'samples')).map((sample) => [
		child(painted, sample, 'position').data.param.value.Vec2[0],
		child(painted, sample, 'pressure').data.param.value.Float
	]);
	assert.equal(samples.length, 3);
	for (const [actual, expected] of samples.map((sample, index) => [
		sample,
		[
			[0.2, 0.2],
			[0.45, 0.8],
			[0.7, 0.8]
		][index]
	])) {
		assert(Math.abs(actual[0] - expected[0]) < 0.012, JSON.stringify(samples));
		assert(Math.abs(actual[1] - expected[1]) < 0.01, JSON.stringify(samples));
	}
	await page
		.getByLabel('Channel preview')
		.filter({ has: page.getByLabel('Preview of Drawing A') })
		.waitFor();
	const rendered = await frameDigest(first, (digest) => digest !== empty);
	await edit({ kind: 'undo' });
	await waitGraph((graph) => strokes(graph).length === 0);
	await frameDigest(first, (digest) => digest === empty);
	await edit({ kind: 'redo' });
	await waitGraph((graph) => strokes(graph)[0]?.uuid === stroke.uuid);
	await clear.click();
	const cleared = await waitGraph((graph) => strokes(graph).length === 0);
	assert.equal(cleared.history.undo_len, painted.history.undo_len + 1);
	await frameDigest(first, (digest) => digest === empty);
	await edit({ kind: 'undo' });
	await waitGraph((graph) => strokes(graph)[0]?.uuid === stroke.uuid);

	await open(second);
	assert.equal(strokes(await snapshot(), second).length, 0);
	const tab = (reference) =>
		page.locator(
			`[data-panel-type="extension-view"][data-content-panel-id$=":${settings(start, reference).uuid}"]`
		);
	for (const reference of [second, first]) {
		const current = tab(reference);
		await current.click();
		await current.getByRole('button', { name: 'Close panel' }).click();
		await current.waitFor({ state: 'detached' });
	}
	await canvas.waitFor({ state: 'hidden' });
	await frameDigest(first, (digest) => digest === rendered);
	await post('project-save', { path: project });
	await post('project-load', { path: project });
	await waitGraph((graph) => strokes(graph)[0]?.uuid === stroke.uuid);
	await frameDigest(first, (digest) => digest === rendered);
	let chalk;
	if (chalkArchive) {
		assert.deepEqual(
			views.find(({ id }) => id === `${chalkId}:board`).actions.map(({ id }) => id),
			['scatter', 'wipe-board']
		);
		const chalkRef = await media('Chalk test', chalkId);
		const chains = (graph) =>
			children(graph, child(graph, child(graph, settings(graph, chalkRef), 'ink'), 'chains'));
		const wipe = page.getByRole('button', { name: 'Wipe Board', exact: true });
		await open(chalkRef, 'Chalk Board', wipe);
		const start = await snapshot();
		const blank = await frameDigest(chalkRef);
		await draw();
		const drawn = await waitGraph((graph) => chains(graph).length === 1);
		assert.equal(drawn.history.undo_len, start.history.undo_len + 1);
		const [chain] = chains(drawn);
		const dots = children(drawn, child(drawn, chain, 'dots')).map((dot) =>
			['across', 'down', 'load'].map((field) => child(drawn, dot, field).data.param.value.Float)
		);
		assert.equal(dots.length, 3);
		for (const [actual, expected] of dots.map((dot, i) => [
			dot,
			[
				[0.2, 0.5, 0.2],
				[0.45, 0.5, 0.8],
				[0.7, 0.5, 0.8]
			][i]
		])) {
			assert(
				actual.every((value, i) => Math.abs(value - expected[i]) < 0.012),
				JSON.stringify(dots)
			);
		}
		const marks = await frameDigest(chalkRef, (digest) => digest !== blank);
		await wipe.click();
		const wiped = await waitGraph((graph) => chains(graph).length === 0);
		assert.equal(wiped.history.undo_len, drawn.history.undo_len + 1);
		await frameDigest(chalkRef, (digest) => digest === blank);
		await edit({ kind: 'undo' });
		await waitGraph((graph) => chains(graph)[0]?.uuid === chain.uuid);
		const board = page.locator(
			`[data-panel-type="extension-view"][data-content-panel-id$=":${settings(start, chalkRef).uuid}"]`
		);
		await board.getByRole('button', { name: 'Close panel' }).click();
		await canvas.waitFor({ state: 'hidden' });
		await frameDigest(chalkRef, (digest) => digest === marks);
		await frameDigest(first, (digest) => digest === rendered);
		chalk = { dots, closedEditorPreview: marks };
	}
	assert.deepEqual(errors, []);
	const report = {
		result: 'pass',
		samples,
		oneHistoryStepPerStroke: true,
		oneHistoryStepForClear: true,
		cancelledWithoutEditing: true,
		closedAndReopenedPreview: rendered,
		chalk
	};
	await writeFile(path.join(directory, 'viewport.json'), JSON.stringify(report, null, 2));
	console.log(JSON.stringify(report));
} catch (error) {
	await writeFile(path.join(directory, 'frontend.json'), JSON.stringify(frontend, null, 2));
	await writeFile(
		path.join(directory, 'page.txt'),
		await native.page.locator('body').ariaSnapshot()
	).catch(() => undefined);
	await native.page
		.screenshot({ path: path.join(directory, 'failure.png') })
		.catch(() => undefined);
	throw error;
} finally {
	await native.close();
	await writeFile(path.join(directory, 'host.log'), native.log());
}
