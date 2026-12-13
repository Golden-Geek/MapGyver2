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
import { particleLifecycle, verifyParticleTraces } from './native-particle-lifecycle.mjs';
import { verifyParticleScene } from './native-particle-scene.mjs';
import { verifyParticleBehaviors } from './native-particle-behavior.mjs';
import { verifyParticlePatterns } from './native-particle-patterns.mjs';

const execFile = promisify(execFileCallback);
const lifecycle = process.argv.includes('--lifecycle');
const composition = process.argv.includes('--scene');
const editor = process.argv.includes('--editor');
const editorChecks = editor ? await import('./native-particle-editor.mjs') : null;
const behavior = process.argv.includes('--behavior');
const patterns = process.argv.includes('--patterns');
const visiblePreview =
	(!lifecycle && !composition && !editor && !behavior && !patterns) ||
	process.argv.includes('--visible-preview');
const root = path.resolve(
	process.argv.slice(2).find((arg) => !arg.startsWith('--')) ?? 'target/mapgyver-native-particle'
);
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
const traces = path.join(directory, 'traces');
const app = await openNativeEditor({
	appDataDirectory: path.join(directory, 'profile'),
	environment: lifecycle || editor ? { MAPGYVER_NATIVE_DIAGNOSTICS: traces } : undefined
});
const { page } = app;
const executable = path.resolve(
	process.env.MAPGYVER_NATIVE_QUALIFICATION_BINARY ?? 'target/debug/native_qualification.exe'
);
const pixels = 'apps/mapgyver/tests/native/particle_media_pixels.py';
const run = async (command, args) =>
	(await execFile(command, args, { timeout: 15000, windowsHide: true })).stdout;
const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}$`) });
let token;
let stage = 'create Particle System by menu';
let result;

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
	await page.getByRole('menuitem', { name: 'Simulation', exact: true }).hover();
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

	const captureScreen = async (label) => {
		const target = path.join(directory, label);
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
		return JSON.parse(await run('python', [pixels, 'screen', path.join(target, 'pixels.png')]));
	};
	stage = 'verify motion in independent mapped Screen pixels';
	const samples = [];
	for (let index = 0; index < 3; index++) {
		const rgb = await captureScreen(`screen-${index}`);
		assert(rgb.particles > 50 && rgb.transparent === 0, JSON.stringify(rgb));
		samples.push(rgb);
	}
	assert.equal(
		new Set(samples.map(({ hash }) => hash)).size,
		samples.length,
		'particle positions change'
	);

	stage = 'verify moving particle pixels inside the visible native Preview';
	const capturePreview = async (label, element = view) => {
		const folder = path.join(directory, label);
		await mkdir(folder, { recursive: true });
		const ready = path.join(folder, 'preview.json');
		await writeFile(
			ready,
			JSON.stringify({
				pid: app.app.pid,
				box: await element.boundingBox(),
				dpr: await page.evaluate(() => devicePixelRatio)
			})
		);
		return JSON.parse(await run('python', [pixels, 'preview', ready]));
	};
	const preview = visiblePreview ? await capturePreview('original-preview') : null;
	if (preview) {
		assert(
			preview.every(({ particles }) => particles > 20),
			JSON.stringify(preview)
		);
		assert(new Set(preview.map(({ hash }) => hash)).size > 1, 'preview particle positions change');
	}
	result = { adapter, autowiredSurface: true, preview, output: samples };
	if (patterns) {
		result.patterns = await verifyParticlePatterns({
			page,
			manager,
			post,
			scene,
			captureScreen,
			setStage: (value) => (stage = value)
		});
	}
	if (behavior) {
		result.behavior = await verifyParticleBehaviors({
			page,
			manager,
			post,
			scene,
			captureScreen,
			directory,
			setStage: (value) => (stage = value)
		});
	}
	if (editor) {
		result.editor = await editorChecks.verifyParticleEditor({
			page,
			manager,
			post,
			scene,
			captureScreen,
			directory,
			captureEditor: process.argv.includes('--visible-editor') ? capturePreview : null,
			setStage: (value) => (stage = value)
		});
	}
	if (composition) {
		result.scene = await verifyParticleScene({
			post,
			edit,
			owner,
			scene,
			captureScreen,
			directory,
			setStage: (value) => (stage = value)
		});
	}
	if (lifecycle) {
		result.lifecycle = await particleLifecycle({
			post,
			edit,
			owner,
			scene,
			traces,
			captureScreen,
			capturePreview: visiblePreview ? capturePreview : null,
			setStage: (value) => (stage = value),
			async showPreview(copy) {
				await tab('Medias').click();
				await page.keyboard.press('Escape');
				await manager.getByRole('button', { name: copy.label, exact: true }).click();
				await tab('Media Preview').click();
				await page.waitForFunction(
					(id) => {
						const panel = document.querySelector('[data-panel-id="media-preview"]');
						return (
							panel?.getAttribute('data-preview-media') === id &&
							panel.querySelector('.native-preview')?.dataset.previewInstalled === 'true'
						);
					},
					copy.id,
					{ timeout: 15000 }
				);
			}
		});
	}
} catch (error) {
	if (editor || behavior)
		await page.screenshot({ path: path.join(directory, 'failed-editor-dom.png') }).catch(() => {});
	await writeFile(
		path.join(directory, 'failure.json'),
		JSON.stringify({ stage, error: String(error), log: app.log() }, null, 2)
	);
	throw error;
} finally {
	await app.close();
}

if (editor) {
	try {
		result.editor.traces = await editorChecks.verifyParticleEditorTraces(traces);
	} catch (error) {
		await writeFile(
			path.join(directory, 'failure.json'),
			JSON.stringify({ stage: 'verify editor fan-out traces', error: String(error) }, null, 2)
		);
		throw error;
	}
}

if (lifecycle) {
	try {
		result.traces = await verifyParticleTraces(traces);
	} catch (error) {
		await writeFile(
			path.join(directory, 'failure.json'),
			JSON.stringify({ stage: 'verify lifecycle traces', error: String(error) }, null, 2)
		);
		throw error;
	}
}
await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
console.log(JSON.stringify({ directory, ...result }));
