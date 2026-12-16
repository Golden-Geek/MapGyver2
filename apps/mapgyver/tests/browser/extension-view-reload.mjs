import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { cp, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const viewId = 'studio.views:meter';
const provider = 'studio.views:view-count';

export async function verifyHeadlessReload(fixture, directory, uuids) {
	const listener = createServer().listen(0, '127.0.0.1');
	await once(listener, 'listening');
	const { port } = listener.address();
	await new Promise((resolve) => listener.close(resolve));
	const stop = path.join(directory, 'headless.stop');
	const child = spawn(path.resolve(fixture), [
		'--headless', '--no-frontend', '--no-remote', '--automation-shutdown-file', stop
	], {
		windowsHide: true,
		env: {
			...process.env, APPDATA: path.join(directory, 'profile'), LOCALAPPDATA: path.join(directory, 'local'),
			GC_UI_BIND: `127.0.0.1:${port}`, GOLDEN_LEVEL_WORKBENCH_FIXTURE: '1', GOLDEN_EXTENSION_FIXTURE_GATE: directory
		}
	});
	const exited = once(child, 'close');
	exited.catch(() => {});
	let log = '';
	for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => { log += data; });
	const watchdog = setTimeout(() => child.kill(), 20_000);
	let token;
	const post = async (route, body) => {
		const response = await fetch(`http://127.0.0.1:${port}/api/ui/${route}`, {
			method: 'POST',
			headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(3000)
		});
		const result = await response.json();
		assert(response.ok, `${route} returned ${response.status}: ${JSON.stringify(result)}`);
		return result;
	};
	try {
		const deadline = Date.now() + 12000;
		while (!token) {
			assert.equal(child.exitCode, null, log);
			try {
				token = (await post('session', {})).token;
			} catch (error) {
				if (Date.now() >= deadline) throw error;
				await delay(40);
			}
		}
		const document = path.join(directory, 'restored-viewport-project.json');
		assert.equal((await post('project-load', { path: document })).path, document);
		const graph = await post('snapshot', { scope: 'wholeGraph' });
		const gains = uuids.map((uuid) => {
			const item = graph.nodes.find((node) => node.uuid === uuid);
			return graph.nodes.find((node) => item.children.includes(node.node_id) && node.decl_id === 'gain').data.param.value.Float;
		});
		assert.deepEqual(gains, [6, 7]);
		const level = graph.nodes.find(({ node_type }) => node_type === 'level');
		const choice = graph.nodes.find(({ decl_id }) => decl_id === 'level_transform');
		assert((await post('intent', { kind: 'setParam', node: choice.node_id, value: { Enum: provider }, behaviour: 'Coalesce' })).success);
		const receipt = await post('intent', {
			kind: 'invokeAppOperation', namespace: 'golden.extension-command', operation: 'invoke',
			payload: { id: 'fixture.core:apply-level', target: level.uuid }
		});
		assert(receipt.success, JSON.stringify(receipt));
		assert.equal(receipt.result.value.implementation, provider);
		assert.equal(receipt.result.value.output.value, 4);
		return { gains, commandValue: receipt.result.value.output.value };
	} finally {
		await writeFile(stop, 'stop');
		try {
			assert.deepEqual(await exited, [0, null], log);
		} finally {
			clearTimeout(watchdog);
			await writeFile(path.join(directory, 'headless.log'), log);
		}
	}
}

