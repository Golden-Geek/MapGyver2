// Real OMT peers on both sides of MapGyver's normal Windows workbench.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { CHANNELS } from './channels-inspector.mjs';
import { openNativeEditor } from './native-editor.mjs';

const binary = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const runtime = path.resolve(
	process.env.MAPGYVER_OMT_RUNTIME_DIR ?? path.join(path.dirname(binary), 'omt')
);
const id = randomUUID().slice(0, 8);
const inputName = 'OMT input ' + id;
const screenName = 'OMT Screen ' + id;
const outputName = 'MapGyver - ' + screenName;
const extent = { width: 128, height: 72 };
const project = path.join(await mkdtemp(path.join(tmpdir(), 'mapgyver-omt-')), 'OMT.mapgyver');
const peers = [];
let native, token;
const pageErrors = [];

function peer(role, name) {
	const proc = spawn(
		'python',
		['-B', path.resolve('apps/mapgyver/tests/native/omt_peer.py'), role, runtime, name],
		{ windowsHide: true }
	);
	peers.push(proc);
	let errors = '';
	proc.stderr.setEncoding('utf8').on('data', (data) => (errors += data));
	const lines = createInterface({ input: proc.stdout });
	return new Promise((resolve, reject) => {
		const timer = setTimeout(() => reject(new Error(role + ': timed out. ' + errors)), 22000);
		proc.once('error', (error) => {
			clearTimeout(timer);
			reject(error);
		});
		proc.once('close', (code) => {
			clearTimeout(timer);
			reject(new Error(role + ': exited ' + code + ' ' + errors));
		});
		lines.once('line', (line) => {
			clearTimeout(timer);
			try {
				resolve(JSON.parse(line));
			} catch (error) {
				reject(error);
			}
		});
	});
}

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: 'Bearer ' + token } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function edit(namespace, payload) {
	const reply = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.' + namespace,
		operation: 'edit',
		payload
	});
	assert(reply.success, JSON.stringify(reply));
	return reply.result.value;
}

async function wait(read, matches) {
	const deadline = Date.now() + 12000;
	for (;;) {
		const value = await read();
		if (matches(value)) return value;
		assert(Date.now() < deadline, JSON.stringify(value));
		await delay(80);
	}
}

function checkReceive(frame) {
	assert.deepEqual([frame.width, frame.height, frame.rate], [128, 72, [24, 1]]);
	assert(frame.address.endsWith(' (' + outputName + ')'), JSON.stringify(frame));
}

try {
	const { address } = await peer('send', inputName);
	native = await openNativeEditor();
	const page = native.page;
	page.on('pageerror', (error) => pageErrors.push(String(error)));
	token = (await post('/api/ui/session', {})).token;
	const tab = (name) =>
		page.getByRole('tab').filter({ hasText: new RegExp('^' + name + '(?::|$)') });
	await tab('Medias').click();
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	await medias
		.locator('.manager-list-header')
		.getByRole('button', { name: 'Add child item' })
		.click();
	await page.getByRole('menuitem', { name: 'Inputs', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'OMT', exact: true }).click();
	const media = await wait(
		async () =>
			(await edit('media', { kind: 'InspectManager' })).snapshot.media.find(
				(item) => item.media_kind === 'Omt'
			),
		Boolean
	);
	const { reference } = media.channels[0];
	await medias.getByRole('button', { name: media.label, exact: true }).click();
	const picker = page
		.locator(CHANNELS + ' .parameter-inspector')
		.filter({ has: page.getByText('Sender', { exact: true }) })
		.locator('select.dropdown-editor');
	await picker.locator('option').filter({ hasText: address }).waitFor({ state: 'attached' });
	await picker.selectOption(address);
	await wait(
		async () =>
			(await edit('media', { kind: 'InspectChannel', reference })).snapshot.definition.source,
		(source) => source.kind === 'Omt' && source.sender === address
	);

	const { screen, surface } = await edit('screens', { kind: 'CreateScreen', label: screenName });
	const { snapshot } = await edit('screens', { kind: 'InspectSurface', reference: surface });
	await edit('screens', {
		kind: 'ConfigureSurface',
		reference: surface,
		definition: { ...snapshot.definition, source: reference }
	});
	await edit('screens', {
		kind: 'ConfigureScreen',
		screen,
		definition: {
			target: { kind: 'AutomaticSpout', extent },
			enabled: true,
			frame_rate: { kind: 'Explicit', fps: 24 }
		}
	});
	const resolution = page.locator(CHANNELS + ' .node-header').getByTitle('Source resolution');
	await resolution.waitFor();
	assert.equal(await resolution.textContent(), '96 × 64');

	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: screenName, exact: true })
		.click();
	const target = page
		.locator('.parameter-inspector')
		.filter({ has: page.getByText('Target', { exact: true }) })
		.locator('select.dropdown-editor');
	await target.selectOption('OMT');
	await wait(
		async () => (await edit('screens', { kind: 'InspectScreen', screen })).definition.target,
		(value) => value?.kind === 'Omt'
	);
	const initial = await peer('receive', outputName);
	checkReceive(initial);
	const screenStatus = () =>
		page.evaluate(async (id) => {
			const payload = await window.__TAURI_INTERNALS__.invoke('native_presentation_control', {
				request: JSON.stringify({ kind: 'mapgyverRuntimeStatus' })
			});
			return JSON.parse(payload).screens.find((screen) => screen.screen === id) ?? null;
		}, screen);
	await wait(screenStatus, (status) => status && !status.error);

	assert.equal((await post('/api/ui/project-save', { path: project })).ok, true);
	await edit('screens', { kind: 'RemoveScreen', screen });
	await wait(screenStatus, (status) => status === null);
	assert.equal(path.resolve((await post('/api/ui/project-load', { path: project })).path), project);
	const restored = await peer('receive', outputName);
	checkReceive(restored);
	assert.deepEqual(pageErrors, []);
	console.log(JSON.stringify({ result: 'pass', initial, restored }));
} catch (error) {
	console.error(native?.log());
	throw error;
} finally {
	for (const proc of peers) if (proc.exitCode === null) proc.kill();
	await native?.close();
}
