import assert from 'node:assert/strict';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const output = path.resolve('target/mapgyver-native-web-texture');
await mkdir(output, { recursive: true });
const directory = await mkdtemp(path.join(output, 'run-'));
const project = path.join(directory, 'Web Texture.mapgyver');
const native = await openNativeEditor({
	environment: {
		MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'profiles'),
		MAPGYVER_WEB_DIAGNOSTICS: '1'
	}
});
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function media(payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

async function observe(observer, phase, color) {
	const deadline = Date.now() + 20_000;
	for (let attempt = 1; ; attempt++) {
		try {
			await observer.observePixels(`${phase}-${attempt}`, color);
			return;
		} catch (error) {
			if (error.code !== 'ERR_ASSERTION' || Date.now() >= deadline) throw error;
		}
		await delay(200);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference: solid } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Texture source'
	});
	const { reference: web } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Texture receiver'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: web.media,
		size: { kind: 'Fixed', extent: { width: 96, height: 64 } }
	});
	const color = (rgba) =>
		media({ kind: 'ConfigureChannel', reference: solid, source: { kind: 'SolidColor', rgba } });
	const input = {
		kind: 'LocalHtml',
		file: {
			kind: 'absolute',
			path: fileURLToPath(new URL('../fixtures/web/texture.html', import.meta.url))
		}
	};
	const texture = (reference) =>
		media({
			kind: 'ConfigureChannel',
			reference: web,
			source: { kind: 'Web', input, texture: reference }
		});
	const observer = await createPreviewOutputObserver(post, directory, native.page);
	await color([1, 0, 0, 1]);
	await texture(solid.channel);
	await native.page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await native.page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Texture receiver', exact: true })
		.click();
	await native.page
		.locator(`.inspector[data-inspected-uuid="${web.media}"]`)
		.getByText('Texture Input', { exact: true })
		.waitFor();
	await observer.demand(web);
	await observe(observer, 'bound-red', [255, 0, 0, 255]);
	await color([0, 0, 1, 1]);
	await observe(observer, 'live-blue', [0, 0, 255, 255]);
	assert.equal((await post('/api/ui/project-save', { path: project })).ok, true);
	assert.equal((await post('/api/ui/project-new', {})).ok, true);
	assert.equal(path.resolve((await post('/api/ui/project-load', { path: project })).path), project);
	await observe(observer, 'reopened-blue', [0, 0, 255, 255]);
	await texture(web.channel);
	await observe(observer, 'self-route-cleared', [255, 0, 255, 255]);
	await texture(solid.channel);
	await observe(observer, 'rebound-blue', [0, 0, 255, 255]);
	const { media: mirror } = await media({
		kind: 'CreateReference',
		target: web.media,
		label: 'Feedback route'
	});
	await texture(mirror);
	await observe(observer, 'derived-feedback-cleared', [255, 0, 255, 255]);
	await texture(solid.channel);
	await observe(observer, 'rebound-after-feedback', [0, 0, 255, 255]);
	await texture(null);
	await observe(observer, 'removed-route-cleared', [255, 0, 255, 255]);
	await observer.finish();
	await writeFile(
		path.join(directory, 'observations.json'),
		JSON.stringify(
			{
				adapter: observer.adapter,
				observations: observer.observations
			},
			null,
			2
		)
	);
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
