import assert from 'node:assert/strict';
import path from 'node:path';
import {
	child,
	installExtensionArchive,
	mediaExtensionHost,
	mediaExtensionSettings,
	panelParameterControl
} from './media-extension-host.mjs';
import { openNativeEditor } from './native-editor.mjs';

const archive = process.env.MAPGYVER_TEST_SLIME_PACKAGE;
assert(process.env.MAPGYVER_TEST_BINARY, 'Select a bundled MapGyver build with native preview');
assert(archive, 'Select a packed Slime extension archive');
const host = await openNativeEditor({
	prepareProfile: (data) => installExtensionArchive(path.dirname(data), archive)
});

try {
	const { page } = host;
	page.setDefaultTimeout(10000);
	const {
		authenticate,
		post,
		intent,
		edit,
		graph,
		wait,
		createFromMenu,
		verifyInspectorParameter,
		pixels
	} = mediaExtensionHost(host);
	await authenticate();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const reference = await createFromMenu(page, 'Slime', 'Simulation');
	await verifyInspectorParameter(page, reference.media, 'Slime', 'simulation', 'speed', 1.8);
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 180 } }
	});
	assert.equal(
		(await edit({ kind: 'InspectChannel', reference })).snapshot.definition.source.kind,
		'ExtensionCompute'
	);

	const browserRequests = [];
	page.on('request', (request) => {
		if (request.url().includes('browser-preview') && request.postData()?.includes(reference.media))
			browserRequests.push(request.url());
	});
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));

	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Open Slime Editor' })
		.click();
	const iframe = page.locator('iframe[title="Slime Editor"]');
	const canvas = page
		.frameLocator('iframe[title="Slime Editor"]')
		.getByLabel('Paint into simulation');
	const controls = page.getByRole('complementary', { name: 'Editor controls' });
	await page
		.locator('.native-preview[data-preview-installed="true"]')
		.filter({ has: iframe })
		.waitFor();
	assert.equal(await page.frameLocator('iframe[title="Slime Editor"]').locator('img').count(), 0);

	const settings = async () => {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === reference.media);
		return { nodes, owner: mediaExtensionSettings(nodes, owner) };
	};
	const parameter = async (group, field) => {
		const { nodes, owner } = await settings();
		return child(nodes, child(nodes, owner, group), group + '/' + field);
	};
	await panelParameterControl(controls, 'Paused', 'input[type="checkbox"]').setChecked(true);
	await wait(
		() => parameter('simulation', 'paused'),
		(node) => node.data.param.value.Bool,
		'Paused'
	);
	const numericControls = [
		['Agent count', 'agent_count', 8192, 'Int'],
		['Agent size', 'agent_size', 2, 'Float'],
		['Agent opacity', 'agent_opacity', 0.6, 'Float'],
		['Sensing distance', 'sense', 12, 'Float'],
		['Sensing angle', 'sensing_angle', 50, 'Float'],
		['Rotate angle', 'rotate_angle', 60, 'Float'],
		['Blur', 'blur', 0.25, 'Float'],
		['Decay', 'decay', 0.1, 'Float']
	];
	for (const [label, field, value, kind] of numericControls) {
		const input = panelParameterControl(controls, label, 'input.number-field');
		await input.fill(String(value));
		await input.press('Enter');
		await wait(
			() => parameter('simulation', field),
			(node) => node.data.param.value[kind] === value,
			label
		);
	}

	const bounds = await canvas.boundingBox();
	assert(bounds);
	const point = (x, y) => [bounds.x + x * bounds.width, bounds.y + y * bounds.height];
	assert(
		await canvas.evaluate((element) => {
			const bounds = element.getBoundingClientRect();
			return (
				document.elementFromPoint(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2) ===
				element
			);
		}),
		'Paint surface receives native WebView pointer input'
	);
	const source = { kind: 'Channel', reference };
	const positions = [
		[0.52, 0.25],
		[0.52, 0.74]
	];
	const read = () => pixels(page, source, positions);
	const dark = (rgb) => rgb.every((component) => component < 35);
	await wait(read, (rgb) => rgb?.every(dark), 'Untouched field outside the initial ring');
	const before = await settings();
	await page.mouse.move(...point(0.13, 0.25));
	await page.mouse.down();
	await page.mouse.move(...point(0.85, 0.25), { steps: 8 });
	const problem = await page.getByRole('status').allTextContents();
	assert(!problem.some((message) => message.includes('Error')), problem.join('\n'));
	await wait(
		read,
		(rgb) => rgb && rgb[0][1] > 90 && dark(rgb[1]),
		'Paint reaches the simulation before release'
	);
	await page.mouse.up();
	assert.equal(
		(await settings()).nodes.length,
		before.nodes.length,
		'Painting creates no project nodes'
	);
	assert.equal(child(before.nodes, before.owner, 'seeds'), undefined);

	async function solid(label, rgba) {
		const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'SolidColor', label });
		await edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
		return reference.media;
	}
	const mask = await solid('Mask', [1, 1, 1, 1]);
	const pigment = await solid('Pigment', [1, 0, 0, 1]);
	await page.getByRole('button', { name: 'Add Influence Texture', exact: true }).click();
	async function rows() {
		const { nodes, owner } = await settings();
		const collection = child(nodes, owner, 'influences');
		return (collection.children ?? []).map((id) => nodes.find((node) => node.node_id === id));
	}
	const [row] = await wait(rows, (rows) => rows.length === 1, 'Native collection Add');
	const { nodes } = await settings();
	for (const [decl, uuid] of [
		['texture', mask],
		['color', pigment]
	]) {
		await intent({
			kind: 'setParam',
			node: child(nodes, row, decl).node_id,
			value: { Reference: { uuid } },
			behaviour: 'Append'
		});
	}
	await page.mouse.move(...point(0.15, 0.74));
	await page.mouse.down();
	await page.mouse.move(...point(0.84, 0.74), { steps: 8 });
	await page.mouse.up();
	await wait(
		read,
		(rgb) => rgb && rgb[1][0] > 100 && rgb[1][1] < 60,
		'GPU media texture maps the trail color'
	);
	assert.deepEqual(
		browserRequests,
		[],
		'Native compute editor never requests browser image previews'
	);

	const project = path.join(host.directory, 'slime-native.mapgyver');
	assert.equal((await post('project-save', { path: project })).ok, true);
	await post('project-load', { path: project });
	await wait(rows, (rows) => rows.length === 1, 'Authored texture row survives reload');
	await wait(read, (rgb) => rgb?.every(dark), 'Transient paint is absent after reload');
	assert.deepEqual(errors, []);
	console.log(
		'Native Slime passed live paint, authored controls, GPU texture influences and clean reload.'
	);
} catch (error) {
	throw new Error(host.log(), { cause: error });
} finally {
	await host.close();
}
