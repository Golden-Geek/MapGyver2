import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { screenParameterControls } from './screen-parameters.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const hostname = 'mapgyver.test';
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-screen-masks-'));
const host = await openInitialScreenHeadless(directory, {
	frontend: true,
	browserHostname: hostname
});
let browser;
let token;
async function post(route, payload) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route} ${response.status}`);
	return await response.json();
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
const screenEdit = (payload) => edit('screens', payload);
const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
async function waitFor(test, label) {
	const deadline = Date.now() + 15000;
	while (!(await test())) {
		assert(Date.now() < deadline, label);
		await delay(80);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { snapshot } = await screenEdit({ kind: 'InspectManager' });
	const [screen] = snapshot.screens;
	const [redSurface] = screen.surfaces;
	const extent = { width: 384, height: 288 };
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			target: { kind: 'Spout', sender: 'Mask test', extent }
		}
	});
	async function solid(rgba, extent = { width: 16, height: 16 }) {
		const { reference } = await edit('media', { kind: 'CreateMedia', media_kind: 'SolidColor' });
		await edit('media', {
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent }
		});
		await edit('media', {
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'SolidColor', rgba }
		});
		return reference;
	}
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: redSurface.reference,
		definition: { ...redSurface.definition, source: await solid([1, 0, 0, 1]) }
	});
	const { reference: blue } = await screenEdit({
		kind: 'AddSurface',
		screen: screen.id,
		label: 'Blue Surface'
	});
	const withSurface = (await screenEdit({ kind: 'InspectManager' })).snapshot;
	assert.equal(withSurface.screens[0].surfaces[0].reference.surface, blue.surface);
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: blue,
		definition: {
			...redSurface.definition,
			source: await solid([0, 0, 1, 1]),
			quad: {
				corners: [
					[0.35, 0.35],
					[0.65, 0.35],
					[0.65, 0.65],
					[0.35, 0.65]
				].map(([x, y]) => ({ x, y }))
			}
		}
	});
	browser = await chromium.launch({
		headless: true,
		args: ['--no-proxy-server', `--host-resolver-rules=MAP ${hostname} 127.0.0.1`]
	});
	const page = await browser.newPage({ viewport: { width: 1550, height: 1000 } });
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	page.setDefaultTimeout(10000);
	await page.goto(host.browserBase);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
	const manager = page.getByRole('region', { name: 'Screens', exact: true });
	const screenRow = manager.getByRole('treeitem', { name: screen.label, exact: true });
	const controls = screenParameterControls(page);
	const editor = page.locator('section[data-panel-type="screenWarp"]');
	const image = editor.locator('canvas[data-preview-state="available"]');
	const show = editor.getByRole('button', { name: 'Show masks', exact: true });
	const pixel = (x, y) =>
		image.evaluate(
			(canvas, [x, y]) =>
				Array.from(
					canvas
						.getContext('2d')
						.getImageData(Math.floor(x * canvas.width), Math.floor(y * canvas.height), 1, 1).data
				).slice(0, 3),
			[x, y]
		);
	const black = [0, 0, 0],
		red = [255, 0, 0],
		blueRgb = [0, 0, 255];
	const near = (a, b) => a.every((value, i) => Math.abs(value - b[i]) < 22);
	async function expectPixels(label, samples) {
		await image.waitFor({ timeout: 15000 });
		let observed;
		try {
			await waitFor(async () => {
				observed = await Promise.all(samples.map(([x, y]) => pixel(x, y)));
				return observed.every((value, index) => near(value, samples[index][2]));
			}, label);
		} catch (error) {
			throw new Error(
				`${label}: observed ${JSON.stringify(observed)}, expected ${JSON.stringify(samples)}\n${host.log()}`,
				{ cause: error }
			);
		}
	}
	async function addMask(label) {
		await tab('Screens').click();
		await screenRow.getByRole('button', { name: 'Add child item', exact: true }).click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		await manager.getByRole('button', { name: label, exact: true }).waitFor();
		await tab('Screen Warping').click();
	}
	async function position(x, y) {
		const box = await editor.locator('svg.mask-guides').boundingBox();
		assert(box);
		return [box.x + box.width * x, box.y + box.height * y];
	}
	async function dragHandle(name, x, y, whileHeld = async () => {}) {
		const handle = editor.getByRole('button', { name, exact: true });
		const start = await handle.boundingBox();
		assert(start, name);
		await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
		await page.mouse.down();
		try {
			const [endX, endY] = await position(x, y);
			await page.mouse.move(endX, endY, { steps: 6 });
			await waitFor(
				async () => (await history()).active_edit_session,
				'Mask gesture did not begin'
			);
			await whileHeld();
		} finally {
			await page.mouse.up();
		}
		await waitFor(async () => !(await history()).active_edit_session, 'Mask gesture did not close');
	}
	const history = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history;
	const maskParameter = async (label, field) => {
		const nodes = await graph();
		const mask = nodes.find(
			(node) => node.node_type === 'mapgyver.screen.mask' && node.meta.label === label
		);
		const folder = nodes.find(
			(node) => mask.children.includes(node.node_id) && node.decl_id === 'parameters'
		);
		return nodes.find(
			(node) => folder.children.includes(node.node_id) && node.decl_id === `parameters/${field}`
		).data.param.value;
	};
	await addMask('Rectangle Mask');
	await controls.choice('Shape').waitFor();
	assert.equal(await controls.choice('Shape').inputValue(), 'Rectangle');
	const initialNodes = await graph();
	const initialScreen = initialNodes.find((node) => node.uuid === screen.id);
	assert.deepEqual(
		initialScreen.children
			.map((id) => initialNodes.find((node) => node.node_id === id)?.node_type)
			.filter((type) => type?.startsWith('mapgyver.')),
		['mapgyver.screen.mask', 'mapgyver.surface', 'mapgyver.surface']
	);
	await expectPixels('Rectangle subtract clips both lower Surfaces', [
		[0.5, 0.5, black],
		[0.15, 0.15, red]
	]);
	assert.equal(await show.getAttribute('aria-pressed'), 'false');
	await editor.getByRole('button', { name: 'Mask center', exact: true }).waitFor();
	await tab('Screens').click();
	await screenRow.getByRole('button', { name: screen.label, exact: true }).click();
	await tab('Screen Warping').click();
	await editor.locator('[data-mask-guide]').waitFor({ state: 'detached' });
	await page.mouse.click(...(await position(0.45, 0.45)));
	await editor.getByRole('button', { name: 'Mask rotation', exact: true }).waitFor();
	assert.equal(await controls.choice('Shape').inputValue(), 'Rectangle');
	const beforeRotation = await history();
	await dragHandle('Mask rotation', 0.8, 0.5, () =>
		expectPixels('The rectangle rotates while the pointer is held', [
			[0.28, 0.5, red],
			[0.5, 0.18, black]
		])
	);
	assert(Math.abs((await maskParameter('Rectangle Mask', 'rotation')).Float - 90) < 1);
	assert.equal((await history()).undo_len, beforeRotation.undo_len + 1);
	await expectPixels('The rectangle stays rotated on release', [
		[0.28, 0.5, red],
		[0.5, 0.18, black]
	]);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await expectPixels('Undo restores the unrotated rectangle', [
		[0.28, 0.5, black],
		[0.5, 0.18, red]
	]);
	await show.click();
	await editor.locator('polygon[data-mask-guide]').waitFor();
	await expectPixels('The preview decoration leaves the rendered image intact', [
		[0.5, 0.5, black],
		[0.15, 0.15, red]
	]);

	const nodes = await graph();
	const rectangle = nodes.find((node) => node.node_type === 'mapgyver.screen.mask');
	const screenNode = nodes.find((node) => node.uuid === screen.id);
	const blueNode = nodes.find((node) => node.uuid === blue.surface);
	const beforeMask = screenNode.children[screenNode.children.indexOf(rectangle.node_id) - 1];
	// Moving a Surface above the Mask must leave that Surface untouched.
	await intent({
		kind: 'moveNode',
		node: blueNode.node_id,
		new_parent: screenNode.node_id,
		new_prev_sibling: beforeMask
	});
	await expectPixels('An upper Surface covers the mask hole', [
		[0.5, 0.5, blueRgb],
		[0.3, 0.3, black]
	]);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await expectPixels('Undo restores the mixed stack', [[0.5, 0.5, black]]);

	await addMask('Circle Mask');
	await controls.choice('Operation').selectOption('Add');
	await expectPixels('Add restores the lower content within the circle', [
		[0.5, 0.5, blueRgb],
		[0.28, 0.28, black]
	]);
	await dragHandle('Ellipse scale X', 0.78125, 0.5);
	await dragHandle('Ellipse scale Y', 0.5, 0.625);
	const { Vec2: ellipseScale } = await maskParameter('Circle Mask', 'ellipse_scale');
	assert(Math.abs(ellipseScale[0] - 1.5) < 0.02 && Math.abs(ellipseScale[1] - 0.5) < 0.02);
	await expectPixels('The ellipse has independently scaled axes', [
		[0.63, 0.5, blueRgb],
		[0.5, 0.7, black]
	]);
	await dragHandle('Mask rotation', 0.8, 0.5, () =>
		expectPixels('The ellipse changes orientation while the pointer is held', [
			[0.63, 0.5, black],
			[0.5, 0.7, red]
		])
	);
	assert(Math.abs((await maskParameter('Circle Mask', 'rotation')).Float - 90) < 1);
	await expectPixels('The ellipse stays rotated on release', [
		[0.63, 0.5, black],
		[0.5, 0.7, red]
	]);
	for (const _ of [1, 2, 3]) {
		const current = await history();
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await waitFor(
			async () => (await history()).undo_len === current.undo_len - 1,
			'Undo must revert one ellipse gesture'
		);
	}
	await controls.choice('Operation').selectOption('Intersect');
	await expectPixels('Intersect with the subtracted region leaves neither sample visible', [
		[0.5, 0.5, black],
		[0.15, 0.15, black]
	]);
	await controls.parameter('Reverse').getByRole('checkbox').check();
	await expectPixels('Reverse uses the outside of the circle', [
		[0.5, 0.5, black],
		[0.15, 0.15, red]
	]);

	await addMask('Bezier Mask');
	await controls.choice('Operation').selectOption('Add');
	const { definition: smallScreen } = await screenEdit({
		kind: 'InspectScreen',
		screen: screen.id
	});
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...smallScreen,
			target: { ...smallScreen.target, extent: { width: 1920, height: 1080 } }
		}
	});
	await editor.locator('path[data-mask-guide]').waitFor();
	await expectPixels('The closed Bézier path restores its interior', [
		[0.5, 0.5, blueRgb],
		[0.29, 0.5, red]
	]);
	const anchor = editor.getByRole('button', { name: 'Bézier anchor 1', exact: true });
	await anchor.click();
	await editor.getByRole('button', { name: 'Incoming Bézier handle', exact: true }).waitFor();
	await editor.getByRole('button', { name: 'Outgoing Bézier handle', exact: true }).waitFor();
	const originalPath = await editor.locator('path[data-mask-guide]').getAttribute('d');
	const heldFeedbackMs = [];
	async function sampleHeld(expected) {
		const start = performance.now();
		await expectPixels('The Bézier mask changes while the pointer is held', [
			[0.29, 0.5, expected]
		]);
		heldFeedbackMs.push(Math.round(performance.now() - start));
	}
	await dragHandle('Bézier anchor 1', 0.36, 0.5, async () => {
		await sampleHeld(black);
		await page.mouse.move(...(await position(0.24, 0.5)), { steps: 4 });
		await sampleHeld(red);
		await page.mouse.move(...(await position(0.36, 0.5)), { steps: 4 });
		await sampleHeld(black);
	});
	await waitFor(
		async () => (await editor.locator('path[data-mask-guide]').getAttribute('d')) !== originalPath,
		'Anchor drag did not update the path'
	);
	await expectPixels('The edited path updates the mask coverage', [[0.29, 0.5, black]]);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await waitFor(
		async () => (await editor.locator('path[data-mask-guide]').getAttribute('d')) === originalPath,
		'Undo did not restore the anchor'
	);
	await expectPixels('Undo restores coverage', [[0.29, 0.5, red]]);
	const items = await graph();
	const curve = items.find((node) => node.meta.label === 'Bezier Mask');
	const folder = items.find(
		(node) => curve.children.includes(node.node_id) && node.decl_id === 'parameters'
	);
	const operation = items.find(
		(node) => folder.children.includes(node.node_id) && node.decl_id === 'parameters/operation'
	);
	for (const [anti_aliasing, mode, color] of [
		['Smooth2x', 'Subtract', black],
		['Smooth4x', 'Add', red]
	]) {
		await screenEdit({
			kind: 'ConfigureScreen',
			screen: screen.id,
			definition: { ...smallScreen, anti_aliasing }
		});
		await intent({
			kind: 'setParam',
			node: operation.node_id,
			value: { Enum: mode },
			behaviour: 'Append'
		});
		await expectPixels(`${anti_aliasing} preserves mask coverage`, [
			[0.29, 0.5, color],
			[0.28, 0.28, black]
		]);
	}
	const authoredLayers = async () => {
		const nodes = await graph();
		const screenNode = nodes.find((node) => node.uuid === screen.id);
		return screenNode.children
			.map((id) => nodes.find((node) => node.node_id === id))
			.filter((node) => ['mapgyver.surface', 'mapgyver.screen.mask'].includes(node?.node_type));
	};
	const previousLayers = (await authoredLayers()).map((node) => node.uuid);
	await tab('Screens').click();
	await screenRow.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Surface', exact: true }).click();
	await waitFor(async () => {
		const layers = await authoredLayers();
		return (
			layers.length === previousLayers.length + 1 && layers[0].node_type === 'mapgyver.surface'
		);
	}, 'The ordinary Surface menu did not create its item above the masks');
	const inserted = (await authoredLayers())[0];
	await page
		.getByRole('tab')
		.filter({ hasText: `Inspector: ${inserted.meta.label}` })
		.waitFor();
	await tab('Screen Warping').click();
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await waitFor(async () => {
		const layers = await authoredLayers();
		return (
			layers.length === previousLayers.length &&
			layers.every((node, index) => node.uuid === previousLayers[index])
		);
	}, 'Undo should remove the new Surface and restore the mixed order');

	const label = 'Feather test';
	const { screen: warpedScreen, surface: warped } = await screenEdit({
		kind: 'CreateScreen',
		label
	});
	const small = { width: 96, height: 96 };
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: warpedScreen,
		definition: {
			...smallScreen,
			anti_aliasing: 'Raw',
			target: { kind: 'Spout', sender: 'Feather test', extent: small }
		}
	});
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: warped,
		definition: {
			source: await solid([1, 0, 0, 0.5], small),
			crop: { x: 0.25, y: 0.25, width: 0.5, height: 0.5 },
			quad: {
				corners: [
					{ x: 0.25, y: 0.125 },
					{ x: 0.875, y: 0.125 },
					{ x: 0.75, y: 0.875 },
					{ x: 0.125, y: 0.875 }
				]
			},
			opacity: 1,
			enabled: true,
			calibration: 'Off'
		}
	});
	async function setMask(mask, field, value) {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === mask);
		const folder = nodes.find(
			(node) => owner.children.includes(node.node_id) && node.decl_id === 'parameters'
		);
		const parameter = nodes.find(
			(node) => folder.children.includes(node.node_id) && node.decl_id === `parameters/${field}`
		);
		await intent({ kind: 'setParam', node: parameter.node_id, value, behaviour: 'Append' });
	}
	await tab('Screens').click();
	const warpedRow = manager.getByRole('treeitem', { name: label, exact: true });
	if ((await warpedRow.getAttribute('aria-expanded')) !== 'true') {
		await warpedRow.focus();
		await warpedRow.press('ArrowRight');
	}
	const warpedNode = (await graph()).find((node) => node.uuid === warped.surface);
	await manager
		.locator(`[data-tree-node-id="${warpedNode.node_id}"]`)
		.getByRole('button', { name: warpedNode.meta.label, exact: true })
		.click();
	await tab('Surface Source').click();
	const sourceEditor = page.getByRole('application', { name: 'Surface source view' });
	await sourceEditor.getByRole('button', { name: 'Masks', exact: true }).click();
	await sourceEditor.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Rectangle Mask', exact: true }).click();
	await sourceEditor.getByRole('button', { name: 'Mask center', exact: true }).waitFor();
	const sourceNodes = await graph();
	const surfaceOwner = sourceNodes.find((node) => node.uuid === warped.surface);
	const surfaceMask = sourceNodes.find(
		(node) =>
			surfaceOwner.children.includes(node.node_id) && node.node_type === 'mapgyver.screen.mask'
	).uuid;
	await setMask(surfaceMask, 'size', { Vec2: [0.25, 1] });
	await controls.setNumber('Feather', 8);
	const { reference: background } = await screenEdit({
		kind: 'AddSurface',
		screen: warpedScreen,
		label: 'Feather backdrop'
	});
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: background,
		definition: {
			...(await screenEdit({ kind: 'InspectSurface', reference: background })).snapshot.definition,
			source: await solid([0, 0, 1, 1], small)
		}
	});
	const layers = await graph();
	await intent({
		kind: 'moveNode',
		node: layers.find((node) => node.uuid === background.surface).node_id,
		new_parent: layers.find((node) => node.uuid === warpedScreen).node_id,
		new_prev_sibling: surfaceOwner.node_id
	});
	const { mask: screenMask } = await screenEdit({
		kind: 'AddMask',
		screen: warpedScreen,
		shape: 'Rectangle'
	});
	await setMask(screenMask, 'center', { Vec2: [0.765625, 0.5] });
	await setMask(screenMask, 'size', { Vec2: [0.125, 1] });
	await setMask(screenMask, 'feather', { Float: 8 });
	await tab('Screens').click();
	await manager.getByRole('button', { name: label, exact: true }).click();
	await tab('Screen Warping').click();
	await expectPixels('Warped Surface coverage feathers over the lower Surface', [
		[24.5 / 96, 48.5 / 96, [188, 0, 188]],
		[48.5 / 96, 48.5 / 96, blueRgb],
		[74.5 / 96, 48.5 / 96, black]
	]);
	await waitFor(async () => {
		const [r, g, b] = await pixel(33.5 / 96, 48.5 / 96);
		// The JPEG preview subsamples chroma. The native readback test checks precise coverage.
		return r > 28 && r < 150 && g < 20 && b > 200;
	}, 'The soft edge must mix the two Surfaces');
	assert.deepEqual(errors, []);
	console.log(
		`Masks passed live geometry, Raw/2×/4× pixels, grouped history, and independently feathered warped Surface and Screen output. Held 1080p Bézier pixel feedback observed in ${heldFeedbackMs.join(', ')} ms.`
	);
} finally {
	await browser?.close();
	await host.close();
}
