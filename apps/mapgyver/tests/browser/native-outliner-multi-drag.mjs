import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { openProjectOutliner } from './project-outliner.mjs';

const native = await openNativeEditor();
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(error.message));
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(value) {
	const ack = await post('/api/ui/intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const edit = (domain, payload) =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${domain}`,
		operation: 'edit',
		payload
	});
const snapshot = () => post('/api/ui/snapshot', { scope: 'wholeGraph' });
const tab = (name) => page.getByRole('tab').filter({ has: page.getByText(name, { exact: true }) });
const row = (panel, name) => panel.getByRole('button', { name, exact: true });
const toggle = { modifiers: ['ControlOrMeta'] };

async function expectChildren(parent, expected) {
	const deadline = Date.now() + 3000;
	let actual;
	do {
		actual = (await snapshot()).nodes.find((node) => node.node_id === parent)?.children ?? [];
		if (JSON.stringify(actual) === JSON.stringify(expected)) return;
		await delay(40);
	} while (Date.now() < deadline);
	assert.deepEqual(actual, expected);
}

try {
	// Optionally pair a fresh production UI build with the isolated desktop host.
	const builtUi = process.env.MAPGYVER_TEST_UI_DIR;
	if (builtUi) {
		const root = path.resolve(builtUi);
		await page.route(
			(url) =>
				url.origin === native.base && (url.pathname === '/' || url.pathname.startsWith('/_app/')),
			async (route) => {
				const name = new URL(route.request().url()).pathname;
				const asset = path.resolve(root, name === '/' ? 'index.html' : name.slice(1));
				assert(asset.startsWith(root + path.sep));
				await route.fulfill({ path: asset });
			}
		);
		await page.goto(native.base);
	}
	token = (await post('/api/ui/session', {})).token;
	for (const label of ['Drag A', 'Drag B', 'Drag C']) {
		await edit('media', { kind: 'CreateMedia', media_kind: 'SolidColor', label });
	}
	await edit('media', { kind: 'CreateFolder', label: 'Drag Folder', parent: null });
	const { nodes, history } = await snapshot();
	const id = (label) => nodes.find((node) => node.meta.label === label).node_id;
	const [a, b, c, folder] = ['Drag A', 'Drag B', 'Drag C', 'Drag Folder'].map(id);
	const screen = nodes.find((node) => node.node_type === 'mapgyver.screen').node_id;
	const manager = nodes.find((node) => node.children?.includes(folder));
	const screenManager = nodes.find((node) => node.children?.includes(screen));
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	const initial = manager.children;
	const moved = initial.filter((id) => id === a || id === c);
	const remaining = initial.filter((id) => !moved.includes(id));

	await tab('Screens').click();
	await page
		.locator(`.outliner-item-content[data-node-id="${screen}"] .outliner-item-label`)
		.click();
	await tab('Medias').click();
	// Select in reverse tree order and drag the first row clicked in this panel.
	await row(medias, 'Drag C').click(toggle);
	await row(medias, 'Drag A').click(toggle);
	await tab('Screens').click();
	await page.locator(`.outliner-item-content.selected[data-node-id="${screen}"]`).waitFor();
	await tab('Medias').click();
	await row(medias, 'Drag C').dragTo(row(medias, 'Drag Folder'));
	await expectChildren(folder, moved);
	await expectChildren(manager.node_id, remaining);
	await expectChildren(screenManager.node_id, screenManager.children);
	assert.equal((await snapshot()).history.undo_len, history.undo_len + 1);
	await intent({ kind: 'undo' });
	await expectChildren(manager.node_id, initial);
	await expectChildren(folder, []);
	await intent({ kind: 'redo' });
	await expectChildren(folder, moved);
	await intent({ kind: 'undo' });

	// The project-wide tree uses the same block move for a before-row drop.
	await openProjectOutliner(page);
	const project = page.getByRole('tree', { name: 'Project tree' });
	await row(project, 'Drag C').click();
	await row(project, 'Drag A').click(toggle);
	await row(project, 'Drag A').dragTo(
		project.locator(`.outliner-item-content[data-node-id="${b}"]`),
		{ targetPosition: { x: 10, y: 1 } }
	);
	await expectChildren(
		manager.node_id,
		remaining.flatMap((id) => (id === b ? [...moved, b] : [id]))
	);
	await intent({ kind: 'undo' });
	await expectChildren(manager.node_id, initial);
	assert.deepEqual(errors, []);
	console.log('Outliner drag moves the local selection in tree order with one Undo and Redo.');
} finally {
	await native.close();
}
