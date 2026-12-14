// Shared preset authoring through MapGyver's normal desktop startup.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const native = await openNativeEditor({ development: process.env.MAPGYVER_TEST_DEV === '1' });
const { page } = native;
page.setDefaultTimeout(8000);
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
let token;
let stage = 'desktop startup';

async function post(route, body) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		signal: AbortSignal.timeout(8000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert(response.ok, `${route}: ${JSON.stringify(result)}`);
	return result;
}

async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

async function operation(namespace, operation, payload) {
	return (await intent({ kind: 'invokeAppOperation', namespace, operation, payload })).result.value;
}

const media = (payload) => operation('mapgyver.media', 'edit', payload);
const presets = (operationName, payload) => operation('golden.presets', operationName, payload);
const graph = () => post('snapshot', { scope: 'wholeGraph' });

async function wait(read) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const result = await read();
		if (result) return result;
		assert(Date.now() < deadline, `Timed out during ${stage}`);
		await delay(40);
	}
}

function child(graph, parent, declaration) {
	const node = graph.nodes.find(
		(node) => parent.children.includes(node.node_id) && node.decl_id === declaration
	);
	assert(node, `Missing ${declaration}`);
	return node;
}

try {
	token = (await post('session', {})).token;
	assert.equal(
		(await graph()).nodes.filter((node) => node.node_type === 'preset_manager').length,
		1
	);
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Show Matrix'
	});
	const { reference: solid } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Wash'
	});
	const matrix = (edit) => media({ kind: 'Matrix', media: reference.media, edit });
	const inspect = async () => (await matrix({ kind: 'Inspect' })).snapshot;
	const playback = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot;
	const original = await inspect();
	const [firstColumn, sceneColumn] = original.columns.map((column) => column.id);
	const firstLayer = original.items.find((item) => item.id.kind === 'Layer');
	assert(firstColumn && sceneColumn && firstLayer);
	await matrix({
		kind: 'SetCells',
		assignments: [{ layer: firstLayer.id.id, column: sceneColumn, source: solid }]
	});
	await matrix({ kind: 'LaunchColumn', column: sceneColumn, mode: 'Cut' });
	const stored = await inspect();

	stage = 'prepare a Matrix member and enable loaded-state capture';
	const { membership } = await presets('edit', {
		kind: 'addMember',
		source: reference.media,
		destination: { kind: 'newGroup', label: 'Show cues' }
	});
	const authoring = await graph();
	const group = authoring.nodes.find((node) => node.uuid === membership.group);
	assert(group);
	const folder = child(authoring, group, 'presets');
	const { created_node: preset } = await intent({
		kind: 'createUserItem',
		parent: folder.node_id,
		node_type: 'preset',
		label: 'Opening cue',
		initial_params: []
	});
	for (const [name, value] of [
		['loaded', { Bool: true }],
		['loaded-transition', { Enum: 'Cut' }]
	]) {
		await presets('edit', {
			kind: 'setMemberOption',
			preset: preset.uuid,
			member: membership.member,
			option: { kind: 'provider', name },
			value
		});
	}

	stage = 'capture from the desktop Preset Manager';
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Preset Manager', exact: true }).click();
	const manager = page.getByRole('region', { name: 'Preset Manager', exact: true });
	await manager.getByRole('button', { name: 'Opening cue', exact: true }).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Save', exact: true }).click();
	await page.getByRole('dialog', { name: 'Save preset' }).getByRole('button', { name: 'Include All', exact: true }).click();
	await wait(async () => {
		const result = await presets('inspect', {
			kind: 'preset',
			preset: preset.uuid,
			after: null,
			limit: 64
		});
		return result.rows.some(
			(row) =>
				row.target.aspect === 'matrix-loaded-column' && row.value?.Reference?.uuid === sceneColumn
		);
	});

	stage = 'recall authored order and playback from the desktop';
	await matrix({
		kind: 'MoveItem',
		item: firstLayer.id,
		parent: null,
		after: stored.items.at(-1).id
	});
	const changed = await inspect();
	assert.notDeepEqual(
		changed.items.map((item) => item.id),
		stored.items.map((item) => item.id)
	);
	await matrix({ kind: 'LaunchColumn', column: firstColumn, mode: 'Cut' });
	await manager.getByRole('button', { name: 'Opening cue', exact: true }).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Set', exact: true }).click();
	const recalled = await wait(async () => {
		const current = await playback();
		return current.desired_column === sceneColumn && current;
	});
	assert.equal(recalled.transition.duration_ms, 0);
	assert.deepEqual(
		(await inspect()).items.map((item) => item.id),
		stored.items.map((item) => item.id)
	);
	assert.deepEqual((await inspect()).cells, stored.cells);
	await intent({ kind: 'undo' });
	assert.deepEqual(
		(await inspect()).items.map((item) => item.id),
		changed.items.map((item) => item.id)
	);
	assert.equal((await playback()).launch_id, recalled.launch_id);
	await intent({ kind: 'redo' });
	assert.deepEqual(
		(await inspect()).items.map((item) => item.id),
		stored.items.map((item) => item.id)
	);

	stage = 'reopen a saved project and recall the same cue through automation';
	const authored = await graph();
	const matrixNode = authored.nodes.find((node) => node.uuid === reference.media);
	const settings = child(authored, matrixNode, 'parameters');
	const playAtLoad = child(authored, settings, 'parameters/matrix_play_at_load');
	await intent({
		kind: 'setParam',
		node: playAtLoad.node_id,
		value: { Bool: true },
		behaviour: 'Append'
	});
	const project = path.join(directory, 'desktop-presets.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await post('project-load', { path: project });
	await page.getByRole('banner').getByText('desktop-presets.mapgyver', { exact: true }).waitFor();
	assert.equal((await playback()).desired_column, firstColumn);
	await presets('edit', {
		kind: 'recall',
		preset: preset.uuid,
		mode: 'immediate',
		scope: { kind: 'all' }
	});
	assert.equal((await playback()).desired_column, sceneColumn);
	assert.deepEqual((await inspect()).cells, stored.cells);
	assert.deepEqual(errors, []);

	const result = {
		passed: true,
		checks: [
			'native startup',
			'Matrix provider options',
			'desktop capture and recall',
			'authored-only Undo and Redo',
			'stable Cells',
			'save and reopen',
			'Play at Load',
			'automation recall'
		]
	};
	await page.screenshot({ path: path.join(directory, 'native-matrix-presets.png') });
	await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	console.log(JSON.stringify(result));
} catch (error) {
	await page.screenshot({ path: path.join(directory, 'failed-native-check.png') }).catch(() => {});
	throw new Error(`${stage}\n${native.log()}`, { cause: error });
} finally {
	await native.close();
}
