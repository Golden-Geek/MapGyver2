import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-webcam-'));
const camera = process.env.MAPGYVER_TEST_WEBCAM;
const controlLabels = {
	Brightness: 'Brightness',
	Contrast: 'Contrast',
	Hue: 'Hue',
	Saturation: 'Saturation',
	Sharpness: 'Sharpness',
	Gamma: 'Gamma',
	WhiteBalance: 'White Balance',
	BacklightCompensation: 'Backlight Compensation',
	Gain: 'Gain',
	Exposure: 'Exposure',
	Focus: 'Focus',
	Zoom: 'Zoom',
	Pan: 'Pan',
	Tilt: 'Tilt',
	Roll: 'Roll',
	Iris: 'Iris'
};
const host = await openInitialScreenHeadless(directory, {
	frontend: true,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let browser, token;

async function post(route, body) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(body) {
	const ack = await post('/api/ui/intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });

async function wait(fn, accept) {
	const deadline = Date.now() + 15000;
	for (;;) {
		const result = await fn();
		if (accept(result)) return result;
		assert(Date.now() < deadline, JSON.stringify(result));
		await delay(250);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
	const pageErrors = [];
	page.on('pageerror', (error) => pageErrors.push(error.message));
	page.setDefaultTimeout(15000);
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Inputs', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Webcam', exact: true }).click();
	await manager.getByRole('button', { name: 'Webcam', exact: true }).click();
	const { snapshot } = await media({ kind: 'InspectManager' });
	const { reference } = snapshot.media.find((item) => item.media_kind === 'Webcam').channels[0];
	const settings = async () =>
		(await media({ kind: 'InspectChannel', reference })).snapshot.definition.source.settings;
	const catalog = async () =>
		(await media({ kind: 'InspectWebcam', reference, refresh: false })).catalog;
	const refreshCatalog = async () => {
		await media({ kind: 'InspectWebcam', reference, refresh: true });
		return wait(catalog, (value) => !value.loading);
	};
	const channelGraph = async () => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const byId = new Map(nodes.map((node) => [node.node_id, node]));
		const channel = nodes.find((node) => node.uuid === reference.channel);
		const params = channel.children
			.map((id) => byId.get(id))
			.find((node) => node.decl_id === 'parameters');
		return { channel, parameters: params.children.map((id) => byId.get(id)) };
	};
	const parameterNodes = async () => (await channelGraph()).parameters;
	const declarationFor = (control) =>
		'parameters/webcam_' + control.replace(/(?!^)([A-Z])/g, '_$1').toLowerCase();
	const deviceNodes = async () =>
		(await parameterNodes()).filter(
			(node) =>
				node.decl_id.startsWith('parameters/webcam_') &&
				![
					'parameters/webcam_device',
					'parameters/webcam_capture_mode',
					'parameters/webcam_flip'
				].includes(node.decl_id)
		);
	const controlNode = async (control) =>
		(await deviceNodes()).find((node) => node.decl_id === declarationFor(control));
	const controlInspector = async (control) => {
		const node = await controlNode(control);
		assert(node);
		return page.locator(`.node-inspector[data-node-id="${node.node_id}"]`);
	};
	const discovered = await wait(catalog, (value) => !value.loading);
	const unassigned = { device: null, mode: null, controls: {}, flip: true };
	const initial = { ...unassigned, device: discovered.devices[0]?.id ?? null };
	assert.deepEqual(await wait(settings, (value) => value.device === initial.device), initial);
	await intent({ kind: 'undo' });
	assert(
		!(await media({ kind: 'InspectManager' })).snapshot.media.some(
			(item) => item.media_kind === 'Webcam'
		)
	);
	await intent({ kind: 'redo' });
	assert.deepEqual(await settings(), initial);
	await manager.getByRole('button', { name: 'Webcam', exact: true }).click();
	const defaults = await deviceNodes();
	assert.equal(defaults.length, Object.keys(controlLabels).length);
	for (const [control, label] of Object.entries(controlLabels)) {
		assert.equal(
			defaults.find((node) => node.decl_id === declarationFor(control)).meta.label,
			label
		);
	}
	assert(
		defaults.every(
			(node) => node.node_type === 'int' && node.meta.can_be_disabled && !node.meta.enabled
		)
	);
	const fields = await parameterNodes();
	const field = (name) => fields.find((node) => node.decl_id === `parameters/webcam_${name}`);
	assert.deepEqual(field('device').data.param.value, { Enum: initial.device ?? '' });
	assert.deepEqual(field('capture_mode').data.param.value, { Enum: '' });
	const flipField = field('flip');
	assert.deepEqual(flipField.data.param.value, { Bool: true });
	const flip = page
		.locator(`.node-inspector[data-node-id="${flipField.node_id}"]`)
		.getByRole('checkbox');
	await flip.waitFor();
	const { channel } = await channelGraph();
	const channelUi = page.locator(`.node-inspector[data-node-id="${channel.node_id}"]`);
	const header = channelUi.locator(':scope > .node-header');
	const chip = header.getByTitle('Active webcam capture format', { exact: true });
	assert.equal(await page.getByRole('button', { name: 'Refresh cameras', exact: true }).count(), 0);
	assert(await flip.isChecked());
	await flip.uncheck();
	await wait(settings, (value) => !value.flip);
	await intent({ kind: 'undo' });
	assert.deepEqual(await settings(), initial);
	await intent({ kind: 'redo' });
	assert.equal((await settings()).flip, false);
	await intent({ kind: 'undo' });
	assert.deepEqual(await settings(), initial);
	let configured, toggle, control;

	if (camera) {
		assert(discovered.supported, JSON.stringify(discovered));
		const device = discovered.devices.find((device) => device.name === camera);
		assert(device, `Camera ${camera} was not found`);
		const cameraSelect = page.getByRole('combobox', { name: 'Camera', exact: true });
		assert(await cameraSelect.evaluate((node) => node.classList.contains('dropdown-editor')));
		await cameraSelect.selectOption(device.id);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Media Preview(?::|$)/ })
			.click();
		const view = page.locator('[data-panel-id="media-preview"]');
		const canvas = view.locator('canvas[data-preview-state="available"]');
		await page.getByRole('combobox', { name: 'Browser Preview Quality' }).selectOption('high');
		const first = await wait(catalog, (value) => value.active_mode != null);
		await canvas.waitFor();
		const assertChip = async (mode) => {
			const fps = Number((mode.fps_numerator / mode.fps_denominator).toFixed(2));
			const label = `${mode.width} × ${mode.height} · ${fps} fps · ${mode.format}`;
			await chip.filter({ hasText: label }).waitFor();
			assert.equal(await chip.textContent(), label);
		};
		await assertChip(first.active_mode);
		const channelToggle = header.locator('.node-title');
		await channelToggle.press('Enter');
		assert.equal(await channelToggle.getAttribute('aria-checked'), 'false');
		await assertChip(first.active_mode);
		await channelToggle.press('Enter');
		const mode =
			first.modes.find(
				(mode) => mode.width !== first.active_mode.width || mode.height !== first.active_mode.height
			) ?? first.active_mode;
		const id = [
			mode.width,
			mode.height,
			mode.fps_numerator,
			mode.fps_denominator,
			mode.format
		].join(':');
		const resolution = page.getByRole('combobox', { name: 'Capture Resolution', exact: false });
		await resolution.selectOption(id);
		const changed = await wait(catalog, (value) =>
			Object.keys(mode).every((key) => value.active_mode?.[key] === mode[key])
		);
		await assertChip(changed.active_mode);
		assert.equal(
			await channelUi
				.getByRole('status')
				.filter({ hasText: /^Capturing / })
				.count(),
			0
		);
		await canvas.waitFor();
		const outputSize = { kind: 'Fixed', extent: { width: 640, height: 480 } };
		await media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: outputSize
		});
		assert.deepEqual(
			(await media({ kind: 'InspectChannel', reference })).snapshot.definition.size,
			outputSize
		);
		await page.waitForFunction(() => {
			const surface = document.querySelector(
				'[data-panel-id="media-preview"] section[aria-label="Channel preview"] .surface'
			);
			if (!surface) return false;
			const [width, height] = surface.style.aspectRatio.split('/').map(Number);
			return width / height === 640 / 480;
		});
		await canvas.waitFor();
		const baseline = await refreshCatalog();
		const row = baseline.controls.find(
			(info) => info.supports_manual && info.maximum > info.minimum
		);
		if (row) {
			control = row.control;
			const inspector = await controlInspector(row.control);
			await inspector.getByText(row.label, { exact: true }).waitFor();
			toggle = inspector.getByRole('switch', { name: 'Toggle node enabled', exact: true });
			await toggle.waitFor();
			assert.equal(await toggle.getAttribute('aria-checked'), 'false');
			assert.equal((await settings()).controls[row.control], undefined);
			await toggle.click();
			await wait(settings, (value) => value.controls[row.control]?.kind === 'Manual');
			const input = inspector.getByRole('spinbutton');
			const expectedValue =
				row.value === row.minimum ? row.minimum + row.step : row.value - row.step;
			await input.fill(String(expectedValue));
			await input.press('Tab');
			await wait(settings, (value) => value.controls[row.control]?.value === expectedValue);
			// Wait for the worker to accept the new request before probing its current properties.
			await wait(catalog, (value) => value.active_mode != null && !value.message);
			const authored = await settings();
			await wait(refreshCatalog, (value) =>
				value.controls.some(
					(info) =>
						info.control === row.control && info.value === authored.controls[row.control].value
				)
			);
			assert.equal((await catalog()).message, null);
			await toggle.click();
			await wait(settings, (value) => !value.controls[row.control]);
			await wait(catalog, (value) => value.active_mode != null && !value.message);
			await wait(
				refreshCatalog,
				(value) =>
					value.active_mode &&
					value.controls.some(
						(info) =>
							info.control === row.control &&
							info.current.kind === row.current.kind &&
							(row.current.kind !== 'Manual' || info.current.value === row.current.value)
					)
			);
			await canvas.waitFor();
			await toggle.click();
			await wait(settings, (value) => value.controls[row.control]?.value === expectedValue);
			console.log(`Camera reported the authored ${row.label} value.`);
		}
		await flip.uncheck();
		configured = await wait(settings, (value) => !value.flip);
		await wait(catalog, (value) => value.active_mode != null && !value.message);
		await canvas.waitFor();
		assert.deepEqual(configured.mode, mode);
		assert.notEqual(configured.device, null);
		console.log(
			`Live preview accepted ${mode.width}×${mode.height} capture and a 640×480 media resolution.`
		);
	} else {
		// Offline authoring preserves a disconnected device and its previously chosen mode.
		configured = {
			device: 'unplugged-webcam',
			mode: { width: 1280, height: 720, fps_numerator: 30, fps_denominator: 1, format: 'MJPG' },
			controls: { Focus: { kind: 'Manual', value: 20 }, Brightness: { kind: 'Manual', value: 12 } },
			flip: false
		};
		await media({
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'Webcam', settings: configured }
		});
		await intent({ kind: 'undo' });
		assert.deepEqual(await settings(), initial);
		await intent({ kind: 'redo' });
		await chip.waitFor({ state: 'hidden' });
		control = 'Brightness';
		toggle = (await controlInspector(control)).getByRole('switch', {
			name: 'Toggle node enabled',
			exact: true
		});
	}
	assert.deepEqual(await settings(), configured);
	await assert.rejects(
		media({
			kind: 'ConfigureChannel',
			reference,
			source: {
				kind: 'Webcam',
				settings: { ...configured, mode: { ...configured.mode, fps_denominator: 0 } }
			}
		}),
		/Invalid Webcam capture mode/
	);
	assert.deepEqual(await settings(), configured);
	let saved = configured;
	if (toggle && control) {
		const disabled = { ...configured, controls: { ...configured.controls } };
		delete disabled.controls[control];
		await toggle.click();
		await wait(settings, (value) => !value.controls[control]);
		assert.deepEqual(await settings(), disabled);
		await intent({ kind: 'undo' });
		assert.deepEqual(await settings(), configured);
		await intent({ kind: 'redo' });
		assert.deepEqual(await settings(), disabled);
		saved = disabled;
	}
	const project = path.join(directory, 'webcam.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	assert((await post('/api/ui/project-new', {})).ok);
	assert.equal((await post('/api/ui/project-load', { path: project })).path, project);
	assert.deepEqual(await settings(), saved);
	if (toggle && control) {
		const node = await controlNode(control);
		assert.equal(node.meta.enabled, false);
		await intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled: true } });
		assert.deepEqual(await settings(), configured);
	}

	// Clearing Camera removes the effective capture settings without changing Flip or the saved values.
	const cameraNode = (await parameterNodes()).find(
		(node) => node.decl_id === 'parameters/webcam_device'
	);
	await intent({
		kind: 'setParam',
		node: cameraNode.node_id,
		value: { Enum: '' },
		behaviour: 'Append'
	});
	assert.deepEqual(await settings(), { ...unassigned, flip: false });
	await media({ kind: 'InspectWebcam', reference, refresh: true });
	await wait(catalog, (value) => !value.loading);
	assert.deepEqual(await settings(), { ...unassigned, flip: false });
	const clearedPath = path.join(directory, 'webcam-cleared.mapgyver');
	assert((await post('/api/ui/project-save', { path: clearedPath })).ok);
	await intent({ kind: 'undo' });
	assert.deepEqual(await settings(), configured);
	assert.equal((await post('/api/ui/project-load', { path: clearedPath })).path, clearedPath);
	await wait(catalog, (value) => !value.loading);
	assert.deepEqual(await settings(), { ...unassigned, flip: false });

	const legacy = JSON.parse(await readFile(project, 'utf8'));
	function find(record, uuid) {
		if (record.uuid === uuid) return record;
		for (const child of record.children ?? []) {
			const found = find(child, uuid);
			if (found) return found;
		}
	}
	const params = find(legacy.root, reference.channel).children.find(
		(node) => node.meta.decl_id === 'parameters'
	);
	assert(!params.children.some((node) => node.meta.decl_id === 'parameters/webcam_settings'));
	const mislabeled = structuredClone(legacy);
	const mislabeledParams = find(mislabeled.root, reference.channel).children.find(
		(node) => node.meta.decl_id === 'parameters'
	);
	const badLabel = mislabeledParams.children.find(
		(node) => node.meta.decl_id === declarationFor('Brightness')
	);
	const mislabeledBrightness = badLabel ?? {
		uuid: randomUUID(),
		type: 'int',
		meta: { decl_id: declarationFor('Brightness'), enabled: false },
		data: { value: { Int: 12 } }
	};
	if (!badLabel) mislabeledParams.children.push(mislabeledBrightness);
	const mislabeledFields = [
		[
			mislabeledParams.children.find(
				(node) => node.meta.decl_id === 'parameters/webcam_capture_mode'
			),
			'Capture Resolution'
		],
		[
			mislabeledParams.children.find((node) => node.meta.decl_id === 'parameters/webcam_device'),
			'Camera'
		],
		[
			mislabeledParams.children.find((node) => node.meta.decl_id === 'parameters/webcam_flip'),
			'Flip'
		],
		[mislabeledBrightness, 'Brightness']
	];
	for (const [field] of mislabeledFields) {
		assert(field);
		field.meta.label = field.type;
	}
	const mislabeledPath = path.join(directory, 'webcam-mislabeled.mapgyver');
	await writeFile(mislabeledPath, JSON.stringify(mislabeled));
	assert.equal((await post('/api/ui/project-load', { path: mislabeledPath })).path, mislabeledPath);
	const restored = new Map((await parameterNodes()).map((node) => [node.decl_id, node]));
	for (const [field, label] of mislabeledFields) {
		assert.equal(restored.get(field.meta.decl_id).uuid, field.uuid);
		assert.equal(restored.get(field.meta.decl_id).meta.label, label);
	}
	assert.deepEqual(await settings(), saved);
	await manager.getByRole('button', { name: 'Webcam', exact: true }).click();
	await page.getByRole('combobox', { name: 'Capture Resolution', exact: true }).waitFor();
	const split = structuredClone(legacy);
	const splitParams = find(split.root, reference.channel).children.find(
		(node) => node.meta.decl_id === 'parameters'
	);
	splitParams.children = splitParams.children.filter(
		(node) =>
			!['device', 'capture_mode', 'flip'].some(
				(name) => node.meta.decl_id === `parameters/webcam_${name}`
			)
	);
	for (const [name, type, value] of [
		['device', 'str', { Str: saved.device }],
		['width', 'int', { Int: saved.mode.width }],
		['height', 'int', { Int: saved.mode.height }],
		['fps_numerator', 'float', { Float: saved.mode.fps_numerator }],
		['fps_denominator', 'float', { Float: saved.mode.fps_denominator }],
		['format', 'str', { Str: saved.mode.format }]
	]) {
		splitParams.children.push({
			uuid: randomUUID(),
			type,
			meta: { decl_id: `parameters/webcam_${name}`, ...(name === 'device' && { label: 'str' }) },
			data: { value }
		});
	}
	const splitPath = path.join(directory, 'webcam-split.mapgyver');
	await writeFile(splitPath, JSON.stringify(split));
	assert.equal((await post('/api/ui/project-load', { path: splitPath })).path, splitPath);
	assert.deepEqual(await settings(), { ...saved, flip: true });
	assert.equal(
		(await parameterNodes()).find((node) => node.decl_id === 'parameters/webcam_device').meta.label,
		'Camera'
	);

	// Older folder overrides keep their value identity. Auto becomes Device settings.
	const folders = structuredClone(legacy);
	const oldParams = find(folders.root, reference.channel).children.find(
		(node) => node.meta.decl_id === 'parameters'
	);
	const oldControls = [
		['Brightness', 'Manual', 12],
		['Focus', 'Auto', 20]
	].map(([control, mode, value]) => {
		const decl = declarationFor(control);
		const key = decl.split('/').at(-1);
		const index = oldParams.children.findIndex((child) => child.meta.decl_id === decl);
		const formerValue = oldParams.children[index] ?? { uuid: randomUUID(), type: 'int' };
		const record = {
			uuid: randomUUID(),
			type: 'folder',
			meta: { decl_id: decl, enabled: true, can_be_disabled: true },
			children: [
				{
					uuid: randomUUID(),
					type: 'enum',
					meta: { decl_id: `${decl}/${key}_mode` },
					data: { value: { Enum: mode } }
				},
				{
					...formerValue,
					meta: { decl_id: `${decl}/${key}_value` },
					data: { value: { Int: value } }
				}
			]
		};
		if (index < 0) oldParams.children.push(record);
		else oldParams.children[index] = record;
		return { control, mode, value, uuid: formerValue.uuid };
	});
	const foldersPath = path.join(directory, 'webcam-folders.mapgyver');
	await writeFile(foldersPath, JSON.stringify(folders));
	assert.equal((await post('/api/ui/project-load', { path: foldersPath })).path, foldersPath);
	for (const { control, mode, value, uuid } of oldControls) {
		const node = await controlNode(control);
		assert.equal(node.uuid, uuid);
		assert.equal(node.meta.label, controlLabels[control]);
		assert.equal(node.meta.enabled, mode === 'Manual');
		assert.deepEqual(node.data.param.value, { Int: value });
	}

	params.children = params.children.filter(
		(node) => !node.meta.decl_id.startsWith('parameters/webcam_')
	);
	params.children.push({
		uuid: randomUUID(),
		type: 'str',
		meta: { decl_id: 'parameters/webcam_settings' },
		data: {
			value: {
				Str: JSON.stringify({
					...configured,
					flip: undefined,
					controls: { ...configured.controls, Focus: { kind: 'Auto' } }
				})
			}
		}
	});
	const legacyPath = path.join(directory, 'webcam-legacy.mapgyver');
	await writeFile(legacyPath, JSON.stringify(legacy));
	assert.equal((await post('/api/ui/project-load', { path: legacyPath })).path, legacyPath);
	const migratedControls = { ...configured.controls };
	delete migratedControls.Focus;
	assert.deepEqual(await settings(), { ...configured, flip: true, controls: migratedControls });
	assert.equal(
		(await deviceNodes()).filter((node) => node.meta.enabled).length,
		Object.keys(migratedControls).length
	);
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Webcam', settings: unassigned }
	});
	assert.deepEqual(await settings(), unassigned);
	assert((await deviceNodes()).every((node) => !node.meta.enabled));
	assert.deepEqual(pageErrors, []);
	console.log(
		'Webcam defaults, independent overrides, undo/redo, persistence and legacy migration passed.'
	);
} catch (error) {
	console.error(host.log().slice(-4000));
	throw error;
} finally {
	await browser?.close();
	await host.close();
}
