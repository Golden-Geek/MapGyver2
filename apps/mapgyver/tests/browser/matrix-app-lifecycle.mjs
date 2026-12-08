import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const host = await openNativeEditor();
let token;
let endpoint;
async function post(route, body) {
	const response = await fetch(host.base + route, {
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

const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
const findChild = (nodes, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
async function waitFor(read, expected, label) {
	const deadline = Date.now() + 8500;
	for (;;) {
		const actual = await read();
		if (actual === expected) return;
		assert(Date.now() < deadline, `${label} returned ${actual}, expected ${expected}`);
		await delay(35);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const label = 'App lifecycle review';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Matrix', label });
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const apps = (operation) => edit({ kind: 'Applications', edit: operation });
	const {
		columns: [standalone, nested, cellColumn],
		items: [layer]
	} = (await matrix({ kind: 'Inspect' })).snapshot;
	const { group } = await matrix({ kind: 'AddColumnGroup', parent: null, label: 'Managed group' });
	await matrix({
		kind: 'MoveColumnItem',
		item: { kind: 'Column', id: nested.id },
		parent: group,
		after: null
	});
	const { cell } = await matrix({ kind: 'EnsureCell', layer: layer.id.id, column: cellColumn.id });
	const { columns: neutralIds } = await matrix({ kind: 'AddColumns', parent: null, count: 2 });
	const [neutral, otherNeutral] = (await matrix({ kind: 'Inspect' })).snapshot.columns.filter(
		({ id }) => neutralIds.includes(id)
	);

	for (const application of [standalone.id, group, cell]) {
		const { snapshot } = await apps({ kind: 'Inspect', application });
		await apps({
			kind: 'Configure',
			application,
			definition: {
				...snapshot.definition,
				executable: path.resolve('target/debug/application_process_fixture.exe'),
				window: 'Hidden',
				readiness: {
					kind: 'Spout',
					sender: `No sender ${randomUUID()}`,
					first_frame: false,
					timeout_ms: 10000
				},
				stop: { graceful_ms: 2000, retirement_ms: 5000 }
			}
		});
	}

	const { page } = host;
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
	const allBadges = grid.locator('[data-app-lifecycle]');
	const unavailable = (scope) =>
		scope.getByRole('img', { name: 'OSCQuery unavailable', exact: true });
	const stop = grid.getByRole('button', { name: 'Trigger Stop All', exact: true });
	const columnHeader = (column) =>
		grid.locator(`[role="columnheader"][data-column-id="${column.id}"]`);
	const cellButton = grid.locator(`[data-cell-id="${cell}"]`);
	const playCell = grid.getByRole('button', {
		name: `Play ${layer.label} / ${cellColumn.label}`,
		exact: true
	});
	const launch = (column) =>
		columnHeader(column)
			.getByRole('button', { name: `Launch ${column.label}`, exact: true })
			.click();
	await grid.waitFor();
	assert.equal(await allBadges.count(), 0, 'configured but idle apps have no transient badges');
	assert.equal(await unavailable(grid).count(), 0, 'offline configurations never warn');
	const nodes = await graph();
	const parameters = (owner) =>
		findChild(
			nodes,
			findChild(
				nodes,
				nodes.find((node) => node.uuid === owner),
				'app_control'
			),
			'parameters'
		);
	const stateParam = (owner) => findChild(nodes, parameters(owner), 'parameters/state');
	const readState = (owner) => async () =>
		(await graph()).find((node) => node.uuid === stateParam(owner).uuid)?.data.param.value.Enum;
	for (const owner of [standalone.id, group, cell, reference.media]) {
		const { param } = stateParam(owner).data;
		assert.equal(param.read_only, true);
		assert.deepEqual(
			param.constraints.enum_options.map(({ variant_id }) => variant_id),
			['Offline', 'Launching', 'Running', 'Connected', 'Quitting']
		);
		assert.equal(param.value.Enum, 'Offline');
	}

	for (const [appId, owner, play, release] of [
		[standalone.id, columnHeader(standalone), () => launch(standalone), () => launch(neutral)],
		[
			group,
			grid.locator(`[data-column-group-id="${group}"]`),
			() => launch(nested),
			() => stop.click()
		],
		[cell, cellButton, () => playCell.click(), () => stop.click()]
	]) {
		await play();
		const starting = owner.locator('[data-app-lifecycle="launching"]');
		await starting.waitFor();
		assert.equal((await starting.textContent()).trim(), '');
		assert.equal(await starting.getAttribute('aria-label'), 'App launching');
		assert.equal(await starting.getAttribute('title'), 'App launching');
		assert.equal(await readState(appId)(), 'Launching');
		assert.equal(await allBadges.count(), 1);
		await release();
		const quitting = owner.locator('[data-app-lifecycle="quitting"]');
		await quitting.waitFor();
		assert.equal((await quitting.textContent()).trim(), '');
		assert.equal(await quitting.getAttribute('aria-label'), 'App quitting');
		assert.equal(await readState(appId)(), 'Quitting');
		await allBadges.waitFor({ state: 'detached' });
		await waitFor(readState(appId), 'Offline', 'state after process retirement');
	}
	const { snapshot: rootApp } = await apps({ kind: 'Inspect', application: reference.media });
	await apps({
		kind: 'Configure',
		application: reference.media,
		definition: {
			...rootApp.definition,
			executable: path.resolve('target/debug/application_process_fixture.exe'),
			window: 'Hidden'
		}
	});
	endpoint = createServer((request, response) => {
		response.setHeader('Content-Type', 'application/json');
		response.end(
			JSON.stringify(
				request.url === '/?HOST_INFO'
					? { NAME: 'Lifecycle fixture' }
					: { FULL_PATH: '/', CONTENTS: {} }
			)
		);
	});
	endpoint.listen(0, '127.0.0.1');
	await once(endpoint, 'listening');
	const port = endpoint.address().port;
	await new Promise((resolve) => endpoint.close(resolve));
	const osc = findChild(nodes, parameters(reference.media), 'parameters/oscquery');
	for (const [field, value] of [
		['oscquery_mode', { Enum: 'LocalPort' }],
		['oscquery_port', { Int: port }]
	]) {
		const parameter = findChild(nodes, osc, `parameters/oscquery/${field}`);
		const ack = await post('/api/ui/intent', {
			kind: 'setParam',
			node: parameter.node_id,
			value,
			behaviour: 'Coalesce'
		});
		assert(ack.success, JSON.stringify(ack));
	}
	const rootToolbar = grid.getByRole('toolbar', { name: 'Matrix actions', exact: true });
	const historyBeforePlayback = (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history;
	await rootToolbar.evaluate((toolbar) => {
		window.sawStartupWarning = false;
		new MutationObserver(() => {
			if (toolbar.querySelector('.oscquery-status.unavailable')) window.sawStartupWarning = true;
		}).observe(toolbar, { childList: true, subtree: true, attributes: true });
	});
	const matrixProcess = async () =>
		(await apps({ kind: 'InspectRuntime' })).snapshot.applications.find(
			({ phase, consumers }) =>
				phase === 'Ready' && consumers.some(({ application }) => application === reference.media)
		);
	await matrix({ kind: 'LaunchColumn', column: neutral.id, mode: 'Cut' });
	await rootToolbar.locator('[data-app-lifecycle="launching"]').waitFor();
	await waitFor(readState(reference.media), 'Running', 'ordinary fast process with no endpoint');
	assert.equal(await unavailable(rootToolbar).count(), 0, 'connection grace is quiet');
	endpoint.listen(port, '127.0.0.1');
	await once(endpoint, 'listening');
	await rootToolbar.getByRole('img', { name: 'OSCQuery connected', exact: true }).waitFor();
	await waitFor(readState(reference.media), 'Connected', 'late OSCQuery endpoint');
	assert.equal(
		await page.evaluate(() => window.sawStartupWarning),
		false,
		'no warning flash during a normal startup'
	);
	const deadline = Date.now() + 7000;
	let initial;
	while (!(initial = await matrixProcess())) {
		assert(Date.now() < deadline, 'Matrix-owned process never became ready');
		await delay(35);
	}
	await matrix({ kind: 'LaunchColumn', column: otherNeutral.id, mode: 'Cut' });
	await columnHeader(otherNeutral).getByRole('img', { name: 'Requested column' }).waitFor();
	for (let sample = 0; sample < 5; sample++) {
		await delay(80);
		const process = await matrixProcess();
		assert.equal(
			process?.process_id,
			initial.process_id,
			'Matrix App Control keeps its process across Columns'
		);
		assert.equal(process?.launch, initial.launch);
	}
	await new Promise((resolve) => endpoint.close(resolve));
	await waitFor(readState(reference.media), 'Running', 'OSCQuery endpoint loss');
	assert.equal(
		await unavailable(rootToolbar).count(),
		0,
		'brief disconnects also get a grace period'
	);
	await unavailable(rootToolbar).waitFor({ timeout: 8000 });
	assert.deepEqual(
		(await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history,
		historyBeforePlayback,
		'state feedback does not enter Undo history'
	);
	const project = path.join(host.directory, 'matrix-app.mapgyver');
	const { snapshot: beforeSave } = await apps({ kind: 'Inspect', application: reference.media });
	assert((await post('/api/ui/project-save', { path: project })).ok);
	await stop.click();
	await unavailable(rootToolbar).waitFor({ state: 'detached' });
	await waitFor(readState(reference.media), 'Offline', 'stopping clears the OSCQuery warning');
	await post('/api/ui/project-load', { path: project });
	const loaded = await graph();
	const loadedOwner = loaded.find((node) => node.uuid === reference.media);
	const loadedApp = findChild(loaded, loadedOwner, 'app_control');
	const loadedParameters = findChild(loaded, loadedApp, 'parameters');
	assert.equal(
		findChild(loaded, loadedParameters, 'parameters/state').data.param.value.Enum,
		'Offline'
	);
	const { snapshot: afterLoad } = await apps({ kind: 'Inspect', application: reference.media });
	assert.deepEqual(
		afterLoad.definition,
		beforeSave.definition,
		'Matrix process settings survive reload'
	);
	const legacy = JSON.parse(await readFile(project, 'utf8'));
	function findOwner(node) {
		if (node.uuid === reference.media) return node;
		for (const child of node.children ?? []) {
			const found = findOwner(child);
			if (found) return found;
		}
	}
	const savedOwner = findOwner(legacy.root);
	assert(savedOwner.children.some((node) => node.meta?.decl_id === 'app_control'));
	savedOwner.children = savedOwner.children.filter((node) => node.meta?.decl_id !== 'app_control');
	const legacyPath = path.join(host.directory, 'legacy-matrix.mapgyver');
	await writeFile(legacyPath, JSON.stringify(legacy));
	assert.equal((await post('/api/ui/project-load', { path: legacyPath })).path, legacyPath);
	const { snapshot: migrated } = await apps({ kind: 'Inspect', application: reference.media });
	assert.equal(migrated.definition.executable, null, 'older Matrices gain an empty App Control');
	console.log(
		'App Control State, Matrix lifecycle icons, delayed OSCQuery warning and clean reload passed.'
	);
} catch (error) {
	const runtime = await edit({ kind: 'Applications', edit: { kind: 'InspectRuntime' } }).catch(
		() => null
	);
	console.error(JSON.stringify(runtime), host.log().slice(-1000));
	throw error;
} finally {
	if (endpoint?.listening) await new Promise((resolve) => endpoint.close(resolve));
	await host.close();
}
