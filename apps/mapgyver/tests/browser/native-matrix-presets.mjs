// Shared preset authoring through MapGyver's normal desktop startup.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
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

	stage = 'show the current cue across the Preset Matrix and Outliner';
	const { created_node: nextPreset } = await intent({
		kind: 'createUserItem',
		parent: preset.node_id,
		node_type: 'preset',
		label: 'Second cue',
		initial_params: []
	});
	await page.getByRole('button', { name: 'Add panel in this group' }).nth(2).click();
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	const presetMatrix = page.getByRole('region', { name: 'Preset Matrix', exact: true });

	async function assertCurrentCue(cue, activeLabel, inactiveLabel) {
		await wait(async () =>
			(await presets('inspect', { kind: 'forSource', source: reference.media })).lastLoaded === cue.uuid
		);
		assert.equal((await graph()).last_loaded_preset, cue.uuid);
		await manager.locator('button[aria-current="true"]').filter({ hasText: activeLabel }).waitFor();
		await presetMatrix
			.locator('[role="columnheader"][aria-current="true"]')
			.filter({ hasText: activeLabel })
			.waitFor();
		for (const [region, role] of [[manager, 'button'], [presetMatrix, 'columnheader']]) {
			assert.equal(
				await region.getByRole(role, { name: inactiveLabel, exact: true }).getAttribute('aria-current'),
				null
			);
		}
	}

	await assertCurrentCue(preset, 'Opening cue', 'Second cue');
	await manager.getByRole('button', { name: 'Load Second cue', exact: true }).click();
	await assertCurrentCue(nextPreset, 'Second cue', 'Opening cue');
	await manager.getByRole('button', { name: 'Direct Load Opening cue', exact: true }).click();
	await assertCurrentCue(preset, 'Opening cue', 'Second cue');

	stage = 'edit the live member independently of saved preset values';
	const authored = await graph();
	const matrixNode = authored.nodes.find((node) => node.uuid === reference.media);
	const settings = child(authored, matrixNode, 'parameters');
	const playAtLoad = child(authored, settings, 'parameters/matrix_play_at_load');
	await presets('edit', {
		kind: 'addMember',
		source: playAtLoad.uuid,
		destination: { kind: 'existingGroup', group: group.uuid }
	});
	const liveMember = presetMatrix.getByRole('rowheader', { name: playAtLoad.meta.label, exact: true });
	assert.equal(await liveMember.getByRole('button', { name: /Expand/ }).count(), 0);
	const liveValue = liveMember.getByRole('checkbox');
	await liveValue.waitFor();
	assert.equal(await liveValue.isChecked(), false);
	await liveValue.check();
	await wait(async () =>
		(await graph()).nodes.find((node) => node.uuid === playAtLoad.uuid)?.data.param?.value.Bool === true
	);
	const saved = await presets('inspect', { kind: 'preset', preset: preset.uuid, after: null, limit: 64 });
	assert.equal(saved.rows.some((row) => row.target.node === playAtLoad.uuid), false);

	stage = 'reopen a saved project and recall the same cue through automation';
	const project = path.join(directory, 'desktop-presets.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	const legacy = JSON.parse(await readFile(project, 'utf8'));
	function stripLoadTriggers(node) {
		if (node.uuid === nextPreset.uuid) {
			node.children = node.children.filter(
				(entry) => !['load', 'direct_load'].includes(entry.meta.decl_id)
			);
		}
		for (const entry of node.children ?? []) stripLoadTriggers(entry);
	}
	stripLoadTriggers(legacy.root);
	await writeFile(project, JSON.stringify(legacy));
	await post('project-new', {});
	await post('project-load', { path: project });
	await page.getByRole('banner').getByText('desktop-presets.mapgyver', { exact: true }).waitFor();
	assert.equal((await playback()).desired_column, firstColumn);
	assert.equal((await graph()).last_loaded_preset, undefined);
	assert.equal(await manager.locator('button[aria-current="true"]').count(), 0);
	assert.equal(await presetMatrix.locator('[role="columnheader"][aria-current="true"]').count(), 0);
	await presets('edit', {
		kind: 'recall',
		preset: preset.uuid,
		mode: 'immediate',
		scope: { kind: 'all' }
	});
	assert.equal((await playback()).desired_column, sceneColumn);
	assert.deepEqual((await inspect()).cells, stored.cells);
	await assertCurrentCue(preset, 'Opening cue', 'Second cue');

	stage = 'load another cue through its restored trigger';
	await manager.getByRole('button', { name: 'Direct Load Second cue', exact: true }).click();
	await assertCurrentCue(nextPreset, 'Second cue', 'Opening cue');
	await manager.getByRole('button', { name: 'Load Opening cue', exact: true }).click();
	await assertCurrentCue(preset, 'Opening cue', 'Second cue');

	stage = 'recover the current cue when the desktop UI reconnects';
	await manager.getByRole('button', { name: 'Direct Load Second cue', exact: true }).click();
	await assertCurrentCue(nextPreset, 'Second cue', 'Opening cue');
	await page.reload();
	await assertCurrentCue(nextPreset, 'Second cue', 'Opening cue');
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
			'automation recall',
			'current cue in the Preset Matrix and Outliner before and after reopening',
			'live Matrix member edits independent of saved values',
			'desktop UI reconnect'
		]
	};
	await page.getByText('Workspace ready', { exact: true }).waitFor({ state: 'hidden' });
	await page.screenshot({ path: path.join(directory, 'native-matrix-presets.png') });
	await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	console.log(JSON.stringify(result));
} catch (error) {
	await page.screenshot({ path: path.join(directory, 'failed-native-check.png') }).catch(() => {});
	throw new Error(`${stage}\n${native.log()}`, { cause: error });
} finally {
	await native.close();
}