export async function verifyViewReload({
	page, directory, portableTool, alpha, beta, gainAt, query, request, edit, snapshot,
	manager, button, dialog, tab, show, open, canvas, output, beginDrag, moveDrag
}) {
	const status = async () => (await page.evaluate(() =>
		window.__TAURI_INTERNALS__.invoke('manage_extensions', { request: { kind: 'status' } })
	)).status;
	const unrelated = (await status()).active['studio.levels'];
	assert(unrelated, 'The unrelated Level package must be active');
	const baseline = await snapshot();
	const project = path.join(directory, 'view-source');
	await cp(path.resolve('golden/crates/golden_extensions/tests/fixtures/viewport-view'), project, { recursive: true });
	const manifest = path.join(project, 'extension.ts');
	const module = path.join(project, 'meter.ts');
	const meter = await readFile(module, 'utf8');
	await writeFile(manifest, (await readFile(manifest, 'utf8')).replace("'1.0.0'", "'1.0.1'"));
	await writeFile(path.join(project, 'renderer-fault.ts'), 'export function fail(): never {\n  throw new Error("Renderer fixture");\n}\n');
	const marked = (label) => meter.replace("const revisionSuffix = '';", `const revisionSuffix = ' | ${label}';`);
	await writeFile(module, marked('live one'));

	await manager('Active');
	await dialog.getByText('Requested permissions', { exact: true }).waitFor();
	await button('Development').click();
	for (const name of [/project read.*meter/i, /command.*meter/i, /project write.*meter/i]) {
		await dialog.getByRole('checkbox', { name }).check();
	}
	await button('Start Development').click();
	const address = dialog.getByRole('textbox', { name: 'Connection address' });
	await address.waitFor();
	const tool = path.resolve(portableTool);
	const env = { ...process.env, PATH: path.join(process.env.SystemRoot, 'System32') };
	for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'GOLDEN_EXTENSION_ARCHIVE', 'GOLDEN_EXTENSION_TEST', 'GOLDEN_EXTENSION_SDK_ARCHIVE'])
		delete env[name];
	const author = spawn(path.join(tool, 'bin', 'node.exe'), [
		path.join(tool, 'node_modules', '@golden', 'extension-tool', 'cli.mjs'),
		'dev', project, '--connect', await address.inputValue(), '--json'
	], { cwd: directory, windowsHide: true, env });
	const exited = once(author, 'close');
	exited.catch(() => {});
	let authorLog = '';
	for (const stream of [author.stdout, author.stderr]) stream.on('data', (data) => { authorLog += data; });
	const watchdog = setTimeout(() => author.kill(), 65_000);
	const activeOutput = (text) => output.filter({ hasText: text }).waitFor();
	const descriptor = async () => (await query('extension-views')).find(({ id }) => id === viewId);
	const visibleViewport = page.getByRole('application', { name: 'Level Meter viewport', exact: true }).filter({ visible: true });

	async function waitGraph(predicate) {
		const deadline = Date.now() + 6000;
		do {
			const current = await snapshot();
			if (predicate(current)) return current;
			await delay(30);
		} while (Date.now() < deadline);
		throw new Error('The reloaded gesture did not settle.');
	}

	try {
		await dialog.getByRole('status', { name: 'Development status' })
			.filter({ hasText: 'Development revision applied' }).waitFor();
		await button('Close').click();
		await show(alpha, 6);
		await activeOutput('live one');

		const level = baseline.nodes.find(({ node_type }) => node_type === 'level');
		const choice = baseline.nodes.find(({ decl_id }) => decl_id === 'level_transform');
		const call = async (expected) => {
			const result = await query('intent', {
				kind: 'invokeAppOperation', namespace: 'golden.extension-command', operation: 'invoke',
				payload: { id: 'fixture.core:apply-level', target: level.uuid }
			});
			assert(result.success, JSON.stringify(result));
			assert.equal(result.result.value.implementation, provider);
			assert.equal(result.result.value.output.value, expected);
			await edit({ kind: 'undo' });
		};
		await edit({ kind: 'setParam', node: choice.node_id, value: { Enum: provider }, behaviour: 'Coalesce' });
		await call(4);
		for (const expected of [5, 6]) {
			await tab(beta).getByRole('button', { name: 'Close panel' }).click();
			await open(beta, 7);
			await activeOutput('live one');
			await call(expected);
		}
		await edit({ kind: 'undo' });
		await show(alpha, 6);
		assert.equal((await snapshot()).history.undo_len, baseline.history.undo_len);
		const shells = page.locator('iframe[title="Level Meter"]');
		const oldFrames = await shells.elementHandles();
		assert(oldFrames.length >= 1);
		const tabs = page.locator('[data-panel-type="extension-view"]');
		const tabOrder = await tabs.allTextContents();
		const before = await descriptor();
		const projection = {
			id: before.id, generation: before.generation, projectGeneration: String(baseline.project_generation),
			target: alpha.uuid, targetNode: String(alpha.node_id), includeSource: true
		};
		const attached = {
			...projection, includeSource: false,
			attachment: (await query('extension-view', projection)).attachment
		};
		assert.equal((await request('extension-view/failure', {
			view: projection, position: { line: 1, column: 1 }
		})).ok, false);

		const camera = await canvas.boundingBox();
		await page.mouse.move(camera.x + camera.width * 0.3, camera.y + camera.height * 0.5);
		await page.mouse.down({ button: 'middle' });
		await page.mouse.move(camera.x + camera.width * 0.3 + 25, camera.y + camera.height * 0.5);
		await page.mouse.up({ button: 'middle' });
		await visibleViewport.focus();
		const movedCamera = await canvas.boundingBox();
		assert(movedCamera.x > camera.x + 15);
		const viewportHandle = await visibleViewport.elementHandle();
		await beginDrag(page, canvas);
		await moveDrag(page, canvas, 0.8);
		const prefix = await waitGraph((current) => Math.abs(gainAt(current) - 8) < 0.1);
		assert.equal(prefix.history.undo_len, baseline.history.undo_len);

		await writeFile(module, 'const broken: = 1;\n' + marked('live one'));
		const failureDeadline = Date.now() + 9000;
		while (!authorLog.includes('"event":"buildFailed"')) {
			assert(Date.now() < failureDeadline, 'The author tool did not report the failed build');
			await delay(30);
		}
		assert.equal((await descriptor()).generation, before.generation);
		for (const frame of oldFrames) assert(await frame.evaluate((element) => element.isConnected));
		assert.equal((await snapshot()).history.undo_len, baseline.history.undo_len);

		const failing = "import { fail } from './renderer-fault';\n" + marked('live two')
			.replace('const gain = fields.gain;', "if (title === 'Beta') fail();\n\tconst gain = fields.gain;");
		await writeFile(module, failing);
		await activeOutput('live two');
		assert(await viewportHandle.evaluate((element) => element.isConnected && document.activeElement === element));
		assert(Math.abs((await canvas.boundingBox()).x - movedCamera.x) < 1);
		assert.deepEqual(await tabs.allTextContents(), tabOrder);
		for (const frame of oldFrames) assert.equal(await frame.evaluate((element) => element.isConnected), false);
		const replacement = await descriptor();
		assert.notEqual(replacement.generation, before.generation);
		assert.deepEqual((await status()).active['studio.levels'], unrelated);
		assert.equal((await request('extension-view', attached)).ok, false);
		assert.equal((await request('extension-view/failure', { view: attached, position: { line: 1, column: 1 } })).ok, false);

		await moveDrag(page, canvas, 0.98);
		await page.mouse.up();
		const retired = await waitGraph((current) => current.history.undo_len === baseline.history.undo_len + 1);
		assert.equal(gainAt(retired), gainAt(prefix));
		await edit({ kind: 'undo' });
		await show(alpha, 6);
		await tab(beta).click();
		await activeOutput('The isolated viewport stopped responding.');
		await page.getByText('Renderer source location', { exact: true }).click();
		const source = page.getByText(/^renderer-fault\.ts:2:\d+$/);
		await source.waitFor();
		const rendererSource = await source.textContent();

		await show(alpha, 6);
		await manager('Development active');
		await button('Development').click();
		await button('Stop Development').click();
		await button('Start Development').waitFor();
		assert.deepEqual(await exited, [0, null], authorLog);
		await button('Close').click();
		await show(beta, 7);
		assert.deepEqual((await status()).active['studio.levels'], unrelated);
		return { rendererSource, continuousCalls: 3, failedBuildKeptViews: true, preservedCameraAndFocus: true, lateDragRejected: true };
	} finally {
		clearTimeout(watchdog);
		if (author.exitCode === null && author.signalCode === null) author.kill();
		await exited;
		await writeFile(path.join(directory, 'author.log'), authorLog);
	}
}
