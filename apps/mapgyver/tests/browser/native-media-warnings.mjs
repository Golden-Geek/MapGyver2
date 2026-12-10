import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-media-warnings-'));
let missing = true;
let allowSlowPage;
const slowPage = new Promise((resolve) => (allowSlowPage = resolve));
const fixture = createServer((request, response) => {
	if (request.url === '/missing' && missing) {
		return response.writeHead(404, { 'Cache-Control': 'no-store' }).end('Missing fixture');
	}
	if (request.url === '/disconnect') return request.socket.destroy();
	if (request.url === '/redirect') return response.writeHead(302, { Location: '/' }).end();
	const render = () => {
		response.writeHead(200, { 'Content-Type': 'text/html' });
		response.end('<!doctype html><body style="background: lime">Working Web source</body>');
	};
	if (request.url === '/slow') return void slowPage.then(render);
	render();
});
fixture.listen(0, '127.0.0.1');
await once(fixture, 'listening');
const base = `http://127.0.0.1:${fixture.address().port}`;
let native;
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, await response.clone().text());
	return response.json();
}

async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });

try {
	native = await openNativeEditor({
		environment: { MAPGYVER_WEB_PROFILE_ROOT: directory, MAPGYVER_WEB_DIAGNOSTICS: '1' }
	});
	token = (await post('/api/ui/session', {})).token;
	const web = 'Website diagnostics';
	const picture = 'Picture diagnostics';
	const { reference } = await media({ kind: 'CreateMedia', media_kind: 'Web', label: web });
	const { reference: still } = await media({
		kind: 'CreateMedia',
		media_kind: 'Picture',
		label: picture
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const folder = nodes.find(
		(node) => channel.children.includes(node.node_id) && node.decl_id === 'parameters'
	);
	const write = (name, value) =>
		intent({
			kind: 'setParam',
			node: nodes.find(
				(node) => folder.children.includes(node.node_id) && node.decl_id === `parameters/${name}`
			).node_id,
			value,
			behaviour: 'Append'
		});
	const useUrl = (url) => write('web_url', { Str: url });
	const { page } = native;
	const select = async (label) => {
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: label, exact: true })
			.click();
		await page.locator('.gc-dv-tab[data-content-panel-id="media-preview"]').click();
	};
	const view = page.locator('[data-panel-id="media-preview"] .native-preview');
	const alert = (text) =>
		view.getByRole('alert').filter({ hasText: text }).waitFor({ timeout: 20000 });
	const loads = () => (native.log().match(/page loaded with HTTP status 200/g) ?? []).length;
	const streams = () => (native.log().match(/browser texture ready/g) ?? []).length;
	async function renders(action) {
		const previousLoads = loads();
		const previousStreams = streams();
		await action();
		const deadline = Date.now() + 20000;
		while (loads() <= previousLoads || streams() <= previousStreams) {
			assert(Date.now() < deadline, 'Web Media did not finish loading and publish a texture');
			await delay(100);
		}
		await view.locator('.message').waitFor({ state: 'hidden', timeout: 5000 });
	}
	await select(web);
	await alert('Enter a Web URL');
	await renders(async () => {
		await useUrl(`${base}/slow`);
		await view.getByRole('status').filter({ hasText: 'Loading Web page' }).waitFor();
		assert.equal(await view.getByRole('alert').count(), 0);
		allowSlowPage();
	});
	await useUrl(`${base}/missing`);
	await alert('Web page returned HTTP 404');
	missing = false;
	await renders(() => write('web_reload', { Trigger: [] }));
	await useUrl(`${base}/disconnect`);
	await alert('Browser navigation failed');
	await renders(() => useUrl(`${base}/redirect`));
	if (process.env.MAPGYVER_TEST_WEB_URL) {
		await renders(() => useUrl(process.env.MAPGYVER_TEST_WEB_URL));
	}
	await media({
		kind: 'ConfigureChannel',
		reference: still,
		source: {
			kind: 'Picture',
			file: { kind: 'absolute', path: path.join(directory, 'missing.png') }
		}
	});
	await select(picture);
	await alert('Picture file not found');
	await media({ kind: 'RemoveMedia', media: still.media });
	await media({ kind: 'RemoveMedia', media: reference.media });
	console.log('Verified Web warnings, Reload recovery, redirects, and missing Picture warnings');
} catch (error) {
	console.error(error);
	console.error(native?.log());
	console.error(
		await native?.page.locator('[data-panel-id="media-preview"] .message').allTextContents()
	);
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		allowSlowPage();
		await new Promise((resolve) => fixture.close(resolve));
		assert.equal(path.dirname(directory), path.resolve(tmpdir()));
		await rm(directory, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 });
	}
}
