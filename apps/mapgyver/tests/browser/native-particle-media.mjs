// Real WebView2 authoring, the normal native Media Preview, and an independent Screen receiver.
import assert from 'node:assert/strict';
import { execFile as execFileCallback } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';

const execFile = promisify(execFileCallback);
const root = path.resolve(process.argv[2] ?? 'target/mapgyver-native-particle');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
const app = await openNativeEditor({ appDataDirectory: path.join(directory, 'profile') });
const { page } = app;
const executable = path.resolve('target/debug/native_qualification.exe');
const pixels = 'apps/mapgyver/tests/native/particle_media_pixels.py';
const run = async (command, args) =>
	(await execFile(command, args, { timeout: 15000, windowsHide: true })).stdout;
const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}$`) });
let token;
let stage = 'create Particle System by menu';

async function post(route, body) {
	const response = await fetch(app.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function edit(namespace, payload) {
	const ack = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

try {
	token = (await post('session', {})).token;
	await tab('Medias').click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	const row = manager.getByRole('button', { name: 'Particle System', exact: true });
	await row.click();

	stage = 'check the authored default and automatic startup Surface route';
	const [particle] = (await edit('media', { kind: 'InspectManager' })).snapshot.media;
	assert.equal(particle.channels.length, 1);
	const source = particle.channels[0].reference;
	const snapshot = await post('snapshot', { scope: 'wholeGraph' });
	const owner = snapshot.nodes.find(({ uuid }) => uuid === source.media);
	const scene = snapshot.nodes.find(
		({ node_type, node_id }) =>
			node_type === 'mapgyver.particle.scene' && owner.children.includes(node_id)
	);
	assert(scene, 'the media owns the scene');
	const sceneNodes = snapshot.nodes.filter(({ node_id }) => scene.children.includes(node_id));
	assert.equal(
		sceneNodes.filter(({ node_type }) => node_type === 'mapgyver.particle.emitter').length,
		1
	);
	assert.equal(
		sceneNodes.filter(({ node_type }) => node_type === 'mapgyver.particle.camera').length,
		1
	);
	const [screen] = (await edit('screens', { kind: 'InspectManager' })).snapshot.screens;
	assert.deepEqual(
		screen.surfaces[0].definition.source,
		source,
		'the startup Surface routes without wiring'
	);

	stage = 'install normal preview and bind only the Screen output endpoint';
	await tab('Media Preview').click();
	const view = page.locator('[data-panel-id="media-preview"] .native-preview').first();
	await view.waitFor({ timeout: 15000 });
	await page.waitForFunction(
		() => {
			const view = document.querySelector('[data-panel-id="media-preview"] .native-preview');
			return view?.dataset.previewState === 'available' && view.dataset.previewInstalled === 'true';
		},
		null,
		{ timeout: 15000 }
	);
	const sender = `MapGyverParticle-${randomUUID()}`;
	const extent = { width: 640, height: 360 };
	await edit('screens', {
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: { enabled: true, target: { kind: 'Spout', sender, extent } }
	});
	const hardware = JSON.parse(await run(executable, ['--role', 'hardware']));
	const adapter = await observeNativeAdapter(page, hardware);
	await delay(400);

	stage = 'verify motion in independent mapped Screen pixels';
	const samples = [];
	for (let index = 0; index < 3; index++) {
		const target = path.join(directory, `screen-${index}`);
		const receipt = JSON.parse(
			await run(executable, [
				'--role',
				'pixels',
				'--adapter',
				String(adapter.index),
				'--name',
				sender,
				'--directory',
				target
			])
		);
		assert.deepEqual(receipt, { ...extent, retired: true });
		const rgb = JSON.parse(
			await run('python', [pixels, 'screen', path.join(target, 'pixels.png')])
		);
		assert(rgb.particles > 50 && rgb.transparent > 10000, JSON.stringify(rgb));
		samples.push(rgb);
	}
	assert.equal(
		new Set(samples.map(({ hash }) => hash)).size,
		samples.length,
		'particle positions change'
	);

	stage = 'verify moving particle pixels inside the visible native Preview';
	const ready = path.join(directory, 'preview.json');
	await writeFile(
		ready,
		JSON.stringify({
			pid: app.app.pid,
			box: await view.boundingBox(),
			dpr: await page.evaluate(() => devicePixelRatio)
		})
	);
	const preview = JSON.parse(await run('python', [pixels, 'preview', ready]));
	assert(
		preview.every(({ particles }) => particles > 20),
		JSON.stringify(preview)
	);
	assert(new Set(preview.map(({ hash }) => hash)).size > 1, 'preview particle positions change');
	const result = { adapter, autowiredSurface: true, preview, output: samples };
	await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	console.log(JSON.stringify({ directory, ...result }));
} catch (error) {
	await writeFile(
		path.join(directory, 'failure.json'),
		JSON.stringify({ stage, error: String(error), log: app.log() }, null, 2)
	);
	throw error;
} finally {
	await app.close();
}
