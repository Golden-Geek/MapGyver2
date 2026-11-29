import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, mkdtemp, stat } from 'node:fs/promises';
import { createServer } from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const root = path.resolve('target/mapgyver-headless-web');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
const expectUnavailable = process.argv.includes('--expect-unavailable');
const profiles = path.join(directory, 'profiles');
const delivered = [];
const pointer = [];
let loads = 0;
const site = createServer((request, response) => {
	if (request.url?.startsWith('/pointer/')) {
		pointer.push(request.url);
		return response.writeHead(204).end();
	}
	if (request.url?.startsWith('/click/')) {
		delivered.push(request.url);
		return response.writeHead(204).end();
	}
	if (request.url !== '/') return response.writeHead(404).end();
	const load = ++loads;
	response.writeHead(200, {
		'Content-Type': 'text/html; charset=utf-8',
		'Cache-Control': 'no-store'
	}).end(`<!doctype html><script>
			for (const type of ['mousedown','mouseup','click']) {
				addEventListener(type, event => {
					void fetch('/pointer/${load}/' + type + '/' + event.clientX + '/' + event.clientY, { method: 'POST' });
				});
			}
			addEventListener('click', event => {
				if (event.clientX === Math.floor(innerWidth / 2) && event.clientY === Math.floor(innerHeight / 2))
					void fetch('/click/${load}/' + innerWidth + '/' + innerHeight, { method: 'POST' });
			});
		</script>`);
});
site.listen(0, '127.0.0.1');
await once(site, 'listening');
let host;
let token;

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
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const status = () =>
	intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'web-runtime-status',
		payload: null
	});

async function waitForDelivery(count) {
	const deadline = Date.now() + 15000;
	while (delivered.length < count) {
		assert(
			Date.now() < deadline,
			`Missing Web click ${count}: ${JSON.stringify({ delivered, pointer })}`
		);
		await delay(50);
	}
}

try {
	host = await openInitialScreenHeadless(directory, {
		environment: {
			MAPGYVER_WEB_PROFILE_ROOT: profiles,
			MAPGYVER_WEB_DIAGNOSTICS: '1'
		}
	});
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Headless Web'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 411, height: 227 } }
	});
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Web', input: { kind: 'Url', url: `http://127.0.0.1:${site.address().port}/` } }
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const parameters = channel.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	const write = (name, value) => {
		const node = parameters.children
			.map((id) => byId.get(id))
			.find((node) => node.decl_id === `parameters/${name}`);
		return intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	};
	await delay(350);
	assert.equal(loads, 0, 'Authoring an unused source should not open a page');
	assert(!host.log().includes('browser helper ready'));
	assert.equal((await status()).kind, 'Idle');
	await write('web_mouse_position', { Vec2: [0.5, 0.5] });
	await write('web_click', { Trigger: [] });
	if (expectUnavailable) {
		const deadline = Date.now() + 10000;
		let state;
		do {
			state = await status();
			if (state.kind === 'Unavailable') break;
			assert.equal(state.kind, 'Idle');
			assert(Date.now() < deadline, 'Linux Web demand did not report its GPU capability');
			await delay(50);
		} while (true);
		assert.match(state.message, /Vulkan adapter with DRM DMA-BUF import/);
		assert.equal(loads, 0);
		await assert.rejects(stat(profiles), { code: 'ENOENT' });
	} else {
		await waitForDelivery(1);
		await write('web_reload', { Trigger: [] });
		await write('web_click', { Trigger: [] });
		await waitForDelivery(2);
		assert.deepEqual(delivered, ['/click/1/411/227', '/click/2/411/227']);
	}
	assert(!host.log().includes('browser texture ready'), 'Headless input should not publish frames');
} catch (error) {
	console.error(host?.log());
	throw error;
} finally {
	try {
		await host?.close();
	} finally {
		await new Promise((resolve) => site.close(resolve));
	}
}
