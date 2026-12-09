import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const { base, page, close } = await openNativeEditor();
let token;
async function post(route, body) {
	const response = await fetch(base + route, {
		method: 'POST',
		signal: AbortSignal.timeout(7000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
const snapshot = () => post('/api/ui/snapshot', { scope: 'wholeGraph' });
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));

function editor(id, kind) {
	const tab = page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
	const panel = page.locator(`section.workbench-editor[data-panel-id="${id}"]`);
	return { tab, panel, add: panel.getByRole('button', { name: `Add a new ${kind}`, exact: true }) };
}

const editors = [
	{ kind: 'Composition', id: 'composition', target: 'data-spatial-media' },
	{ kind: 'Sequence', id: 'timeline' },
	{ kind: 'Matrix', id: 'matrix', target: 'data-matrix-target' }
];

try {
	token = (await post('/api/ui/session', {})).token;
	const before = await snapshot();
	for (const { id, kind } of editors) {
		const { tab, add } = editor(id, kind);
		await tab.click();
		await add.waitFor();
	}
	assert.equal((await snapshot()).history.undo_len, before.history.undo_len);
	for (const [index, { id, kind, target }] of editors.entries()) {
		const { tab, panel, add } = editor(id, kind);
		await tab.click();
		await add.click();
		if (kind === 'Sequence') {
			await panel.getByRole('slider', { name: 'Sequence playhead' }).waitFor();
		} else {
			await panel.locator(`xpath=self::*[@${target} != '']`).waitFor();
		}
		await add.waitFor({ state: 'detached' });
		const after = await snapshot();
		const created = after.nodes.filter(
			(node) => node.node_type === 'mapgyver.media' && node.meta.label === kind
		);
		assert.equal(created.length, 1, `${kind} should create one media`);
		if (target) assert.equal(await panel.getAttribute(target), created[0].uuid);
		assert.equal(after.history.undo_len, before.history.undo_len + index + 1);
	}
	for (const [index, { id, kind }] of editors.toReversed().entries()) {
		const { tab, add } = editor(id, kind);
		await tab.click();
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		// A newly shown editor can render its empty state before the undo is applied.
		const expected = before.history.undo_len + editors.length - index - 1;
		const deadline = Date.now() + 5000;
		let after = await snapshot();
		while (after.history.undo_len !== expected && Date.now() < deadline) {
			await delay(25);
			after = await snapshot();
		}
		assert.equal(after.history.undo_len, expected, `${kind} should undo one edit`);
		assert.equal(after.history.redo_len, index + 1, `${kind} should add one redo step`);
		assert.ok(
			!after.nodes.some((node) => node.node_type === 'mapgyver.media' && node.meta.label === kind),
			`Undo should remove ${kind}`
		);
		await add.waitFor();
	}
	assert.deepEqual(errors, []);
	console.log(
		'Matrix, Sequence and Composition empty-state creation, editor binding and Undo passed.'
	);
} finally {
	await close();
}
