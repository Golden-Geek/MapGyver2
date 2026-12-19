import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { build, preview } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';
import { verifyHeadlessReload, verifyViewReload } from './extension-view-reload.mjs';

const [fixture, archive, evidence, mode, portableTool, unrelatedArchive] = process.argv.slice(2);
const workbenchReload = mode === '--workbench-reload';
const viewportEdit = mode === '--viewport-edit' || workbenchReload;
const viewport = mode === '--viewport' || viewportEdit;
assert(
	fixture && archive && evidence,
	'Supply the Level host, isolated-view archive and a fresh evidence directory.'
);
const directory = path.resolve(evidence);
await mkdir(directory);
const launchArguments = ['--install-extension', path.resolve(archive)];
if (workbenchReload) {
	assert(portableTool && unrelatedArchive, 'Supply the portable author tool and an unrelated Level archive.');
	const digest = createHash('sha256').update(await readFile(unrelatedArchive)).digest('hex');
	launchArguments.push('--install-extension', path.resolve(unrelatedArchive), '--enable-extension', 'studio.levels', digest);
}

async function beginViewportDrag(page, canvas) {
	const box = await canvas.boundingBox();
	assert(box && box.width > 40);
	const at = (x) => ({ x: box.x + box.width * x, y: box.y + box.height * 0.5 });
	await canvas.evaluate((element) => {
		element.addEventListener(
			'pointerdown',
			(event) => {
				element.dataset.probePointer = String(event.pointerId);
			},
			{ once: true }
		);
	});
	const start = at(0.3);
	await page.mouse.move(start.x, start.y);
	await page.mouse.down();
	return async (count, end = 0.7) => {
		// Keep the real pointer captured while delivering a burst faster than the worker can prepare.
		await canvas.evaluate((element, count) => {
			const area = element.getBoundingClientRect();
			for (let index = 1; index <= count; index += 1) {
				element.dispatchEvent(
					new PointerEvent('pointermove', {
						bubbles: true,
						pointerId: Number(element.dataset.probePointer),
						buttons: 1,
						clientX: area.left + area.width * (0.3 + (0.35 * index) / count),
						clientY: area.top + area.height * 0.5
					})
				);
			}
		}, count);
		const finish = at(end);
		await page.mouse.move(finish.x, finish.y);
		await page.mouse.up();
	};
}

async function moveViewportDrag(page, canvas, x) {
	const box = await canvas.boundingBox();
	assert(box);
	await page.mouse.move(box.x + box.width * x, box.y + box.height * 0.5);
}

async function verifyViewport(page, output, canvas) {
	const expect = (pattern) => output.filter({ hasText: pattern }).waitFor();
	assert.equal(await canvas.locator('.overlay').count(), 2);
	const latest = await beginViewportDrag(page, canvas);
	await expect('position begin');
	await latest(48);
	await expect(/position end \| moves [1-9]\d? \| ordered true \| cancels 0 \| x 0.70/);
	const latestMoves = Number((await output.textContent()).match(/moves (\d+)/)[1]);
	assert(latestMoves < 48, 'Latest-value input replaces queued moves');

	await page.getByRole('button', { name: 'Stroke', exact: true }).click();
	const stroke = await beginViewportDrag(page, canvas);
	await expect('stroke begin');
	await stroke(18);
	await expect('stroke end | moves 20 | ordered true | cancels 0');

	await beginViewportDrag(page, canvas);
	await expect('stroke begin');
	await page.keyboard.press('Escape');
	await page.mouse.up();
	await expect('stroke cancel | moves 0 | ordered true | cancels 1');

	const overload = await beginViewportDrag(page, canvas);
	await expect('stroke begin');
	await overload(90);
	await expect(/stroke cancel \| moves [1-9]\d? \| ordered true \| cancels 2/);
	const accepted = Number((await output.textContent()).match(/moves (\d+)/)[1]);
	assert(accepted < 90, 'An overflowing stroke cancels after its ordered prefix');

	await beginViewportDrag(page, canvas);
	await expect('stroke begin');
	await page.getByRole('button', { name: 'Open File menu' }).focus();
	await page.mouse.up();
	await expect('stroke cancel | moves 0 | ordered true | cancels 3');
	const prior = await output.textContent();
	const beforePan = await canvas.boundingBox();
	assert(beforePan);
	const panFrom = {
		x: beforePan.x + beforePan.width * 0.3,
		y: beforePan.y + beforePan.height * 0.5
	};
	await page.mouse.move(panFrom.x, panFrom.y);
	await page.mouse.down({ button: 'middle' });
	await page.mouse.move(panFrom.x + 30, panFrom.y);
	await page.mouse.up({ button: 'middle' });
	const afterPan = await canvas.boundingBox();
	assert(afterPan && afterPan.x > beforePan.x + 20);
	assert.equal(await output.textContent(), prior);
	return { latestMoves, strokeMoves: 20, overloadPrefix: accepted, cancelled: 3, hostPan: true };
}

