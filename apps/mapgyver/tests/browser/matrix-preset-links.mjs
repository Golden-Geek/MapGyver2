import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';

export async function verifyMatrixPresetLinksUi({ base, post, edit, page: nativePage = null }) {
	if (nativePage) return verifyLinks(nativePage, post, edit);
	const browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	try {
		const page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
		await page.goto(base);
		await verifyLinks(page, post, edit);
	} finally {
		await browser.close();
	}
}

async function verifyLinks(page, post, edit) {
	const matrixLabel = 'Linked column Matrix';
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: matrixLabel
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const [column] = (await matrix({ kind: 'Inspect' })).snapshot.columns;
	const snapshot = () => post('/api/ui/snapshot', { scope: 'wholeGraph' });
	async function intent(value) {
		const ack = await post('/api/ui/intent', value);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	}
	const child = (graph, parent, decl) =>
		graph.nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
	const initial = await snapshot();
	const quality = initial.nodes.find(
		(node) => node.node_type === 'mapgyver.project.render_quality'
	);
	const source = child(initial, quality, 'color_precision');
	const { membership } = (
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.presets',
			operation: 'edit',
			payload: {
				kind: 'addMember',
				source: source.uuid,
				destination: { kind: 'newGroup', label: 'Linkable cues' }
			}
		})
	).result.value;
	const withGroup = await snapshot();
	const group = withGroup.nodes.find((node) => node.uuid === membership.group);
	const presetRoot = child(withGroup, group, 'presets');
	const labels = ['Opening look', 'Closing look'];
	const cues = [];
	for (const label of labels)
		cues.push(
			(
				await intent({
					kind: 'createUserItem',
					parent: presetRoot.node_id,
					node_type: 'preset',
					label
				})
			).created_node
		);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: matrixLabel, exact: true })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Matrix(?::|$)/ })
		.click();
	const header = page
		.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true })
		.locator(`[role="columnheader"][data-column-id="${column.id}"]`);
	const columnDrag = header.locator('.column-label button');
	const addPanel = async (label) => {
		await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
		await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
	};
	const settings = async () => {
		const graph = await snapshot();
		const node = graph.nodes.find((node) => node.uuid === column.id);
		const folder = child(graph, node, 'preset_link');
		return {
			preset: child(graph, folder, 'preset_link/preset')?.data.param.value.Reference.uuid,
			scope: child(graph, folder, 'preset_link/preset_scope')
		};
	};
	async function expectLink(cue) {
		const deadline = Date.now() + 5000;
		while (Date.now() < deadline) {
			const current = await settings();
			if (current.preset === cue.uuid) return current;
			await delay(40);
		}
		assert.fail(`Column was not linked to preset ${cue.uuid}`);
	}
	await addPanel('Preset');
	const presets = page.getByRole('region', { name: 'Presets', exact: true });
	const presetRow = (cue) =>
		presets.locator(`.outliner-item-content[data-node-id="${cue.node_id}"]`);
	const firstPreset = presetRow(cues[0]).getByRole('button', { name: labels[0], exact: true });
	await firstPreset.dragTo(header);
	const linked = await expectLink(cues[0]);
	assert.equal(linked.scope.data.param.value.Enum, 'This column only');
	await intent({
		kind: 'setParam',
		node: linked.scope.node_id,
		value: { Enum: 'Starting this column' },
		behaviour: 'Append'
	});
	await columnDrag.dragTo(presetRow(cues[1]));
	assert.equal((await expectLink(cues[1])).scope.data.param.value.Enum, 'Starting this column');

	await firstPreset.click();
	await addPanel('Preset Matrix');
	const grid = page.getByRole('grid', { name: 'Preset cells', exact: true });
	await grid.getByRole('button', { name: 'Hide live values', exact: true }).click();
	const presetHeader = (label) => grid.getByRole('columnheader', { name: label, exact: true });
	await presetHeader(labels[0]).locator('.column-header-label').dragTo(header);
	assert.equal((await expectLink(cues[0])).scope.data.param.value.Enum, 'Starting this column');
	await grid.evaluate((element) => {
		element.scrollLeft = element.scrollWidth;
	});
	await columnDrag.dragTo(presetHeader(labels[1]));
	assert.equal((await expectLink(cues[1])).scope.data.param.value.Enum, 'Starting this column');
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	assert.equal((await expectLink(cues[0])).scope.data.param.value.Enum, 'Starting this column');
	await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
	await expectLink(cues[1]);
	const final = await snapshot();
	const members = child(
		final,
		final.nodes.find((node) => node.uuid === group.uuid),
		'members'
	);
	assert.equal(
		final.nodes.filter(
			(node) => members.children.includes(node.node_id) && node.node_type === 'preset_member'
		).length,
		1
	);
}
