import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { contentLock } from './content-lock.mjs';

const native = await openNativeEditor();
const { page } = native;
const pageErrors = [];
page.on('pageerror', (error) => pageErrors.push(String(error)));
let token;
let hold = null;
let holdAfterInspector = null;
const held = [];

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
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}
async function edit(namespace, payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
async function wait(read, expected, label) {
	const deadline = Date.now() + 7000;
	for (;;) {
		const value = await read();
		if (expected(value)) return value;
		assert(Date.now() < deadline, `${label}: ${JSON.stringify(value)}`);
		await delay(35);
	}
}
function resumeReads() {
	hold = null;
	for (const { message, server } of held.splice(0)) server.send(message);
}
const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });

try {
	// Let the initial workbench mount before reloading with the test transport hook.
	await tab('Screens').waitFor();
	await page.routeWebSocket('**', (socket) => {
		const server = socket.connectToServer();
		socket.onMessage((message) => {
			const frame = JSON.parse(String(message));
			// The intent lane is ordered. Let the Inspector finish its compound edit before
			// holding the next projection, so an open edit group cannot cause a false failure.
			if (
				frame.kind === 'intent' &&
				frame.intent.kind === 'endEdit' &&
				frame.intent.client_edit_id.startsWith('param-enum')
			) {
				hold = holdAfterInspector;
				holdAfterInspector = null;
			}
			if (
				frame.kind === 'intent' &&
				frame.intent.kind === 'invokeAppOperation' &&
				frame.intent.payload?.kind === hold
			) {
				held.push({ message, server });
			} else server.send(message);
		});
	});
	await page.reload();
	token = (await post('/api/ui/session', {})).token;
	const label = 'Control availability Matrix';
	const { reference } = await edit('media', { kind: 'CreateMedia', media_kind: 'Matrix', label });
	const matrix = (operation) =>
		edit('media', { kind: 'Matrix', media: reference.media, edit: operation });
	const {
		snapshot: {
			columns: [first]
		}
	} = await matrix({ kind: 'Inspect' });
	const { screen, surface } = await edit('screens', {
		kind: 'CreateScreen',
		label: 'Control availability Screen'
	});
	const screenOperation = (operation) => edit('screens', operation);
	const inspectScreen = () =>
		screenOperation({
			kind: 'InspectEditor',
			query: {
				editor: 'Screen',
				selected: surface.surface,
				document: null,
				locked: null,
				retained: null,
				surface: null
			}
		});
	await tab('Screens').click();
	await page.getByRole('button', { name: 'Control availability Screen', exact: true }).click();
	await tab('Screen Warping').click();
	const warp = page.locator('[data-panel-id="screen-warp"]');
	await warp.locator(`polygon[data-surface-drop-target="${surface.surface}"]`).press('Enter');
	await wait(
		() => warp.getAttribute('data-surface-target'),
		(id) => id === surface.surface,
		'Selected Surface'
	);
	await (await contentLock(warp)).click();
	await tab('Medias').click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: label, exact: true })
		.click();
	const graph = () => post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const { nodes } = await graph();
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const parameters = nodes
		.find((node) => node.uuid === reference.media)
		.children.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	const waitParameter = parameters.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters/navigation_wait');
	const waitOption = page.locator(
		`.parameter-inspector[data-node-id="${waitParameter.node_id}"] select`
	);
	await tab('Screen Warping').click();
	const gridPattern = warp.getByRole('button', { name: 'Grid test pattern', exact: true });
	await wait(() => gridPattern.isEnabled(), Boolean, 'Screen controls ready');
	holdAfterInspector = 'InspectEditor';
	await waitOption.selectOption('First Media End');
	await wait(() => held.length, Boolean, 'Screen projection held after Inspector edit');
	assert(await warp.getByRole('button', { name: 'Corners', exact: true }).isEnabled());
	await wait(() => gridPattern.isEnabled(), Boolean, 'Screen toolbar usable without a read');
	await gridPattern.click();
	assert(held.length > 0);
	resumeReads();
	await wait(
		async () => (await inspectScreen()).page.all_surfaces_grid,
		(value) => value === true,
		'Screen command clicked while refreshing applied'
	);

	await tab('Matrix').click();
	const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
	const play = grid.getByRole('button', { name: `Launch ${first.label}`, exact: true });
	await wait(() => play.isEnabled(), Boolean, 'Matrix controls ready');
	assert.equal(await grid.locator('[data-matrix-navigation-row]').count(), 1);
	holdAfterInspector = 'InspectMatrixEditor';
	await waitOption.selectOption('All Media End');
	await wait(() => held.length, Boolean, 'Matrix projection held after Inspector edit');
	assert(await grid.getByRole('button', { name: 'Trigger Stop All', exact: true }).isEnabled());
	assert(await grid.getByRole('button', { name: 'Next Column', exact: true }).isEnabled());
	await wait(
		() => grid.getByRole('button', { name: 'Add Column or Column Group', exact: true }).isEnabled(),
		Boolean,
		'Matrix grid editing usable without a read'
	);
	assert(
		await play.isEnabled(),
		'a Matrix Inspector edit does not disable transport during a read'
	);
	await play.click();
	assert(held.length > 0);
	resumeReads();
	await wait(
		async () => (await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column,
		(value) => value === first.id,
		'Matrix transport clicked while refreshing applied'
	);
	assert.deepEqual(pageErrors, []);
	console.log(
		'Screen Warping and Matrix commands stay available during delayed Inspector refreshes'
	);
} finally {
	resumeReads();
	await native.close();
}