let frontend, native, report;
try {
	native = await openNativeEditor({
		executable: path.resolve(fixture),
		launchArguments,
		appDataDirectory: path.join(directory, 'profile'),
		environment: {
			LOCALAPPDATA: path.join(directory, 'local'),
			GOLDEN_LEVEL_WORKBENCH_FIXTURE: '1',
			GOLDEN_EXTENSION_FIXTURE_GATE: directory
		},
		prepareFrontend: async (port) => {
			const root = path.resolve('golden/packages/golden-ui/tests/browser/fixture');
			const outDir = path.join(directory, 'frontend');
			await build({
				configFile: false,
				root,
				logLevel: 'warn',
				plugins: [svelte({ configFile: false })],
				define: { LEVEL_FIXTURE_BACKEND_PORT: JSON.stringify(port) },
				build: {
					outDir,
					emptyOutDir: false,
					rollupOptions: { input: path.join(root, 'project-provider.html') }
				}
			});
			frontend = await preview({
				configFile: false,
				root,
				logLevel: 'warn',
				build: { outDir },
				preview: { host: '127.0.0.1', port: 0, strictPort: true }
			});
			return `http://127.0.0.1:${frontend.httpServer.address().port}/project-provider.html`;
		}
	});
	const { base, page } = native;
	page.setDefaultTimeout(9000);
	const violations = [];
	page.on('console', (message) => {
		if (message.type() === 'error') console.error(message.text());
	});
	page.on('requestfailed', (request) =>
		console.error(new URL(request.url()).pathname, request.failure()?.errorText)
	);
	page.on('response', (response) => {
		if (response.status() >= 400)
			console.error(response.status(), new URL(response.url()).pathname);
	});
	page.on('pageerror', (error) => violations.push(error.message));
	let token;
	const request = (route, body) =>
		fetch(`${base}/api/ui/${route}`, {
			method: body === undefined ? 'GET' : 'POST',
			headers: {
				...(token ? { Authorization: `Bearer ${token}` } : {}),
				'content-type': 'application/json'
			},
			body: body === undefined ? undefined : JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
	const query = async (route, body) => {
		const response = await request(route, body);
		const result = await response.json();
		assert(response.ok, `${route} returned ${response.status}: ${JSON.stringify(result)}`);
		return result;
	};
	const snapshot = () => query('snapshot', { scope: 'wholeGraph' });
	const edit = async (intent) => {
		const ack = await query('intent', intent);
		assert(ack.success, JSON.stringify(ack));
	};
	assert.equal((await request('extension-views')).status, 401);
	assert.equal((await request('extension-view/failure', {})).status, 401);
	token = (await query('session', {})).token;
	assert.deepEqual(await query('extension-views'), []);

	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	async function manager(status) {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		await extensionCard(dialog, 'studio.views').getByText(status, { exact: true }).waitFor();
		await extensionDetails(dialog, 'studio.views').click();
	}
	await manager('Disabled');
	assert(await button('Apply').isDisabled());
	await dialog.getByRole('checkbox', { name: /project read.*meter/ }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await button('Apply').click();
	await extensionCard(dialog, 'studio.views').getByText('Active', { exact: true }).waitFor();
	await button('Close').click();
	let [descriptor] = await query('extension-views');
	assert.equal(descriptor.id, 'studio.views:meter');
	assert.deepEqual(descriptor.fields, ['gain']);
	assert.equal(descriptor.surface, viewport ? 'viewport' : 'text');
	assert.equal(descriptor.editableTools, undefined);

	const root = (await snapshot()).nodes.find((node) => node.node_type === 'level_workbench_root');
	for (const [label, gain] of [
		['Alpha', 4],
		['Beta', 7]
	]) {
		await edit({
			kind: 'createUserItem',
			parent: root.node_id,
			node_type: 'blueprint::extensions::authored::studio.views:level',
			label,
			initial_params: [{ decl_id: 'gain', value: { Float: gain } }]
		});
	}
	const graph = await snapshot();
	const [alpha, beta, wrong] = ['Alpha', 'Beta', 'Level'].map((label) =>
		graph.nodes.find((node) => node.meta.label === label)
	);
	const viewRequest = (node) => ({
		id: descriptor.id,
		generation: descriptor.generation,
		projectGeneration: String(graph.project_generation),
		target: node.uuid,
		targetNode: String(node.node_id),
		includeSource: true
	});
	const admitted = await query('extension-view', viewRequest(alpha));
	assert.deepEqual(admitted.fields, { gain: { Float: 4 } });
	assert(typeof admitted.source === 'string');
	assert.equal((await request('extension-view', viewRequest(wrong))).ok, false);
	const follow = { ...viewRequest(alpha), includeSource: false, attachment: admitted.attachment };
	assert.equal((await query('extension-view', follow)).source, undefined);
	assert.equal((await request('extension-view', { ...follow, attachment: '0' })).ok, false);

	const row = (node) => page.locator(`[data-tree-node-id="${node.node_id}"]`);
	const tab = (node) =>
		page
			.locator('[data-panel-type="extension-view"]')
			.filter({ hasText: `Level Meter · ${node.meta.label}` });
	const canvas = page.locator('[data-extension-viewport-canvas]:visible');
	const output = viewport
		? page.getByRole('status', { name: 'Extension viewport status' })
		: page.frameLocator('iframe[title="Level Meter"]:visible').getByRole('status');
	const show = async (node, gain) => {
		await tab(node).click();
		const expected = `${node.meta.label} · Gain ${gain} · gain${viewport ? ' |' : ' · worker network blocked'}`;
		await output.filter({ hasText: expected }).waitFor();
	};
	const open = async (node, gain) => {
		await row(node).click({ button: 'right' });
		await page.getByRole('menuitem', { name: 'Open Level Meter', exact: true }).click();
		await show(node, gain);
	};
	await open(alpha, 4);
	const checkedViewport = viewport ? await verifyViewport(page, output, canvas) : undefined;
	assert.equal((await snapshot()).history.undo_len, graph.history.undo_len);
	const isolated = viewport
		? undefined
		: await output.evaluate(async (_, host) => {
				let deniesParent = false;
				try {
					void parent.document;
				} catch {
					deniesParent = true;
				}
				const blocked = new Promise((resolve) => {
					addEventListener('securitypolicyviolation', (event) => resolve(event.violatedDirective), {
						once: true
					});
					setTimeout(() => resolve('no violation'), 1800);
				});
				void fetch(host + '/api/ui/health').catch(() => {});
				return { origin: window.origin, deniesParent, network: await blocked };
			}, base);
	if (!viewport)
		assert.deepEqual(isolated, { origin: 'null', deniesParent: true, network: 'connect-src' });
	await open(beta, 7);
	await show(alpha, 4);
	assert.equal(await page.locator('[data-panel-type="extension-view"]').count(), 2);
	const gain = graph.nodes.find(
		(node) => alpha.children.includes(node.node_id) && node.decl_id === 'gain'
	);
	const gainAt = (current, node = gain) =>
		current.nodes.find(({ uuid }) => uuid === node.uuid)?.data.param.value.Float;
	const betaGain = graph.nodes.find(
		(node) => beta.children.includes(node.node_id) && node.decl_id === 'gain'
	);
	let checkedEdit;
	if (viewportEdit) {
		assert.equal(gainAt(await snapshot()), 4);
		await manager('Active');
		await button('Disable').click();
		await dialog.getByRole('checkbox', { name: /command.*meter/i }).check();
		await dialog.getByRole('checkbox', { name: /project write.*meter/i }).check();
		await button('Save Approvals').click();
		await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
		await button('Apply').click();
		await extensionCard(dialog, 'studio.views').getByText('Active', { exact: true }).waitFor();
		await button('Close').click();
		[descriptor] = await query('extension-views');
		assert.deepEqual(descriptor.editableTools, ['position']);
		await show(alpha, 4);

		const attachment = (await query('extension-view', viewRequest(alpha))).attachment;
		const denied = await query('intent', {
			kind: 'invokeAppOperation',
			namespace: 'golden.extension-viewport',
			operation: 'gesture',
			payload: {
				phase: 'begin',
				gesture: randomUUID(),
				tool: 'position',
				view: { ...viewRequest(alpha), attachment, includeSource: false }
			}
		});
		assert.equal(denied.success, false);
		assert.equal(denied.error_code, 'permission_denied');

		async function waitGraph(predicate) {
			const deadline = Date.now() + 6000;
			let current;
			do {
				current = await snapshot();
				if (predicate(current)) return current;
				await new Promise((resolve) => setTimeout(resolve, 30));
			} while (Date.now() < deadline);
			throw new Error(`Viewport edit did not settle. Gain ${gainAt(current)}, undo ${current.history.undo_len}.`);
		}
		const changed = (current, value) => Math.abs(gainAt(current) - value) < 0.1;
		const undoBefore = graph.history.undo_len;
		const drag = await beginViewportDrag(page, canvas);
		await drag(48);
		const committed = await waitGraph(
			(current) => changed(current, 7) && current.history.undo_len === undoBefore + 1
		);
		assert.equal(gainAt(committed, betaGain), 7);
		await show(alpha, gainAt(committed));
		await edit({ kind: 'undo' });
		await show(alpha, 4);
		await edit({ kind: 'redo' });
		await show(alpha, gainAt(committed));
		await edit({ kind: 'undo' });
		await show(alpha, 4);

		await beginViewportDrag(page, canvas);
		await moveViewportDrag(page, canvas, 0.55);
		const prefix = await waitGraph((current) => changed(current, 5.5));
		await page.keyboard.press('Escape');
		await moveViewportDrag(page, canvas, 0.9);
		await page.mouse.up();
		const cancelled = await waitGraph((current) => current.history.undo_len === undoBefore + 1);
		assert.equal(gainAt(cancelled), gainAt(prefix));
		await edit({ kind: 'undo' });
		await show(alpha, 4);

		await beginViewportDrag(page, canvas);
		await moveViewportDrag(page, canvas, 0.65);
		const closing = await waitGraph((current) => changed(current, 6.5));
		await tab(alpha).getByRole('button', { name: 'Close panel' }).evaluate((button) => button.click());
		await page.mouse.up();
		const closed = await waitGraph((current) => current.history.undo_len === undoBefore + 1);
		assert.equal(gainAt(closed), gainAt(closing));
		await edit({ kind: 'undo' });
		await open(alpha, 4);
		checkedEdit = { gain: gainAt(committed), undoEntries: 1, escape: true, close: true, httpDenied: true };
	}
	await edit({ kind: 'setParam', node: gain.node_id, value: { Float: 6 }, behaviour: 'Coalesce' });
	await show(alpha, 6);
	await page.screenshot({ path: path.join(directory, 'editor.png') });
	if (viewport) await beginViewportDrag(page, canvas);
	if (viewportEdit) {
		await moveViewportDrag(page, canvas, 0.8);
		await output.filter({ hasText: /Gain 7\.9|Gain 8/ }).waitFor();
	}
	await edit({ kind: 'removeNode', node: alpha.node_id });
	await page.getByText('The editor target is unavailable or inactive.', { exact: true }).waitFor();
	if (viewport) await page.mouse.up();
	assert.equal((await request('extension-view', follow)).ok, false);
	await show(beta, 7);
	await edit({ kind: 'undo' });
	if (viewportEdit) {
		const restored = await snapshot();
		assert(Math.abs(gainAt(restored) - 8) < 0.1);
		await edit({ kind: 'undo' });
		assert.equal(gainAt(await snapshot()), 6);
		checkedEdit.targetRemoval = true;
	}
	await show(alpha, 6);
	if (viewport) await output.filter({ hasText: '| idle' }).waitFor();
	assert.equal((await request('extension-view', follow)).ok, false);
	const liveReload = workbenchReload ? await verifyViewReload({
		page, directory, portableTool, alpha, beta, gainAt, query, request, edit, snapshot,
		manager, button, dialog, tab, show, open, canvas, output, beginDrag: beginViewportDrag,
		moveDrag: moveViewportDrag
	}) : undefined;

	await manager('Active');
	await button('Disable').click();
	await extensionCard(dialog, 'studio.views').getByText('Disabled', { exact: true }).waitFor();
	assert.deepEqual(await query('extension-views'), []);
	assert.equal((await request('extension-view', follow)).ok, false);
	await button('Close').click();
	await page.locator('iframe[title="Level Meter"]').waitFor({ state: 'detached' });
	await page
		.getByText('The extension editor or its read grant is unavailable.', { exact: true })
		.filter({ visible: true })
		.first()
		.waitFor();
	await manager('Disabled');
	await button('Apply').click();
	await extensionCard(dialog, 'studio.views').getByText('Active', { exact: true }).waitFor();
	await button('Close').click();
	await show(alpha, 6);
	await show(beta, 7);
	const [replacement] = await query('extension-views');
	assert.notEqual(replacement.generation, descriptor.generation);
	assert.equal((await request('extension-view', follow)).ok, false);
	assert.equal(await page.locator('[data-panel-type="extension-view"]').count(), 2);
	await tab(beta).getByRole('button', { name: 'Close panel' }).click();
	await show(alpha, 6);
	await tab(alpha).getByRole('button', { name: 'Close panel' }).click();
	await page.locator('iframe[title="Level Meter"]').waitFor({ state: 'detached' });
	assert.equal((await snapshot()).history.undo_len, graph.history.undo_len + 1);
	if (liveReload) {
		const document = path.join(directory, 'restored-viewport-project.json');
		assert((await query('project-save', { path: document })).ok);
		assert.equal((await query('project-load', { path: document })).path, document);
		const reopened = await snapshot();
		assert.notEqual(reopened.project_generation, graph.project_generation);
		assert.equal(gainAt(reopened), 6);
		assert.equal(gainAt(reopened, betaGain), 7);
		assert.equal((await request('extension-view', follow)).ok, false);
		liveReload.projectRestored = true;
	}
	assert.deepEqual(violations, []);
	report = {
		isolated,
		viewport: checkedViewport,
		viewportEdit: checkedEdit,
		liveReload,
		view: descriptor.id,
		targets: [alpha.uuid, beta.uuid],
		rebound: replacement.generation
	};
} catch (error) {
	if (native) {
		await writeFile(
			path.join(directory, 'workbench-failure.txt'),
			await native.page.locator('body').innerText()
		);
		await native.page.screenshot({
			path: path.join(directory, 'workbench-failure.png'),
			mask: [native.page.getByRole('textbox', { name: 'Connection address' })]
		});
	}
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		if (frontend) {
			frontend.httpServer.closeAllConnections();
			await new Promise((resolve) => frontend.httpServer.close(resolve));
		}
	}
}
if (workbenchReload) report.headless = await verifyHeadlessReload(fixture, directory, report.targets);
await writeFile(path.join(directory, 'verification.json'), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report));
