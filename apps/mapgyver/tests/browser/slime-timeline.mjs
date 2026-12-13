import assert from 'node:assert/strict';
import path from 'node:path';
import { child, installExtensionArchive, mediaExtensionHost } from './media-extension-host.mjs';
import { openNativeEditor } from './native-editor.mjs';

const archive = process.env.MAPGYVER_TEST_SLIME_PACKAGE;
assert(process.env.MAPGYVER_TEST_BINARY, 'Select the bundled MapGyver executable');
assert(archive, 'Select the Slime extension archive');
const host = await openNativeEditor({
	prepareProfile: (data) => installExtensionArchive(path.dirname(data), archive)
});

try {
	const { page } = host;
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	const { authenticate, edit, graph, wait } = mediaExtensionHost(host);
	await authenticate();
	const { reference: slime } = await edit({
		kind: 'CreateMediaByType',
		media_type: 'mapgyver.media.extension:mapgyver.examples.slime:slime',
		folder: null,
		label: null
	});
	await edit({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Preset Sequence' });

	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}$`) });
	await tab('Medias').click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Preset Sequence' })
		.click();
	await tab('Sequence Editor').click();
	const editor = page.getByRole('group', { name: 'Sequence timeline' });
	async function addLayer(label) {
		await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		const row = editor.locator('[data-sequence-layer-row]').filter({
			has: page.getByRole('button', { name: label, exact: true })
		});
		await row.waitFor();
		return row;
	}
	const mediaRow = await addLayer('Media Layer');
	await edit({
		kind: 'DropSequenceSource',
		layer: await mediaRow.getAttribute('data-sequence-layer-row'),
		source: slime.channel,
		start_ms: 0,
		copy: false
	});
	const presetRow = await addLayer('Slime Presets');
	const addPreset = presetRow.getByRole('button', { name: 'Add child item' });
	const layer = await presetRow.getAttribute('data-sequence-layer-row');
	async function blocks() {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === layer);
		return nodes
			.filter(
				(node) =>
					owner.children.includes(node.node_id) &&
					node.node_type === 'mapgyver.sequence.preset_block'
			)
			.map((block) => {
				const time = child(nodes, block, 'timing');
				const parameter = child(nodes, child(nodes, block, 'preset_settings'), 'speed');
				return {
					uuid: block.uuid,
					label: block.meta.label,
					parameter: parameter.node_id,
					start: child(nodes, time, 'start_ms').data.param.value.Float,
					length: child(nodes, time, 'length_ms').data.param.value.Float,
					speed: parameter.data.param.value.Float
				};
			});
	}
	async function editSpeed(block, speed) {
		const input = page
			.locator(`[data-panel-id="inspector"][data-inspected-uuid="${block.uuid}"]`)
			.locator(`.parameter-inspector[data-node-id="${block.parameter}"] input.number-field`);
		await input.fill(String(speed));
		await input.press('Enter');
		await wait(
			blocks,
			(items) => items.find(({ uuid }) => uuid === block.uuid)?.speed === speed,
			'Preset Speed edited in Inspector'
		);
	}

	await addPreset.click();
	const [first] = await wait(blocks, (items) => items.length === 1, 'First Slime preset');
	await presetRow.getByRole('group', { name: first.label, exact: true }).click();
	await editSpeed(first, 1);
	const ruler = editor.getByRole('slider', { name: 'Sequence playhead' });
	const bounds = await ruler.boundingBox();
	assert(bounds);
	await ruler.click({ position: { x: bounds.width / 60, y: bounds.height / 2 } });
	await wait(
		async () => Number(await ruler.getAttribute('aria-valuenow')),
		(position) => position > first.start && position < first.start + first.length,
		'Seek inside first preset'
	);
	await addPreset.click();
	const pair = await wait(blocks, (items) => items.length === 2, 'Second Slime preset');
	const second = pair.find(({ uuid }) => uuid !== first.uuid);
	assert(second.start > first.start && second.start < first.start + first.length);
	await presetRow.locator('.clip-overlap').waitFor({ state: 'visible' });
	const secondBlock = presetRow.getByRole('group', { name: second.label, exact: true });
	const secondBounds = await secondBlock.boundingBox();
	assert(secondBounds);
	await secondBlock.click({
		position: { x: secondBounds.width * 0.8, y: secondBounds.height / 2 }
	});
	await editSpeed(second, 3);

	const nodes = await graph();
	const source = nodes.find((node) => node.uuid === slime.media);
	const settings = child(
		nodes,
		child(nodes, source, 'parameters'),
		'parameters/extension_settings'
	);
	const simulation = child(nodes, settings, 'simulation');
	assert.equal(child(nodes, simulation, 'simulation/speed').data.param.value.Float, 1.3);
	assert.deepEqual(errors, []);
	console.log(
		'Slime Presets passed timeline creation, overlap, and editing typed blocks in the Inspector.'
	);
} finally {
	await host.close();
}
