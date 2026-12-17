// Shared preset authoring through MapGyver's normal desktop startup.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const development = process.env.MAPGYVER_TEST_DEV === '1';
let vite;
const native = await openNativeEditor({
	development,
	prepareFrontend: development
		? async (port, directory) => {
				const { createServer } = await import('vite');
				vite = await createServer({
					root: path.resolve('apps/mapgyver/ui'),
					cacheDir: path.join(directory, 'vite-cache'),
					define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
					server: { host: '127.0.0.1', port: 0 }
				});
				await vite.listen();
				return vite.resolvedUrls.local[0];
			}
		: undefined
}).catch(async (error) => {
	await vite?.close();
	throw error;
});
const { page } = native;
page.setDefaultTimeout(development ? 15000 : 8000);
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
	const matrixMemberDefaults = await presets('inspect', {
		kind: 'memberOptions', member: membership.member, preset: null
	});
	assert.deepEqual(
		matrixMemberDefaults.options
			.filter(({ option, value }) => option.kind === 'provider' && value.Bool === true)
			.map(({ option }) => option.name),
		['ordering']
	);
	await presets('edit', {
		kind: 'capture',
		preset: preset.uuid,
		mode: { kind: 'manualSelection', members: [membership.member], slots: [] }
	});
	const initialMatrixState = await presets('inspect', {
		kind: 'preset', preset: preset.uuid, after: null, limit: 32
	});
	assert(initialMatrixState.rows.length > 0);
	assert(initialMatrixState.rows.every(({ target }) => target.aspect === 'matrix-order'));
	const initialMatrixSlots = await presets('inspect', {
		kind: 'matrixSlots', preset: preset.uuid, member: membership.member, offset: 0, limit: 32
	});
	assert.equal(initialMatrixSlots.total, 0);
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

	stage = 'capture from the desktop Presets panel';
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset', exact: true }).click();
	const manager = page.getByRole('region', { name: 'Presets', exact: true });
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
	const { created_node: encoreCue } = await intent({
		kind: 'createUserItem',
		parent: nextPreset.node_id,
		node_type: 'preset',
		label: 'Encore',
		initial_params: []
	});
	await page.getByRole('button', { name: 'Add panel in this group' }).nth(2).click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	const presetMatrix = page.locator('section[aria-label="Preset Matrix"]');

	async function assertCurrentCue(cue, activeLabel, inactiveLabel) {
		await wait(async () =>
			(await presets('inspect', { kind: 'forSource', source: reference.media })).lastLoaded === cue.uuid
		);
		assert.equal((await graph()).last_loaded_preset, cue.uuid);
		await manager.locator('button[aria-current="true"]').filter({ hasText: activeLabel }).waitFor();
		await presetMatrix
			.getByRole('columnheader', { name: activeLabel, exact: true })
			.and(presetMatrix.locator('[aria-current="true"]'))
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

	stage = 'show nested Matrix column wraps for a three-level preset branch';
	const parentWrap = presetMatrix.locator(`[data-preset-branch="${preset.uuid}"]`);
	const childWrap = presetMatrix.locator(`[data-preset-branch="${nextPreset.uuid}"]`);
	await childWrap.waitFor();
	assert.equal(await parentWrap.getAttribute('data-depth'), '0');
	assert.equal(await childWrap.getAttribute('data-depth'), '1');
	const outer = await parentWrap.boundingBox();
	const inner = await childWrap.boundingBox();
	assert(outer.x < inner.x && outer.y < inner.y && outer.height > inner.height);
	assert(Math.abs(outer.x + outer.width - inner.x - inner.width) <= 1);
	const encore = presetMatrix.getByRole('columnheader', { name: 'Encore', exact: true });
	assert.match(await encore.getAttribute('title'), /Child of Second cue/);
	const parentHeader = presetMatrix.getByRole('columnheader', { name: 'Opening cue', exact: true });
	const childHeader = presetMatrix.getByRole('columnheader', { name: 'Second cue', exact: true });
	const parentCard = await parentHeader.boundingBox();
	const childCard = await childHeader.boundingBox();
	assert(parentCard.y < childCard.y && childCard.y < (await encore.boundingBox()).y);
	assert(childCard.x - parentCard.x - parentCard.width >= 8);

	stage = 'open the preset header context menu and color its wrap';
	await parentHeader.click({ button: 'right' });
	for (const action of ['Save', 'Load', 'Set', 'Update'])
		await page.getByRole('menuitem', { name: action, exact: true }).waitFor();
	await page.getByRole('menuitem', { name: 'Set Color', exact: true }).click();
	const colorPicker = page.locator('.gc-node-context-color-submenu');
	await colorPicker.locator('.cp-input-hex').fill('794ed7');
	await wait(async () =>
		(await graph()).nodes.find((node) => node.uuid === preset.uuid)?.meta.presentation?.color
	);
	await page.keyboard.press('Escape');
	await colorPicker.waitFor({ state: 'hidden' });
	const lineColor = (element) => element.evaluate((node) => getComputedStyle(node).getPropertyValue('--preset-color').trim());
	await wait(async () => /121,\s*78,\s*215/.test(await lineColor(parentWrap)));
	assert.equal(await lineColor(parentWrap), await lineColor(parentHeader));
	assert.equal(await lineColor(childWrap), '');
	await presetMatrix.screenshot({ path: path.join(directory, 'native-preset-branches.png') });

	stage = 'resize the Members pane by drag and keyboard';
	const membersToggle = manager.getByRole('button', { name: 'Show members' });
	const memberPane = manager.getByRole('complementary', { name: 'Members' });
	const sash = manager.getByRole('separator', { name: 'Resize Members pane' });
	const splitWidth = async () => Number(await sash.getAttribute('aria-valuenow'));
	await membersToggle.click();
	await sash.waitFor();
	const startWidth = await splitWidth();
	const collections = await manager.locator('.collections').boundingBox();
	await wait(async () =>
		(await memberPane.boundingBox()).width >= (collections.width * startWidth) / 100 - 10
	);
	const startPane = await memberPane.boundingBox();
	const handle = await sash.boundingBox();
	await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
	await page.mouse.down();
	await page.mouse.move(handle.x - 25, handle.y + handle.height / 2, { steps: 4 });
	await page.mouse.up();
	assert(await splitWidth() > startWidth);
	assert((await memberPane.boundingBox()).width > startPane.width + 10);
	const draggedWidth = await splitWidth();
	await sash.press('ArrowRight');
	const savedSplitWidth = await splitWidth();
	assert.equal(savedSplitWidth, draggedWidth - 5);
	await membersToggle.click();
	await sash.waitFor({ state: 'hidden' });
	await membersToggle.click();
	await sash.waitFor();
	assert.equal(await splitWidth(), savedSplitWidth);
	await membersToggle.click();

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

	stage = 'animate the Matrix live column and keep the member labels in place';
	await page.emulateMedia({ reducedMotion: 'no-preference' });
	const hideLive = presetMatrix.getByRole('button', { name: 'Hide live values', exact: true });
	const showLive = presetMatrix.getByRole('button', { name: 'Show live values', exact: true });
	const toggleBounds = await hideLive.boundingBox();
	const memberHeading = await presetMatrix.locator('.member-heading').boundingBox();
	assert(toggleBounds.x + toggleBounds.width <= memberHeading.x + memberHeading.width);
	const liveColumnFrames = (toggle) => toggle.evaluate(async (button) => {
		const corner = button.closest('.corner');
		const grid = button.closest('[role="grid"]');
		grid.scrollLeft = 0;
		const member = corner.querySelector('.member-heading');
		const header = grid.querySelector('[role="columnheader"][aria-colindex="2"]');
		const cell = grid.querySelector('[role="gridcell"][aria-colindex="2"]');
		const style = getComputedStyle(corner);
		const fullWidth = parseFloat(style.getPropertyValue('--live-width'));
		const collapsedWidth = member.getBoundingClientRect().width + parseFloat(style.getPropertyValue('--column-gap'));
		const target = collapsedWidth + (button.getAttribute('aria-expanded') === 'false' ? fullWidth : 0);
		const measure = () => ({
			width: corner.getBoundingClientRect().width,
			memberWidth: member.getBoundingClientRect().width,
			headerX: header.getBoundingClientRect().x,
			cellX: cell.getBoundingClientRect().x
		});
		const frames = [measure()];
		button.click();
		const deadline = performance.now() + 1500;
		do {
			await new Promise((resolve) => requestAnimationFrame(resolve));
			frames.push(measure());
		} while (Math.abs(frames.at(-1).width - target) > 0.1 && performance.now() < deadline);
		return { frames, target };
	});
	function assertLiveMotion({ frames, target }, animated = true) {
		const [start] = frames;
		assert(Math.abs(frames.at(-1).width - target) <= 0.1);
		const min = Math.min(start.width, target);
		const max = Math.max(start.width, target);
		assert(max - min > 100);
		assert.equal(frames.some(({ width }) => width > min + 1 && width < max - 1), animated);
		for (const frame of frames) {
			const offset = frame.width - start.width;
			assert.equal(frame.memberWidth, start.memberWidth);
			assert(Math.abs(frame.headerX - start.headerX - offset) < 1);
			assert(Math.abs(frame.cellX - start.cellX - offset) < 1);
		}
	}
	assertLiveMotion(await liveColumnFrames(hideLive));
	await showLive.waitFor();
	await liveMember.waitFor();
	assert.equal(await liveValue.count(), 0);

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
	stage = 'restore the collapsed Matrix column across a UI reconnect';
	await showLive.waitFor();
	assert.equal(await liveValue.count(), 0);
	assertLiveMotion(await liveColumnFrames(showLive));
	await liveValue.waitFor();
	assert.equal(await liveValue.isChecked(), true);
	await page.emulateMedia({ reducedMotion: 'reduce' });
	assertLiveMotion(await liveColumnFrames(hideLive), false);
	assertLiveMotion(await liveColumnFrames(showLive), false);
	await page.emulateMedia({ reducedMotion: 'no-preference' });
	await membersToggle.click();
	await sash.waitFor();
	assert.equal(await splitWidth(), savedSplitWidth);
	await membersToggle.click();

	stage = 'rename a preset in its Matrix header';
	const secondHeader = presetMatrix.getByRole('columnheader', { name: 'Second cue', exact: true });
	const secondLabel = secondHeader.getByRole('button', { name: 'Second cue', exact: true });
	const rename = presetMatrix.getByRole('textbox', { name: 'Rename Second cue', exact: true });
	await secondLabel.dblclick();
	await rename.fill('Discard this label');
	await rename.press('Escape');
	await secondLabel.press('F2');
	await rename.fill('Second act');
	await rename.press('Enter');
	await assertCurrentCue(nextPreset, 'Second act', 'Opening cue');
	assert.match(await encore.getAttribute('title'), /Child of Second act/);
	await intent({ kind: 'undo' });
	await assertCurrentCue(nextPreset, 'Second cue', 'Opening cue');
	await intent({ kind: 'redo' });
	await assertCurrentCue(nextPreset, 'Second act', 'Opening cue');

	stage = 'keep child progress in both views while loading its parent';
	await page.emulateMedia({ reducedMotion: 'no-preference' });
	const reopened = await graph();
	const liveGroup = reopened.nodes.find((node) => node.uuid === group.uuid);
	const parent = child(reopened, liveGroup, 'presets');
	const duration = child(reopened, child(reopened, liveGroup, 'transition'), 'duration');
	const livePlayback = reopened.nodes.find((node) => node.uuid === playAtLoad.uuid);
	const quality = reopened.nodes.find((node) => node.node_type === 'mapgyver.project.render_quality');
	const precision = child(reopened, quality, 'color_precision');
	await intent({ kind: 'setParam', node: duration.node_id, value: { Float: 4 }, behaviour: 'Append' });

	async function addTimedCue(label, source, alternateValue, parentId = parent.node_id) {
		const { membership: timedMember } = await presets('edit', {
			kind: 'addMember',
			source: source.uuid,
			destination: { kind: 'existingGroup', group: liveGroup.uuid }
		});
		await presets('edit', {
			kind: 'setMemberOption',
			preset: null,
			member: timedMember.member,
			option: { kind: 'recallMode' },
			value: { Enum: 'end' }
		});
		const { created_node: cue } = await intent({
			kind: 'createUserItem',
			parent: parentId,
			node_type: 'preset',
			label,
			initial_params: []
		});
		await presets('edit', {
			kind: 'capture',
			preset: cue.uuid,
			mode: { kind: 'manualSelection', members: [timedMember.member], slots: [] }
		});
		await intent({
			kind: 'setParam',
			node: source.node_id,
			value: alternateValue,
			behaviour: 'Append'
		});
		return cue;
	}

	const nextTimed = await addTimedCue('Timed quality', precision, { Enum: 'Economy (8-bit)' });
	const alternatePlayback = !livePlayback.data.param.value.Bool;
	const firstTimed = await addTimedCue('Timed playback', livePlayback, { Bool: alternatePlayback }, nextTimed.node_id);
	await page.getByRole('button', { name: 'Add panel in this group' }).nth(1).click();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	const projectOutliner = page.getByRole('tree', { name: 'Project tree' });
	await page.locator('.outliner-panel').getByPlaceholder('Search...').fill('Timed');
	await manager.getByRole('button', { name: 'Timed quality', exact: true }).click();
	const progressIn = (region) => region.getByRole('progressbar', { name: 'Transition progress' });
	const rowFor = (cue) => manager.locator(`[data-node-id="${cue.node_id}"]`);
	const headerFor = (label) => presetMatrix.getByRole('columnheader', { name: label, exact: true });
	const projectParent = projectOutliner.getByRole('treeitem', { name: 'Timed quality', exact: true });
	if ((await projectParent.getAttribute('aria-expanded')) === 'false') await projectParent.press('ArrowRight');
	const earlierBars = [
		progressIn(rowFor(firstTimed)),
		progressIn(headerFor('Timed playback')),
		progressIn(projectOutliner.locator(`[data-node-id="${firstTimed.node_id}"]`))
	];
	const projectRow = projectOutliner.locator(`[data-node-id="${nextTimed.node_id}"]`);
	const currentBars = [
		progressIn(rowFor(nextTimed)),
		progressIn(headerFor('Timed quality')),
		progressIn(projectRow)
	];
	await projectRow.waitFor();
	await presetMatrix.getByRole('grid', { name: 'Preset cells' }).evaluate((grid) => {
		grid.scrollLeft = grid.scrollWidth - grid.clientWidth;
	});
	const timedHeader = headerFor('Timed quality');
	await timedHeader.scrollIntoViewIfNeeded();
	await manager.getByRole('button', { name: 'Load Timed playback', exact: true }).click();
	for (const bar of earlierBars) {
		await bar.waitFor();
		assert.match(await bar.getAttribute('class'), /\blatest\b/);
	}
	const percent = async (bar) => Number(await bar.getAttribute('aria-valuenow'));
	await wait(async () => (await percent(earlierBars[0])) >= 12);
	const earlierPercent = await percent(earlierBars[0]);
	await timedHeader.getByRole('button', { name: 'Load Timed quality', exact: true }).click();
	await assertCurrentCue(nextTimed, 'Timed quality', 'Timed playback');
	for (const bar of earlierBars) {
		await bar.waitFor();
		assert.doesNotMatch(await bar.getAttribute('class'), /\blatest\b/);
		assert((await percent(bar)) >= earlierPercent);
		assert.equal(await bar.evaluate((node) => getComputedStyle(node).getPropertyValue('--load-color').trim()), '#75bafe');
	}
	for (const bar of currentBars) {
		await bar.waitFor();
		assert.match(await bar.getAttribute('class'), /\blatest\b/);
		assert(await bar.evaluate((node) => {
			const style = getComputedStyle(node);
			return style.getPropertyValue('--load-color').trim() === style.getPropertyValue('--gc-color-accent').trim();
		}));
		await wait(() => bar.evaluate((element) =>
			element.querySelector('.fill').getAnimations().some(
				(animation) => animation.transitionProperty === 'transform'
			)
		));
	}
	await wait(async () => (await percent(currentBars[0])) >= 20);
	for (const bar of earlierBars) await wait(async () => (await percent(bar)) > earlierPercent);
	assert((await currentBars[0].boundingBox()).height > 10, 'the Outliner bar area spans the row');
	const liveQuality = presetMatrix.getByRole('group', { name: 'Live value for Color precision' });
	const matrixPlayback = presetMatrix.getByRole('group', { name: 'Live value for Play at Load' }).getByRole('checkbox');
	assert.equal(await liveQuality.getByRole('combobox').inputValue(), 'Economy (8-bit)');
	assert.equal(await matrixPlayback.isChecked(), alternatePlayback);
	assert.equal(await liveQuality.locator('.preset-preview-value').count(), 0);
	await page.screenshot({ path: path.join(directory, 'native-preset-load-progress.png') });
	await timedHeader.getByRole('button', { name: 'Direct Load Timed quality', exact: true }).click();
	await wait(async () =>
		(await liveQuality.getByRole('combobox').inputValue()) === precision.data.param.value.Enum
	);
	await currentBars[1].waitFor({ state: 'hidden', timeout: 1000 });
	for (const bar of earlierBars) assert(await bar.isVisible());
	for (const bar of [...currentBars, ...earlierBars]) await bar.waitFor({ state: 'hidden' });
	assert.equal(await matrixPlayback.isChecked(), !alternatePlayback);

	stage = 'step through the preset tree from the last loaded preset';
	const presetsGraph = await graph();
	const presetsNode = presetsGraph.nodes.find((node) => node.node_type === 'preset_manager');
	assert.equal(presetsNode.meta.label, 'Presets');
	const navigation = manager.getByRole('group', { name: 'Preset navigation' });
	for (const declaration of ['previous_preset', 'next_preset', 'previous_sibling_preset', 'next_sibling_preset']) {
		assert(Object.hasOwn(child(presetsGraph, presetsNode, declaration).data.param.value, 'Trigger'));
	}
	await manager.getByRole('button', { name: 'Direct Load Opening cue', exact: true }).click();
	await wait(async () => (await graph()).last_loaded_preset === preset.uuid);
	for (const [label, expected] of [
		['Next Preset', nextPreset],
		['Next Preset', encoreCue],
		['Next Preset', nextTimed],
		['Previous Preset', encoreCue],
		['Previous Preset', nextPreset],
		['Previous Preset', preset],
		['Next Preset on Same Level', nextTimed],
		['Previous Preset on Same Level', preset]
	]) {
		await navigation.getByRole('button', { name: label, exact: true }).click();
		await wait(async () => (await graph()).last_loaded_preset === expected.uuid);
	}

	stage = 'keep Matrix keyboard navigation without a viewport focus outline';
	const matrixGrid = presetMatrix.getByRole('grid', { name: 'Preset cells' });
	await matrixGrid.focus();
	await matrixGrid.press('Shift');
	assert.equal(await matrixGrid.evaluate((element) => getComputedStyle(element).outlineStyle), 'none');
	await matrixGrid.press('Home');
	const activeBefore = await matrixGrid.getAttribute('aria-activedescendant');
	await matrixGrid.press('ArrowRight');
	assert.notEqual(await matrixGrid.getAttribute('aria-activedescendant'), activeBefore);

	stage = 'show only enabled Matrix value slots in the grid and Members pane';
	const setMatrixOption = (name, enabled) => presets('edit', {
		kind: 'setMemberOption',
		preset: preset.uuid,
		member: membership.member,
		option: { kind: 'provider', name },
		value: { Bool: enabled }
	});
	await setMatrixOption('loaded', false);
	await setMatrixOption('appearance', true);
	await presets('edit', {
		kind: 'capture',
		preset: preset.uuid,
		mode: { kind: 'manualSelection', members: [membership.member], slots: [] }
	});
	const matrixSlots = await presets('inspect', {
		kind: 'matrixSlots', preset: preset.uuid, member: membership.member, offset: 0, limit: 32
	});
	assert(matrixSlots.total > 0);
	const valueCount = `${matrixSlots.total} values`;
	const aggregateRow = matrixGrid.getByRole('row').filter({
		has: page.getByRole('rowheader', { name: 'Show Matrix', exact: true })
	});
	const appearanceColumn = await parentHeader.getAttribute('aria-colindex');
	const appearanceValues = aggregateRow
		.locator(`[role="gridcell"][aria-colindex="${appearanceColumn}"]`)
		.getByRole('button', { name: valueCount, exact: true });
	await appearanceValues.click();
	const blendRow = matrixGrid.getByRole('rowheader', { name: / · Blend Mode$/ }).first();
	await blendRow.waitFor();
	assert.equal(await matrixGrid.getByRole('rowheader', { name: /Sibling order|Desired Column/ }).count(), 0);
	await manager.getByRole('button', { name: 'Opening cue', exact: true }).click();
	await membersToggle.click();
	await sash.press('End');
	const appearancePreview = memberPane.getByRole('button', { name: valueCount, exact: true });
	await appearancePreview.click();
	const blendPreview = memberPane.getByText(/ · Blend Mode$/).first();
	await blendPreview.waitFor();
	assert.equal(await memberPane.getByText(/Sibling order|Desired Column/).count(), 0);
	await setMatrixOption('appearance', false);
	await blendRow.waitFor({ state: 'detached' });
	await blendPreview.waitFor({ state: 'detached' });
	await appearanceValues.waitFor({ state: 'detached' });
	await appearancePreview.waitFor({ state: 'detached' });
	assert.deepEqual(errors, []);

	const result = {
		passed: true,
		checks: [
			'native startup',
			'Matrix provider options',
			'Matrix grid and Members pane show option-selected values and keep sibling ordering hidden',
			'desktop capture and recall',
			'authored-only Undo and Redo',
			'stable Cells',
			'save and reopen',
			'Play at Load',
			'automation recall',
			'current cue in the Preset Matrix and Outliner before and after reopening',
			'live Matrix member edits independent of saved values',
			'desktop UI reconnect',
			'inline Matrix preset rename, Escape, Undo and Redo',
			'Preset Matrix header Load starts a transition and Direct Load applies the captured value',
			'Presets panel navigation triggers follow Outliner order or stay among siblings',
			'Matrix keyboard navigation works without a viewport outline on Shift',
			'child-only playback and blue progress continue in the Matrix and both Outliners through timed and direct parent loads',
			'nested Matrix wraps across three preset levels',
			'preset header context menu and custom branch color',
			'Members pane drag, keyboard resize and width persistence',
			'Matrix live value width animates with synchronized columns, respects reduced motion and persists its collapsed state'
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
	try {
		await native.close();
	} finally {
		await vite?.close();
	}
}
