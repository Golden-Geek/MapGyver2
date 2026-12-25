// Build and install the source-2 inspection rig with the public author toolkit.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';

const {
	native,
	root,
	proof,
	errors,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	children,
	child,
	verifyHost
} = await openInstalledMedia(
	[{ name: 'inspection-rig', packageId: 'lab.rig' }, { name: 'palette-tool' }],
	{ archiveDirectory: process.argv[3] }
);
const { page } = native;
let stage = 'create';
async function until(test) {
	const end = Date.now() + 8000;
	do {
		await refresh();
		if (await test()) return;
		await delay(80);
	} while (Date.now() < end);
	throw Error('Timed out during ' + stage);
}
try {
	await session();
	const { reference } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::lab.rig:source',
			label: 'Assembly'
		}
	});
	await refresh();
	const media = node(reference.media);
	const settings = child(child(media, 'parameters'), 'extension_settings');
	const parts = child(settings, 'parts');
	const lens = child(settings, 'lens');
	await set(child(lens, 'eye'), { Vec3: [0, 0, -5] });
	await set(child(lens, 'angle'), { Float: 45 });
	for (const label of ['Hinge', 'Panel']) {
		await intent({
			kind: 'createUserItem',
			parent: parts.node_id,
			node_type: 'golden.extension.row',
			label,
			initial_params: []
		});
	}
	await refresh();
	const [pivot, panel] = children(node(parts.uuid));
	await set(child(pivot, 'position'), { Vec3: [1, 0, 0] });
	await set(child(pivot, 'scale'), { Float: 2 });
	await set(child(pivot, 'rotation'), { Vec3: [0, 0, 90] });
	await set(child(panel, 'parent'), { Reference: { uuid: pivot.uuid } });
	await set(child(panel, 'pivot'), { Vec3: [-1, 0, 0] });
	await set(child(panel, 'dimensions'), { Vec3: [2, 2, 0.1] });
	await set(child(panel, 'visible'), { Bool: true });
	await set(child(child(pivot, 'socket'), 'link'), {
		Reference: { uuid: child(panel, 'rotation').uuid }
	});
	stage = 'bind rotation track';
	const add = async (parent, node_type) => {
		await intent({ kind: 'createUserItem', parent: parent.node_id, node_type, initial_params: [] });
		await refresh();
		return children(node(parent.uuid)).find((n) => !parent.children?.includes(n.node_id));
	};
	const layer = await add(child(media, 'timeline'), 'golden.timeline.clips');
	const clip = await add(layer, 'golden.timeline.clip');
	const track = await add(
		child(child(clip, 'extension_settings'), 'tracks'),
		'golden.extension.row'
	);
	await set(child(track, 'target'), { Reference: { uuid: panel.uuid } });
	await set(child(track, 'end'), { Vec3: [0, 180, 0] });
	const position = () => child(node(panel.uuid), 'position').data.param.value.Vec3;
	const pin = () => child(node(panel.uuid), 'pivot').data.param.value.Vec3;
	stage = 'open editor';
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	const mediaRow = page
		.locator('section[data-panel-id="media-manager"] [data-tree-node-id="' + media.node_id + '"]')
		.first();
	await mediaRow.getByRole('button', { name: 'Open 3D Editor', exact: true }).click();
	const editor = page.locator('[data-panel-id="scene-editor"]');
	const canvas = editor.getByRole('application', { name: 'Scene 3D viewport' });
	await canvas.waitFor();
	const row = (n) => editor.locator('[role="treeitem"][data-tree-node-id="' + n.node_id + '"]');
	const select = async (n) => row(n).locator('.outliner-item-label').click();
	const selectForTool = async (part, name) => {
		if (!(await row(node(part.uuid)).isVisible())) {
			await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
			await page
				.locator(`section[data-panel-id="media-manager"] [data-tree-node-id="${node(media.uuid).node_id}"]`)
				.first()
				.getByRole('button', { name: 'Open 3D Editor', exact: true })
				.click();
		}
		await select(node(part.uuid));
		const tool = page.getByRole('button', { name, exact: true });
		if (!(await tool.isVisible())) {
			await page.locator('.gc-dv-tab').filter({ hasText: 'Inspection tools' }).click();
		}
		return tool;
	};
	stage = 'attachment and folder projections';
	await row(panel).waitFor();
	assert.equal(await row(panel).getAttribute('aria-level'), '2');
	const hierarchy = editor.getByLabel('Scene hierarchy');
	await hierarchy.selectOption('folders');
	await until(async () => (await row(panel).getAttribute('aria-level')) === '1');
	assert.equal(child(node(panel.uuid), 'parent').data.param.value.Reference.uuid, pivot.uuid);
	await hierarchy.selectOption('attachments');
	await select(panel);
	const guide = canvas.locator('[data-particle-pick="' + panel.uuid + '"] .wire');
	await guide.waitFor();
	await delay(700);
	proof.cases.push(stage);
	stage = 'pick a surface with guides hidden by selection';
	const box = await guide.boundingBox();
	assert(box && box.width > 2 && box.height > 2);
	await select(pivot);
	await guide.waitFor({ state: 'detached' });
	// The panel center overlaps the hinge's Y handle. Pick the face away from its pivot axis.
	await page.mouse.click(box.x + box.width * 0.26, box.y + box.height * 0.32);
	await guide.waitFor();
	assert.equal(await canvas.getAttribute('data-particle-selection'), panel.uuid);
	proof.cases.push(stage);
	const button = (name) => editor.getByRole('button', { name, exact: true });
	await button('Move (W)').click();
	const drag = async () => {
		const handle = canvas.locator('[data-particle-handle="translation-X"]');
		await handle.waitFor();
		const rect = await handle.boundingBox();
		assert(rect);
		const x = rect.x + rect.width / 2,
			y = rect.y + rect.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		for (const offset of [16, 32, 48]) {
			await page.mouse.move(x + offset, y, { steps: 3 });
			await delay(100);
		}
		await page.mouse.up();
		await editor.locator('[data-edit-active="false"]').first().waitFor();
	};
	stage = 'inverse parent and grouped undo';
	const homeBox = await guide.boundingBox();
	await drag();
	await until(() => Math.abs(position()[1]) > 0.01);
	assert(Math.abs(position()[0]) < 1e-7);
	await intent({ kind: 'undo' });
	await until(() => position().every((n) => n === 0));
	await until(async () => Math.abs((await guide.boundingBox()).x - homeBox.x) < 0.5);
	proof.cases.push(stage);
	stage = 'relocate pivot';
	await button('Pivot').click();
	const before = await guide.boundingBox();
	const handle = canvas.locator('[data-particle-handle="translation-X"]');
	const initial = await handle.boundingBox();
	await drag();
	await until(() => Math.abs(pin()[1]) > 0.01);
	await delay(250);
	const after = await guide.boundingBox();
	for (const key of ['x', 'y', 'width', 'height']) assert(Math.abs(before[key] - after[key]) < 0.5);
	await intent({ kind: 'undo' });
	await until(() => pin()[1] === 0);
	await until(async () => Math.abs((await handle.boundingBox()).x - initial.x) < 0.5);
	proof.cases.push(stage);
	const parent = editor.getByLabel('Attachment parent');
	for (const mode of ['Keep world pose here', 'Keep local transform']) {
		stage = mode;
		await until(async () => (await parent.inputValue()) === pivot.uuid);
		await parent.selectOption('');
		await editor.getByText(/Reparenting can change the animated path/).waitFor();
		await button(mode).click();
		await until(async () => (await row(panel).getAttribute('aria-level')) === '1');
		assert.equal(position()[0], mode.includes('world') ? 1 : 0);
		await intent({ kind: 'undo' });
		await until(async () => (await row(panel).getAttribute('aria-level')) === '2');
		proof.cases.push(stage);
	}
	stage = 'focus the hinge using its descendants';
	await select(pivot);
	await button('Frame selected object (F)').click();
	await delay(500);
	await select(panel);
	await guide.waitFor();
	const focused = await guide.boundingBox();
	const viewport = await canvas.boundingBox();
	assert(
		Math.abs(focused.x + focused.width / 2 - viewport.x - viewport.width / 2) <
			viewport.width * 0.08
	);
	assert(
		Math.abs(focused.y + focused.height / 2 - viewport.y - viewport.height / 2) <
			viewport.height * 0.08
	);
	proof.cases.push(stage);
	stage = 'scrub and play animated assembly';
	const first = await guide.getAttribute('d');
	const frame = editor.getByLabel('Scene frame');
	await frame.press('ArrowRight');
	await until(
		async () => Number(await frame.inputValue()) === 1 && (await guide.getAttribute('d')) !== first
	);
	await frame.press('Home');
	await until(async () => (await guide.getAttribute('d')) === first);
	await button('Play scene').click();
	await until(async () => Number(await frame.inputValue()) > 2);
	await button('Pause scene').click();
	await button('Play scene').waitFor();
	assert.notEqual(await guide.getAttribute('d'), first);
	proof.cases.push(stage);
	await editor.screenshot({ path: path.join(root, 'assembly.png') });
	await frame.press('Home');
	await until(
		async () => Number(await frame.inputValue()) === 0 && (await guide.getAttribute('d')) === first
	);
	await select(pivot);
	const objects = () => children(node(parts.uuid));
	const tracks = () => children(child(child(node(clip.uuid), 'extension_settings'), 'tracks'));
	const target = (owner, key) => child(owner, key).data.param.value.Reference.uuid;
	stage = 'assembly keyboard commands';
	await canvas.focus();
	await page.keyboard.press('Delete');
	const cancel = page.getByRole('dialog', { name: /Delete / });
	await cancel.getByText('Tracks to remove (1)', { exact: true }).waitFor();
	await page.keyboard.press('Escape');
	await cancel.waitFor({ state: 'detached' });
	assert.equal(objects().length, 2);
	await canvas.focus();
	await page.keyboard.press('Control+d');
	await until(() => objects().length === 4 && tracks().length === 2);
	await until(async () => (await editor.locator('[data-scene-kind="spatial"]').count()) === 4);
	await intent({ kind: 'undo' });
	await until(() => objects().length === 2 && tracks().length === 1);
	await until(async () => (await editor.locator('[data-scene-kind="spatial"]').count()) === 2);
	proof.cases.push(stage);
	stage = 'duplicate the animated subtree';
	await select(pivot);
	await button('Duplicate subtree').click();
	await until(() => objects().length === 4 && tracks().length === 2);
	const copies = objects().filter((n) => n.uuid !== panel.uuid && n.uuid !== pivot.uuid);
	const copy = copies.find((n) => copies.some((item) => target(item, 'parent') === n.uuid));
	assert(copy);
	const copyPanel = copies.find((n) => target(n, 'parent') === copy.uuid);
	const copyTrack = tracks().find((n) => target(n, 'target') === copyPanel.uuid);
	assert(copyTrack);
	assert.equal(target(child(copy, 'socket'), 'link'), child(copyPanel, 'rotation').uuid);
	await row(copy).waitFor();
	assert.equal(await row(copyPanel).getAttribute('aria-level'), '2');
	await intent({ kind: 'undo' });
	await until(() => objects().length === 2 && tracks().length === 1);
	await intent({ kind: 'redo' });
	await until(() => node(copy.uuid) && node(copyTrack.uuid));
	proof.cases.push(stage);
	stage = 'review and retain children';
	const dialog = page.getByRole('dialog', { name: /Delete / });
	const openRemoval = async () => {
		await select(node(copy.uuid));
		await button('Delete…').click();
	};
	const deletion = async () => {
		const tracksSummary = dialog.getByText('Tracks to remove (1)', { exact: true });
		const staleReview = dialog.getByText('The assembly changed. Review it again.');
		await openRemoval();
		await tracksSummary.or(staleReview).waitFor();
		if (await staleReview.isVisible()) {
			// Undo can publish the restored tree before the editor receives its new guard.
			assert(await dialog.getByRole('button', { name: 'Delete subtree' }).isDisabled());
			await refresh();
			assert(node(copy.uuid) && node(copyPanel.uuid) && node(copyTrack.uuid));
			await dialog.getByRole('button', { name: 'Cancel' }).click();
			await dialog.waitFor({ state: 'hidden' });
			await openRemoval();
			proof.removalReviewRefreshes = (proof.removalReviewRefreshes ?? 0) + 1;
		}
		await tracksSummary.waitFor();
		await dialog.getByText('Objects to remove (2)', { exact: true }).waitFor();
	};
	await deletion();
	await dialog.getByRole('radio', { name: 'Keep children and reparent them' }).check();
	await dialog.getByText('Tracks to remove (0)', { exact: true }).waitFor();
	await dialog.getByText('References affected (1)', { exact: true }).waitFor();
	await dialog.getByRole('button', { name: 'Delete and reparent' }).click();
	await until(() => !node(copy.uuid) && objects().length === 3);
	assert.equal(tracks().length, 2);
	assert.deepEqual(child(node(copyPanel.uuid), 'position').data.param.value.Vec3, [1, 0, 0]);
	await intent({ kind: 'undo' });
	await until(() => node(copy.uuid) && target(node(copyPanel.uuid), 'parent') === copy.uuid);
	await until(async () => (await row(copyPanel).getAttribute('aria-level')) === '2');
	proof.cases.push(stage);
	stage = 'review and delete subtree';
	await deletion();
	await dialog.screenshot({ path: path.join(root, 'removal.png') });
	await dialog.getByRole('button', { name: 'Delete subtree' }).click();
	await until(() => objects().length === 2 && tracks().length === 1);
	assert(node(pivot.uuid) && node(panel.uuid) && node(track.uuid));
	assert(!node(copy.uuid) && !node(copyPanel.uuid) && !node(copyTrack.uuid));
	await intent({ kind: 'undo' });
	await until(() => objects().length === 4 && tracks().length === 2);
	proof.cases.push(stage);
	stage = 'save and reopen both assemblies';
	const project = path.join(root, 'Assemblies.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await until(() => !node(media.uuid));
	assert.equal((await post('project-load', { path: project })).path, project);
	await until(() => node(media.uuid) && node(copyPanel.uuid) && node(copyTrack.uuid));
	assert.equal(target(node(copyPanel.uuid), 'parent'), copy.uuid);
	assert.equal(target(node(copyTrack.uuid), 'target'), copyPanel.uuid);
	assert.equal(
		target(child(node(copy.uuid), 'socket'), 'link'),
		child(node(copyPanel.uuid), 'rotation').uuid
	);
	assert.equal(target(node(panel.uuid), 'parent'), pivot.uuid);
	assert.equal(target(node(track.uuid), 'target'), panel.uuid);
	const reopened = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'spatialScene',
		payload: { media: node(media.uuid).node_id }
	});
	assert.equal(reopened.graph.length, 4);
	assert.equal(reopened.motion.links.length, 2);
	assert.equal(reopened.guides.items.length, 2);
	proof.cases.push(stage);
	stage = 'open a package tool alongside the shared 3D editor';
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	const reopenedRow = page
		.locator(
			'section[data-panel-id="media-manager"] [data-tree-node-id="' +
				node(media.uuid).node_id +
				'"]'
		)
		.first();
	await reopenedRow.getByRole('button', { name: 'Open Inspection tools', exact: true }).click();
	await page
		.frameLocator('iframe[title="Inspection tools"]')
		.getByText('Inspect the hinge clearance', { exact: true })
		.waitFor();
	proof.cases.push(stage);
	{
		stage = 'review sampled bounds for the selected animated assembly';
		const sequence = child(node(media.uuid), 'timeline');
		const fps = child(sequence, 'fps').data.param.value.Int;
		const oldLabel = node(pivot.uuid).meta.label;
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'ConfigureMediaResolution',
				media: media.uuid,
				size: { kind: 'Fixed', extent: { width: 270, height: 480 } }
			}
		});
		const sampleTool = await selectForTool(pivot, 'Read sampled assembly');
		await sampleTool.click();
		const sampleReview = page.getByRole('dialog', { name: 'Read sampled assembly' });
		const toolAlert = page.locator('[aria-label="Proposal tools"]').getByRole('alert');
		await sampleReview.or(toolAlert).first().waitFor();
		if (await toolAlert.isVisible()) assert.fail(await toolAlert.innerText());
		const captured = `270 × 480 · 0/${Math.round(fps / 2)}/${fps} · 0.20/4.00/0.20 · 45°`;
		await sampleReview.getByText(oldLabel + ' → ' + captured, { exact: true }).first().waitFor();
		await refresh();
		assert.equal(node(pivot.uuid).meta.label, oldLabel);
		await sampleReview.getByRole('button', { name: 'Discard' }).click();
		await sampleReview.waitFor({ state: 'hidden' });
		await intent({ kind: 'undo' });
		proof.cases.push({ stage, captured });

		stage = 'review scene and timeline changes on the desktop';
		const propose = (request, selected) =>
			page.evaluate(
				(payload) =>
					window.__TAURI_INTERNALS__.invoke(
						'plugin:mapgyver-media-preview|media_proposal',
						payload
					),
				{ media: media.uuid, request, selected }
			);
		const { session: proposal, snapshot } = await propose({ kind: 'begin' }, [panel.uuid]);
		assert.equal(snapshot.reviewView, 'color');
		assert.equal(snapshot.poseSamples, undefined);
		assert.equal(snapshot.selected.length, 1);
		const handle = snapshot.selected[0];
		const parent = snapshot.fields.find(
			(f) => f.at.handle === handle && f.at.fields[0] === 'parent'
		).value.target.handle;
		const motion = snapshot.fields.find(
			(f) => f.at.fields[0] === 'target' && f.value.target?.handle === handle
		).at.handle;
		const changes = [
			{
				kind: 'set',
				at: { handle: parent, fields: ['position'] },
				value: { kind: 'vec3', value: [5, 0, 0] }
			},
			{
				kind: 'set',
				at: { handle: motion, fields: ['end'] },
				value: { kind: 'vec3', value: [0, 80, 0] }
			}
		];
		const { review } = await propose({ kind: 'preview', session: proposal, changes });
		await assert.rejects(propose({ kind: 'apply', review }), /inspect/i);
		const reviewed = await propose({ kind: 'inspect', review });
		assert.deepEqual(reviewed.changes, changes);
		assert.equal(reviewed.pose.objects.find((o) => o.handle === parent).pin[0], 5);
		const pos = () => child(node(pivot.uuid), 'position').data.param.value.Vec3[0];
		const end = () => child(node(track.uuid), 'end').data.param.value.Vec3[1];
		await refresh();
		assert.equal(pos(), 1);
		assert.equal(end(), 180);
		await assert.rejects(propose({ kind: 'apply', review, changes: [] }));
		assert((await propose({ kind: 'apply', review })).applied);
		await until(() => pos() === 5 && end() === 80);
		await assert.rejects(propose({ kind: 'apply', review }));
		assert.equal(child(node(copy.uuid), 'position').data.param.value.Vec3[0], 1);
		assert.equal(child(node(copyTrack.uuid), 'end').data.param.value.Vec3[1], 180);
		await intent({ kind: 'undo' });
		await until(() => pos() === 1 && end() === 180);
		proof.cases.push(stage);
		stage = 'discard and reject stale desktop reviews';
		const another = await propose({ kind: 'begin' }, [panel.uuid]);
		assert.deepEqual(another.snapshot.selected, [handle]);
		const again = await propose({ kind: 'preview', session: another.session, changes });
		await propose({ kind: 'inspect', review: again.review });
		await propose({ kind: 'discard', session: another.session });
		await assert.rejects(propose({ kind: 'apply', review: again.review }));
		const fresh = await propose({ kind: 'begin' }, [panel.uuid]);
		const stale = await propose({ kind: 'preview', session: fresh.session, changes });
		await propose({ kind: 'inspect', review: stale.review });
		await set(child(node(pivot.uuid), 'position'), { Vec3: [2, 0, 0] });
		await assert.rejects(propose({ kind: 'apply', review: stale.review }));
		await until(() => pos() === 2 && end() === 180);
		await intent({ kind: 'undo' });
		await until(() => pos() === 1);
		proof.cases.push(stage);
	}
	stage = 'review the installed rig tool before applying its scene and track changes';
	const calibrate = page.getByRole('button', { name: 'Calibrate hinge', exact: true });
	const hingePosition = () => child(node(pivot.uuid), 'position').data.param.value.Vec3[0];
	const endAngle = () => child(node(track.uuid), 'end').data.param.value.Vec3[1];
	await calibrate.click();
	const calibration = page.getByRole('dialog', { name: 'Calibrate hinge' });
	await calibration.waitFor();
	assert.equal(await calibration.getByRole('listitem').count(), 2);
	await refresh();
	assert.equal(hingePosition(), 1);
	assert.equal(endAngle(), 180);
	await page.screenshot({ path: path.join(root, 'proposal-review.png') });
	await calibration.getByRole('button', { name: 'Discard' }).click();
	await calibration.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(hingePosition(), 1);
	assert.equal(endAngle(), 180);
	await calibrate.click();
	await calibration.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => hingePosition() === 6 && endAngle() === 60);
	assert.equal(child(node(copy.uuid), 'position').data.param.value.Vec3[0], 1);
	assert.equal(child(node(copyTrack.uuid), 'end').data.param.value.Vec3[1], 180);
	await intent({ kind: 'undo' });
	await until(() => hingePosition() === 1 && endAngle() === 180);
	proof.cases.push(stage);

	stage = 'copy a partial index with its parent and exclusions';
	const mounts = child(node(settings.uuid), 'mounts');
	const mount = await add(mounts, 'golden.extension.row');
	const sensor = await add(node(mounts.uuid), 'golden.extension.row');
	const shared = await add(node(mounts.uuid), 'golden.extension.row');
	const panelRotation = child(node(panel.uuid), 'rotation').uuid;
	const external = child(node(lens.uuid), 'speed').uuid;
	const link = (row, field, uuid) => set(child(node(row.uuid), field), { Reference: { uuid } });
	await link(mount, 'attached-to', panel.uuid);
	await link(mount, 'signal', panelRotation);
	await link(sensor, 'attached-to', mount.uuid);
	await link(sensor, 'signal', external);
	await link(shared, 'signal', panelRotation);
	const segment = await add(
		child(child(node(clip.uuid), 'extension_settings'), 'tracks'),
		'golden.extension.row'
	);
	await intent({ kind: 'patchMeta', node: segment.node_id, patch: { enabled: false } });
	await link(segment, 'target', panel.uuid);
	const originalKeys = [
		[pivot, 'rig/hinge'],
		[panel, 'rig/panel'],
		[mount, 'rig/mount'],
		[sensor, 'rig/sensor'],
		[shared, 'rig/shared'],
		[track, 'rig/turn'],
		[segment, 'rig/turn']
	];
	for (const [row, key] of originalKeys) {
		await set(child(node(row.uuid), 'copy-key'), { Str: key });
	}
	const keyOf = (row) => child(node(row.uuid), 'copy-key').data.param.value.Str;
	const registers = child(node(settings.uuid), 'registers');
	const base = await add(registers, 'golden.extension.row');
	const registered = await add(node(registers.uuid), 'golden.extension.row');
	const indexRows = () => children(node(registers.uuid));
	await set(child(node(base.uuid), 'copy-key'), { Str: 'base' });
	await set(child(node(registered.uuid), 'copy-key'), { Str: 'rig' });
	await link(registered, 'base', base.uuid);
	await link(panel, 'registration', registered.uuid);
	await link(pivot, 'registration', registered.uuid);
	const indexLinks = () => child(node(registered.uuid), 'links');
	const registeredRows = originalKeys.filter(([row]) => row.uuid !== shared.uuid);
	for (const [row, key] of registeredRows) {
		const entry = await add(indexLinks(), 'golden.extension.row');
		await set(child(entry, 'copy-key'), { Str: key });
		await link(entry, 'object', row.uuid);
	}
	const excluded = await add(child(node(registered.uuid), 'skips'), 'golden.extension.row');
	await set(child(excluded, 'copy-key'), { Str: 'rig/prior' });
	const mountRows = () => children(node(mounts.uuid));
	const duplicatePanel = async () => {
		const current = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spatialScene',
			payload: { media: node(media.uuid).node_id }
		});
		return {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'editSpatialStructure',
			payload: {
				media: media.uuid,
				guard: current.guard,
				at: current.at,
				row: panel.uuid,
				mode: 'duplicate'
			}
		};
	};
	const result = await intent(await duplicatePanel());
	await until(() => mountRows().length === 5 && objects().length === 5 && tracks().length === 5);
	const newPanel = node(result.row);
	const newMount = mountRows().find((row) => target(row, 'attached-to') === newPanel.uuid);
	const newSensor = mountRows().find((row) => target(row, 'attached-to') === newMount.uuid);
	const newSegments = tracks().filter((row) => target(row, 'target') === newPanel.uuid);
	assert.equal(newSegments.length, 2);
	const [namespace] = keyOf(newPanel).split('/');
	assert.match(namespace, /^copy_[a-f0-9]{32}$/);
	const newIndex = node(target(newPanel, 'registration'));
	const newBase = node(target(newIndex, 'base'));
	assert.notEqual(newIndex.uuid, registered.uuid);
	assert.notEqual(newBase.uuid, base.uuid);
	const verifyMounts = () => {
		assert.equal(mountRows().length, 5);
		assert.equal(target(node(newMount.uuid), 'attached-to'), newPanel.uuid);
		assert.equal(
			target(node(newMount.uuid), 'signal'),
			child(node(newPanel.uuid), 'rotation').uuid
		);
		assert.equal(target(node(newSensor.uuid), 'attached-to'), newMount.uuid);
		assert.equal(target(node(newSensor.uuid), 'signal'), external);
		assert.equal(target(node(mount.uuid), 'attached-to'), panel.uuid);
		assert.equal(target(node(sensor.uuid), 'attached-to'), mount.uuid);
		assert.equal(target(node(shared.uuid), 'signal'), panelRotation);
		assert.equal(keyOf(newPanel), namespace + '/panel');
		assert.equal(keyOf(newMount), namespace + '/mount');
		assert.equal(keyOf(newSensor), namespace + '/sensor');
		for (const row of newSegments) {
			assert.equal(target(node(row.uuid), 'target'), newPanel.uuid);
			assert.equal(keyOf(row), namespace + '/turn');
		}
		assert.equal(newSegments.filter(({ uuid }) => node(uuid).meta.enabled).length, 1);
		for (const [row, key] of originalKeys) assert.equal(keyOf(row), key);
		assert.equal(indexRows().length, 4);
		assert.equal(keyOf(newIndex), namespace);
		assert.match(keyOf(newBase), /^copy_[a-f0-9]{32}$/);
		assert.equal(target(node(newPanel.uuid), 'registration'), newIndex.uuid);
		assert.equal(target(node(newIndex.uuid), 'base'), newBase.uuid);
		assert.equal(target(node(panel.uuid), 'registration'), registered.uuid);
		assert.equal(target(node(registered.uuid), 'base'), base.uuid);
		assert.deepEqual(
			children(child(node(newIndex.uuid), 'links')).map((entry) => [
				keyOf(entry),
				target(entry, 'object')
			]),
			[newPanel, newMount, newSensor, ...newSegments].map((row) => [keyOf(row), row.uuid])
		);
		assert.deepEqual(
			children(child(node(newIndex.uuid), 'skips'))
				.map(keyOf)
				.sort(),
			[namespace + '/hinge', namespace + '/prior']
		);
		assert.equal(children(indexLinks()).length, registeredRows.length);
		assert.equal(keyOf(excluded), 'rig/prior');
	};
	verifyMounts();
	await intent({ kind: 'undo' });
	await until(
		() =>
			mountRows().length === 3 &&
			!node(newPanel.uuid) &&
			tracks().length === 3 &&
			indexRows().length === 2
	);
	await intent({ kind: 'redo' });
	await until(
		() =>
			node(newPanel.uuid) &&
			node(newSensor.uuid) &&
			tracks().length === 5 &&
			indexRows().length === 4
	);
	verifyMounts();
	const ownedProject = path.join(root, 'Owned mounts.mapgyver');
	assert((await post('project-save', { path: ownedProject })).ok);
	await post('project-new', {});
	await until(() => !node(media.uuid));
	assert.equal((await post('project-load', { path: ownedProject })).path, ownedProject);
	await until(() => node(newPanel.uuid) && node(newSensor.uuid));
	verifyMounts();
	proof.cases.push(stage);

	stage = 'reject an index copy over the exclusion limit atomically';
	const extra = await add(child(node(registered.uuid), 'skips'), 'golden.extension.row');
	await set(child(extra, 'copy-key'), { Str: 'rig/extra' });
	await refresh();
	const rejected = await post('intent', await duplicatePanel());
	assert.equal(rejected.success, false);
	assert.match(JSON.stringify(rejected), /collection has reached its row limit/);
	await refresh();
	assert.equal(objects().length, 5);
	assert.equal(tracks().length, 5);
	assert.equal(children(child(node(registered.uuid), 'skips')).length, 2);
	verifyMounts();
	proof.cases.push(stage);

	stage = 'edit the linked profile of an installed surface';
	const currentSettings = node(settings.uuid);
	const profileRow = await add(child(currentSettings, 'profiles'), 'golden.extension.row');
	const cover = await add(child(currentSettings, 'covers'), 'golden.extension.row');
	await set(child(cover, 'profile'), { Reference: { uuid: profileRow.uuid } });
	await set(child(cover, 'part'), { Reference: { uuid: panel.uuid } });
	const spatial = () =>
		intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spatialScene',
			payload: { media: node(media.uuid).node_id }
		});
	const covered = (scene) => scene.guides.items.find((item) => item.id === panel.uuid);
	const firstCover = covered(await spatial());
	assert(firstCover);
	await set(child(profileRow, 'dimensions'), { Vec3: [3, 5, 0.7] });
	const editedCover = covered(await spatial());
	assert(editedCover);
	assert.equal(editedCover.size[0], firstCover.size[0] * 3);
	assert.equal(editedCover.size[1], firstCover.size[1] * 5);
	await set(child(cover, 'visible'), { Bool: false });
	const hidden = await spatial();
	assert.equal(covered(hidden), undefined);
	assert(hidden.graph.find((row) => row.id === panel.uuid)?.active);
	await intent({ kind: 'undo' });
	assert.deepEqual(covered(await spatial()).size, editedCover.size);
	proof.cases.push(stage);

	stage = 'group animated siblings under an identity rig with an editable pivot';
	const sibling = await add(node(parts.uuid), 'golden.extension.row');
	await set(child(sibling, 'parent'), { Reference: { uuid: pivot.uuid } });
	await set(child(sibling, 'position'), { Vec3: [3, 1, 0] });
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	await page
		.locator(
			'section[data-panel-id="media-manager"] [data-tree-node-id="' +
				node(media.uuid).node_id +
				'"]'
		)
		.first()
		.getByRole('button', { name: 'Open 3D Editor', exact: true })
		.click();
	const group = editor.getByRole('button', { name: 'Group into rig', exact: true });
	await select(node(panel.uuid));
	await row(node(pivot.uuid))
		.locator('.outliner-item-label')
		.click({ modifiers: ['ControlOrMeta'] });
	assert(await group.isDisabled());
	const groupRequest = (rows, scene) => ({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'editSpatialStructure',
		payload: { media: media.uuid, guard: scene.guard, mode: 'group', rows }
	});
	const invalidGroup = await post(
		'intent',
		groupRequest([panel.uuid, pivot.uuid], await spatial())
	);
	assert.equal(invalidGroup.success, false);
	assert.match(JSON.stringify(invalidGroup), /same attachment parent/);
	await select(node(panel.uuid));
	await row(sibling)
		.locator('.outliner-item-label')
		.click({ modifiers: ['ControlOrMeta'] });
	await until(() => group.isEnabled());
	const originalRows = new Set(objects().map(({ uuid }) => uuid));
	const poseOf = (scene, { uuid }) => scene.graph.find((row) => row.id === uuid);
	const close = (values, expected) =>
		values.forEach((v, i) =>
			assert(Math.abs(v - expected[i]) < 1e-8, JSON.stringify({ values, expected }))
		);
	const keyIds = () =>
		children(child(node(track.uuid), 'curve'))
			.filter(({ node_type }) => node_type === 'animation_curve_key')
			.map(({ uuid }) => uuid);
	const groupedOriginalKeys = keyIds();
	const verifyMembers = (before, after, sameRuntime = true) => {
		for (const item of [panel, sibling]) {
			const previous = poseOf(before, item);
			const next = poseOf(after, item);
			for (const property of ['origin', 'pin', 'rotation'])
				close(next[property], previous[property]);
			assert.equal(next.scale, previous.scale);
		}
		if (sameRuntime) assert.deepEqual(after.motion.links, before.motion.links);
		assert.equal(target(node(track.uuid), 'target'), panel.uuid);
		assert.deepEqual(keyIds(), groupedOriginalKeys);
	};
	await frame.press('Home');
	let startPose;
	await until(async () => {
		startPose = await spatial();
		return Number(startPose.at) === 0;
	});
	await frame.press('PageUp');
	let animatedPose;
	await until(async () => {
		animatedPose = await spatial();
		return Number(animatedPose.at) > 0;
	});
	assert.notDeepEqual(poseOf(animatedPose, panel).rotation, poseOf(startPose, panel).rotation);
	await group.click();
	let rig;
	await until(() => {
		rig = objects().find(({ uuid }) => !originalRows.has(uuid));
		return !!rig;
	});
	assert.equal(target(node(rig.uuid), 'parent'), pivot.uuid);
	assert.equal(target(node(panel.uuid), 'parent'), rig.uuid);
	assert.equal(target(node(sibling.uuid), 'parent'), rig.uuid);
	const grouped = await spatial();
	verifyMembers(animatedPose, grouped);
	const staleGroup = await post('intent', groupRequest([panel.uuid, sibling.uuid], animatedPose));
	assert.equal(staleGroup.success, false);
	assert.match(JSON.stringify(staleGroup), /assembly changed/);
	assert.equal(poseOf(grouped, rig).drawable, false);
	const pivotA = poseOf(animatedPose, panel).pin;
	const pivotB = poseOf(animatedPose, sibling).pin;
	close(
		poseOf(grouped, rig).pin,
		pivotA.map((v, i) => (v + pivotB[i]) * 0.5)
	);
	assert.equal(target(node(track.uuid), 'target'), panel.uuid);
	await frame.press('Home');
	await until(async () => {
		const pose = await spatial();
		if (Number(pose.at) !== 0) return false;
		verifyMembers(startPose, pose);
		return true;
	});
	await intent({ kind: 'undo' });
	await until(() => !node(rig.uuid));
	assert.equal(target(node(panel.uuid), 'parent'), pivot.uuid);
	assert.equal(target(node(sibling.uuid), 'parent'), pivot.uuid);
	await intent({ kind: 'redo' });
	await until(() => node(rig.uuid));
	const beforeMove = await spatial();
	verifyMembers(startPose, beforeMove);
	const rigPosition = child(node(rig.uuid), 'position');
	const [x, y, z] = rigPosition.data.param.value.Vec3;
	await set(rigPosition, { Vec3: [x + 0.5, y, z] });
	const moved = await spatial();
	const shift = (item) =>
		poseOf(moved, item).origin.map((v, i) => v - poseOf(beforeMove, item).origin[i]);
	assert(Math.hypot(...shift(rig)) > 0.5);
	close(shift(panel), shift(rig));
	close(shift(sibling), shift(rig));
	assert.deepEqual(moved.motion.links, beforeMove.motion.links);
	await intent({ kind: 'undo' });
	verifyMembers(startPose, await spatial());
	const groupedProject = path.join(root, 'Grouped hinges.mapgyver');
	assert((await post('project-save', { path: groupedProject })).ok);
	await post('project-new', {});
	await until(() => !node(media.uuid));
	assert.equal((await post('project-load', { path: groupedProject })).path, groupedProject);
	await until(() => node(rig.uuid) && node(track.uuid));
	verifyMembers(startPose, await spatial(), false);
	assert.equal(target(node(panel.uuid), 'parent'), rig.uuid);
	assert.equal(target(node(sibling.uuid), 'parent'), rig.uuid);
	proof.cases.push(stage);

	stage = 'review timed clips and typed tracks from the installed probe tool';
	const timelineItems = () => children(child(node(media.uuid), 'timeline'));
	const oldLayers = new Set(timelineItems().map(({ uuid }) => uuid));
	const proposal = (request) =>
		page.evaluate(
			(payload) =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|media_proposal', payload),
			{ media: media.uuid, request }
		);
	const invalidCapture = await proposal({ kind: 'begin' });
	await assert.rejects(() =>
		proposal({
			kind: 'preview',
			session: invalidCapture.session,
			changes: [],
			timelineAppend: [
				{
					handle: 'invalid-layer',
					label: 'Invalid motion',
					clips: [{ handle: 'invalid-clip', label: 'Empty clip', startFrame: 0, endFrame: 0 }]
				}
			]
		})
	);
	await proposal({ kind: 'discard', session: invalidCapture.session });
	await refresh();
	assert.deepEqual(new Set(timelineItems().map(({ uuid }) => uuid)), oldLayers);
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	const currentRow = page
		.locator(
			'section[data-panel-id="media-manager"] [data-tree-node-id="' +
				node(media.uuid).node_id +
				'"]'
		)
		.first();
	await currentRow.getByRole('button', { name: 'Open Inspection tools', exact: true }).click();
	const append = await selectForTool(sibling, 'Add probe motion');
	const motionReview = page.getByRole('dialog', { name: 'Add probe motion' });
	await append.click();
	await motionReview.getByText('Raise probe', { exact: true }).waitFor();
	await motionReview.getByText('Return probe', { exact: true }).waitFor();
	await motionReview.getByText('Outward rotation', { exact: true }).waitFor();
	await motionReview.getByText('Probe focus', { exact: true }).first().waitFor();
	await motionReview.getByText('[0,25,0]', { exact: true }).first().waitFor();
	await refresh();
	assert.deepEqual(new Set(timelineItems().map(({ uuid }) => uuid)), oldLayers);
	await motionReview.getByRole('button', { name: 'Discard' }).click();
	await motionReview.waitFor({ state: 'hidden' });
	await append.click();
	await motionReview.getByRole('button', { name: 'Apply changes' }).click();
	await motionReview.waitFor({ state: 'hidden' });
	let motionLayer;
	await until(() => {
		motionLayer = timelineItems().find((item) => item.meta.label === 'Probe cycle');
		return !!motionLayer;
	});
	assert(oldLayers.size < timelineItems().length);
	assert([...oldLayers].every((uuid) => timelineItems().some((item) => item.uuid === uuid)));
	assert.equal(
		child(child(motionLayer, 'extension_settings'), 'gain').data.param.value.Float,
		0.75
	);
	const motionClips = children(node(motionLayer.uuid)).filter(
		({ node_type }) => node_type === 'golden.timeline.clip'
	);
	assert.deepEqual(
		motionClips.map((clip) => clip.meta.label),
		['Raise probe', 'Return probe']
	);
	for (const [index, motionClip] of motionClips.entries()) {
		const timing = child(motionClip, 'timing');
		assert.equal(child(timing, 'start_ms').data.param.value.Float, index * 1000);
		assert.equal(child(timing, 'length_ms').data.param.value.Float, 1000);
		const tracks = children(child(child(motionClip, 'extension_settings'), 'tracks'));
		const created = tracks.find((entry) => child(entry, 'role').data.param.value.Enum === 'row');
		const focus = tracks.find((entry) => child(entry, 'role').data.param.value.Enum === 'camera');
		assert.equal(target(created, 'target'), sibling.uuid);
		assert.deepEqual(child(created, 'end').data.param.value.Vec3, [0, (1 - index) * 25, 0]);
		assert.equal(child(focus, 'property').data.param.value.Str, 'focus');
		assert.equal(child(focus, 'high').data.param.value.Float, 7 - index * 2);
	}
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	await currentRow.getByRole('button', { name: 'Open 3D Editor', exact: true }).click();
	await frame.press('Home');
	let motionRest;
	await until(async () => {
		motionRest = await spatial();
		return Number(motionRest.at) === 0;
	});
	assert.equal(motionRest.guides.focus, 5);
	await frame.press('ArrowRight');
	await until(async () => {
		const pose = await spatial();
		return (
			Number(pose.at) > 0 &&
			pose.guides.focus > motionRest.guides.focus &&
			JSON.stringify(poseOf(pose, sibling).rotation) !==
				JSON.stringify(poseOf(motionRest, sibling).rotation)
		);
	});
	await frame.press('Home');
	await until(async () => Number((await spatial()).at) === 0);
	await intent({ kind: 'undo' });
	await until(() => !node(motionLayer.uuid));
	assert(motionClips.every((clip) => !node(clip.uuid)));
	assert.deepEqual(new Set(timelineItems().map(({ uuid }) => uuid)), oldLayers);
	await intent({ kind: 'redo' });
	await until(() => motionClips.every((clip) => node(clip.uuid)));
	const motionProject = path.join(root, 'Reviewed motion.mapgyver');
	assert((await post('project-save', { path: motionProject })).ok);
	await post('project-new', {});
	await until(() => !node(media.uuid));
	assert.equal((await post('project-load', { path: motionProject })).path, motionProject);
	await until(() => node(motionLayer.uuid) && motionClips.every((clip) => node(clip.uuid)));
	for (const motionClip of motionClips) {
		const created = children(child(child(node(motionClip.uuid), 'extension_settings'), 'tracks')).find(
			(entry) => child(entry, 'role').data.param.value.Enum === 'row'
		);
		assert.equal(target(created, 'target'), sibling.uuid);
	}
	proof.cases.push(stage);

	stage = 'review a color change from an independent installed package';
	const palette = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::studio.palette-tool:palette',
			label: 'Palette'
		}
	});
	await refresh();
	const paletteMedia = node(palette.reference.media);
	const color = () =>
		child(child(child(node(paletteMedia.uuid), 'parameters'), 'extension_settings'), 'color').data
			.param.value.Color;
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	await page
		.locator(
			'section[data-panel-id="media-manager"] [data-tree-node-id="' + paletteMedia.node_id + '"]'
		)
		.first()
		.getByRole('button', { name: 'Open Palette Editor', exact: true })
		.click();
	await page.frameLocator('iframe[title="Palette Editor"]').getByText('Choose a color').waitFor();
	await page.getByRole('button', { name: 'Use blue', exact: true }).click();
	const paletteReview = page.getByRole('dialog', { name: 'Use blue' });
	await paletteReview.waitFor();
	await refresh();
	assert.deepEqual(color(), [1, 0, 0, 1]);
	await paletteReview.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => color()[2] === 1);
	await intent({ kind: 'undo' });
	await until(() => color()[0] === 1);
	proof.cases.push(stage);
	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (e) {
	await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		path.join(root, 'failure.log'),
		stage + '\n' + errors.join('\n') + '\n' + native.log()
	);
	throw Error(stage, { cause: e });
} finally {
	await native.close();
}
