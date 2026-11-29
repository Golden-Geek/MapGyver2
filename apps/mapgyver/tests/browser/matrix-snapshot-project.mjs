import assert from 'node:assert/strict';
import { mkdir, mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const [project, label = 'Matrix'] = process.argv.slice(2);
assert(project, 'Provide the path to a populated .mapgyver project');
const root = path.resolve('target/matrix-snapshot-project');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
const native = await openNativeEditor({
	environment: {
		MAPGYVER_WEB_DIAGNOSTICS: '1',
		MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'profiles')
	}
});
const { page, base } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
try {
	const post = async (route, payload, token) => {
		const response = await fetch(`${base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token ? { authorization: `Bearer ${token}` } : {})
			},
			body: JSON.stringify(payload),
			signal: AbortSignal.timeout(10000)
		});
		const result = await response.json();
		assert(response.ok, JSON.stringify(result));
		return result;
	};
	const { token } = await post('session', {});
	await post('project-load', { path: path.resolve(project) }, token);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
	await tab('Medias').click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: label, exact: true })
		.click();
	const gallery = page.locator('[data-panel-id="matrix"] .cell-previews');
	const pulls = new Set();
	const available = new Set();
	let requestCount = 0;
	page.on('request', (request) => {
		if (!request.url().endsWith('/api/ui/browser-preview')) return;
		const source = request.postDataJSON().source;
		if (!source.startsWith('matrix-thumbnail:')) return;
		pulls.add(source);
		requestCount++;
	});
	page.on('response', (response) => {
		if (response.url().endsWith('/api/ui/browser-preview') && response.status() === 200)
			available.add(response.request().postDataJSON().source);
	});
	await tab('Matrix').click();
	const deadline = Date.now() + 45000;
	let images = [];
	let sources = 0;
	while (Date.now() < deadline) {
		sources = Number(await gallery.getAttribute('data-matrix-preview-source-count'));
		images = await gallery
			.locator('img')
			.evaluateAll((elements) =>
				elements.filter((image) => image.naturalWidth > 0).map((image) => image.src)
			);
		if (sources > 0 && new Set(images).size === sources) break;
		await delay(100);
	}
	assert(sources > 0, 'expected populated Cells in the viewport');
	assert.equal(
		new Set(images).size,
		sources,
		`every visible source yielded a decoded thumbnail\nPending: ${[...pulls].filter((source) => !available.has(source)).join(', ')}\n${native.log()}`
	);
	assert.equal(pulls.size, sources);
	const captured = requestCount;
	await delay(800);
	assert.equal(requestCount, captured, 'requests stop after the thumbnails are available');
	const status = await page.evaluate(async () =>
		JSON.parse(
			await window.__TAURI_INTERNALS__.invoke('native_presentation_control', {
				request: JSON.stringify({ kind: 'mapgyverRuntimeStatus' })
			})
		)
	);
	assert.equal(status.error, null);
	assert.deepEqual(errors, []);
	console.log(
		JSON.stringify({ sources, thumbnails: images.length, captured, status: status.state })
	);
} finally {
	await native.close();
}
