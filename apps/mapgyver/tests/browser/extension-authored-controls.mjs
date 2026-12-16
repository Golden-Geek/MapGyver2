import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

const itemLabel = 'Level Controls';
const fieldLabel = 'Gain';

function fields(graph) {
	const item = graph.nodes.find(
		(node) => node.meta.label === itemLabel && node.user_item_kind === 'golden.extension.authored'
	);
	assert(item, 'The package-authored item is in the ordinary project tree');
	const child = (parent, name) => {
		const node = graph.nodes.find(
			(entry) => parent.children.includes(entry.node_id) && entry.decl_id === name
		);
		assert(node, `Missing ${name} in ${parent.meta.label}`);
		return node;
	};
	const settings = child(item, 'settings');
	assert.equal(settings.node_type, 'folder');
	assert.equal(settings.meta.can_be_disabled, false);
	return { item, gain: child(settings, 'gain'), clip: child(settings, 'soft_clip') };
}

export function readAuthoredControls(graph) {
	const { item, gain, clip } = fields(graph);
	return { uuid: item.uuid, gain: gain.data.param.value.Float, clip: clip.data.param.value.Bool };
}

export async function verifyAuthoredControls(page, client) {
	const initial = await client.snapshot();
	const root = initial.nodes.find((node) => node.node_type === 'level_workbench_root');
	assert(root);
	const row = (node) => page.locator(`[data-tree-node-id="${node.node_id}"]`);
	const select = (node) => row(node).getByText(node.meta.label, { exact: true }).click();
	await row(root).click({ button: 'right' });
	const add = page.getByRole('menuitem', { name: `Add ${itemLabel}`, exact: true });
	await add.click();
	await page.getByRole('treeitem', { name: itemLabel, exact: true }).waitFor();
	const graph = await client.snapshot();
	const { item, gain, clip } = fields(graph);
	assert.deepEqual(readAuthoredControls(graph), { uuid: item.uuid, gain: 3, clip: false });
	await client.intent({
		kind: 'setParam',
		node: gain.node_id,
		value: { Float: 12 },
		behaviour: 'Coalesce'
	});
	assert.equal(readAuthoredControls(await client.snapshot()).gain, 10);
	await client.intent({ kind: 'undo' });
	assert.equal((await client.snapshot()).history.undo_len, graph.history.undo_len);
	await select(gain);
	const slider = page.getByRole('slider', { name: `Adjust ${fieldLabel}` });
	await slider.waitFor();
	const startDrag = async () => {
		const box = await slider.boundingBox();
		assert(box && box.width > 40);
		const x = box.x + box.width / 4;
		const y = box.y + box.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		return (fraction, steps = 1) => page.mouse.move(x + box.width * fraction, y, { steps });
	};
	const waitFor = async (test, description) => {
		const deadline = Date.now() + 8000;
		while (!test(await client.snapshot())) {
			assert(Date.now() < deadline, `Timed out waiting for ${description}`);
			await delay(35);
		}
	};
	const value = (snapshot) => readAuthoredControls(snapshot).gain;
	const baseline = graph.history.undo_len;
	const dragBy = await startDrag();
	await dragBy(0.15, 12);
	await waitFor(
		(snapshot) => value(snapshot) > 3 && snapshot.history.active_edit_session,
		'one admitted gesture'
	);
	await dragBy(0.3, 12);
	await page.mouse.up();
	await waitFor(
		(snapshot) =>
			value(snapshot) > 5.5 &&
			!snapshot.history.active_edit_session &&
			snapshot.history.undo_len === baseline + 1,
		'one stored gesture'
	);
	await page.keyboard.press('Control+z');
	await waitFor(
		(snapshot) => value(snapshot) === 3 && snapshot.history.undo_len === baseline,
		'one Undo'
	);

	// Hold the next parameter update in the actual workbench connection, while the UI receives
	// more pointer moves. Selecting another item destroys the editor without flushing those moves.
	await page.addInitScript((target) => {
		const send = WebSocket.prototype.send;
		const probe = { enabled: false, writes: 0, firstValue: null, release: null };
		window.__authoredGestureProbe = probe;
		WebSocket.prototype.send = function (data) {
			if (probe.enabled && typeof data === 'string') {
				const request = JSON.parse(data);
				if (request.intent?.kind === 'setParam' && request.intent.node === target) {
					probe.writes += 1;
					if (probe.writes === 1) {
						probe.firstValue = request.intent.value.Float;
						probe.release = () => send.call(this, data);
						return;
					}
				}
			}
			return send.call(this, data);
		};
	}, gain.node_id);
	await page.reload();
	await select(gain);
	await slider.waitFor();
	await page.evaluate(() => {
		window.__authoredGestureProbe.enabled = true;
	});
	const dragInterrupted = await startDrag();
	await dragInterrupted(0.12);
	await page.waitForFunction(() => window.__authoredGestureProbe.writes === 1);
	const firstValue = await page.evaluate(() => window.__authoredGestureProbe.firstValue);
	assert(firstValue > 3 && firstValue < 4.5);
	await dragInterrupted(0.3, 14);
	assert.equal(await page.evaluate(() => window.__authoredGestureProbe.writes), 1);
	await row(clip)
		.getByText(clip.meta.label, { exact: true })
		.evaluate((element) => element.click());
	await slider.waitFor({ state: 'detached' });
	await page.mouse.up();
	await page.evaluate(() => window.__authoredGestureProbe.release());
	await waitFor(
		(snapshot) => value(snapshot) > 3.5 && !snapshot.history.active_edit_session,
		'the admitted prefix to close after editor teardown'
	);
	assert.equal(
		value(await client.snapshot()),
		firstValue,
		'The uncommitted slider preview was discarded'
	);
	assert.equal(await page.evaluate(() => window.__authoredGestureProbe.writes), 1);
	assert.equal((await client.snapshot()).history.undo_len, baseline + 1);
	await page.keyboard.press('Control+z');
	await waitFor(
		(snapshot) => value(snapshot) === 3 && snapshot.history.undo_len === baseline,
		'interrupted gesture Undo'
	);

	await select(gain);
	await slider.press('End');
	await waitFor(
		(snapshot) => value(snapshot) === 10 && !snapshot.history.active_edit_session,
		'keyboard gesture'
	);
	await page.getByRole('button', { name: 'Reset parameter value' }).click();
	await waitFor((snapshot) => value(snapshot) === 3, 'authored default restored');
	await slider.press('PageUp');
	await waitFor(
		(snapshot) => value(snapshot) === 4 && !snapshot.history.active_edit_session,
		'edited Float prepared for save'
	);
	await select(clip);
	const toggle = page.getByRole('checkbox');
	await toggle.click();
	await waitFor((snapshot) => readAuthoredControls(snapshot).clip, 'typed Boolean edit');
	return {
		saved: readAuthoredControls(await client.snapshot()),
		interruptedValue: firstValue,
		interruptedUndo: true
	};
}
