import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, mkdtemp } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const root = path.resolve('target/mapgyver-native-web');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'run-'));
let pageRequests = 0;
let clicks = 0;
const pointer = [];
const keys = [];
const fixture = createServer((request, response) => {
	if (request.url?.startsWith('/key/')) {
		keys.push(request.url);
		return response.writeHead(204).end();
	}
	if (request.url?.startsWith('/pointer/')) {
		pointer.push(request.url);
		return response.writeHead(204).end();
	}
	if (request.url === '/clicked') {
		clicks++;
		return response.writeHead(204).end();
	}
	if (request.url !== '/') return response.writeHead(404).end();
	pageRequests++;
	response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' })
		.end(`<!doctype html><style>
			html, body { height: 100%; margin: 0; overflow: hidden; }
			input { position: absolute; top: 60%; left: 60%; width: 39%; height: 39%;
				box-sizing: border-box; opacity: 0; }
		</style><input aria-label="Test entry"><script>
			const entry = document.querySelector('input');
			const color = value => document.documentElement.style.background = value;
			const paint = () => document.documentElement.style.background =
				innerWidth === 360 && innerHeight === 240 ? 'red' : 'blue';
			window.addEventListener('resize', paint);
			for (const type of ['mousedown','mouseup','click']) {
				addEventListener(type, event => {
					void fetch('/pointer/' + type + '/' + event.clientX + '/' + event.clientY + '/' + innerWidth + '/' + innerHeight, { method: 'POST' });
				});
			}
			window.addEventListener('click', event => {
				if (Math.abs(event.clientX - innerWidth * 0.75) <= 4 &&
					Math.abs(event.clientY - innerHeight * 0.75) <= 4) {
					color('lime');
					void fetch('/clicked', { method: 'POST' });
				}
			});
			window.addEventListener('dblclick', () => color('magenta'));
			window.addEventListener('wheel', () => color('cyan'));
			window.addEventListener('mousemove', event => {
				if (event.buttons === 1 && event.clientX < innerWidth / 2) color('white');
			});
			window.addEventListener('keydown', event => {
				if (event.ctrlKey && event.key === 'Enter' && event.code === 'NumpadEnter' && entry.value === 'café') {
					color('yellow');
					event.preventDefault();
				}
			});
			for (const type of ['keydown', 'keyup']) {
				addEventListener(type, ({ code }) => {
					if (code === 'ShiftRight') void fetch('/key/' + type + '/' + code, { method: 'POST' });
				});
			}
			paint();
		</script>`);
});
fixture.listen(0, '127.0.0.1');
await once(fixture, 'listening');
let native;
let token;
let browser;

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

async function waitForFixture(predicate, message) {
	const deadline = Date.now() + 15000;
	while (!predicate()) {
		assert(Date.now() < deadline, message);
		await delay(50);
	}
}

async function openInteractionPanel(page) {
	const tab = (name) => page.getByRole('tab').filter({ hasText: name });
	await tab(/^Medias$/).click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Live website', exact: true })
		.click();
	const group = tab(/^Screen Warping/).locator(
		'xpath=ancestor::*[contains(@class,"dv-groupview")][1]'
	);
	await group.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Media Editors', exact: true }).hover();
	await page
		.getByRole('menuitem')
		.filter({ has: page.getByText('Web Interaction', { exact: true }) })
		.click();
	const surface = page.getByRole('textbox', { name: 'Interact with webpage', exact: true });
	await surface.waitFor();
	return { surface, tab: tab(/^Web Interaction$/) };
}

try {
	native = await openNativeEditor({
		environment: {
			MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'profiles'),
			MAPGYVER_WEB_DIAGNOSTICS: '1'
		}
	});
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Live website'
	});
	const resize = (width, height) =>
		media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent: { width, height } }
		});
	await resize(360, 240);
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: {
			kind: 'Web',
			input: { kind: 'Url', url: `http://127.0.0.1:${fixture.address().port}/` }
		}
	});

	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const parameters = channel.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	const parameter = (decl) =>
		parameters.children
			.map((id) => byId.get(id))
			.find((node) => node.decl_id === `parameters/${decl}`);
	const write = (name, value) =>
		intent({ kind: 'setParam', node: parameter(name).node_id, value, behaviour: 'Append' });
	await delay(350);
	assert.equal(pageRequests, 0, 'An unused Web source should not open a browser page');
	assert(!native.log().includes('browser helper ready'));
	await write('web_mouse_position', { Vec2: [0.75, 0.75] });
	await write('web_click', { Trigger: [] });
	await waitForFixture(() => clicks === 1, 'The first Golden Click did not reach the hidden page');
	assert.equal(pageRequests, 1);
	assert(
		!native.log().includes('browser texture ready'),
		'Hidden page input should not publish frames'
	);

	const observer = await createPreviewOutputObserver(post, directory, native.page);
	const routed = await observer.demand(reference);
	await waitForFixture(
		() => native.log().includes('browser texture ready'),
		'The hidden page did not publish frames when a Screen requested it'
	);
	await delay(500);
	await observer.observePixels('web-input-first-screen-pixels', [0, 255, 0, 255]);
	assert.equal(pageRequests, 1, 'The Screen should reuse the page opened by input');

	await write('web_reload', { Trigger: [] });
	await waitForFixture(() => pageRequests === 2, 'The Web Reload did not reach the page');
	await delay(900);
	await observer.observePixels('web-original-resolution', [255, 0, 0, 255]);
	await write('web_click', { Trigger: [] });
	await delay(500);
	await observer.observePixels('web-parameter-click', [0, 255, 0, 255]);
	await resize(720, 480);
	await delay(900);
	await observer.observePixels('web-custom-resolution', [0, 0, 255, 255]);

	const { page } = native;
	const { surface, tab } = await openInteractionPanel(page);
	const { x, y, width, height } = await surface.boundingBox();
	const right = x + width * 0.75;
	const left = x + width * 0.25;
	const lower = y + height * 0.75;
	await page.mouse.move(right, lower);
	await page.mouse.down();
	await page.mouse.move(left, lower, { steps: 6 });
	await page.mouse.up();
	await delay(500);
	await observer.observePixels('web-panel-drag', [255, 255, 255, 255]);
	await page.mouse.move(right, lower);
	await page.mouse.wheel(0, 120);
	await delay(500);
	await observer.observePixels('web-panel-wheel', [0, 255, 255, 255]);
	await page.mouse.dblclick(right, lower);
	await delay(500);
	await observer.observePixels('web-panel-double-click', [255, 0, 255, 255]);
	await page.keyboard.insertText('café');
	await page.keyboard.press('Control+NumpadEnter');
	await delay(500);
	await observer.observePixels('web-panel-keyboard', [255, 255, 0, 255]);
	await tab.getByRole('button', { name: 'Close panel', exact: true }).click();
	await surface.waitFor({ state: 'detached' });
	await observer.observePixels('web-panel-closed', [255, 255, 0, 255]);

	const { chromium } = createRequire(import.meta.url)('playwright-core');
	browser = await chromium.launch({ headless: true });
	const remote = await browser.newPage({ deviceScaleFactor: 2 });
	await remote.goto(native.base);
	const interaction = await openInteractionPanel(remote);
	await remote
		.locator('section[aria-label="Web Interaction"] canvas[data-preview-state="available"]')
		.waitFor();
	assert.equal(await remote.evaluate(() => devicePixelRatio), 2);
	const fit = await interaction.surface.boundingBox();
	await remote.mouse.click(fit.x + fit.width * 0.75, fit.y + fit.height * 0.75);
	await delay(500);
	await observer.observePixels('web-browser-panel-high-dpi-click', [0, 255, 0, 255]);
	await remote.keyboard.press('Control+NumpadEnter');
	await delay(500);
	await observer.observePixels('web-browser-panel-keyboard', [255, 255, 0, 255]);
	await remote.keyboard.down('ShiftRight');
	await waitForFixture(
		() => keys.includes('/key/keydown/ShiftRight'),
		'Right Shift did not reach the page'
	);
	await interaction.tab.getByRole('button', { name: 'Close panel', exact: true }).click();
	await waitForFixture(
		() => keys.includes('/key/keyup/ShiftRight'),
		'Closing the panel did not release Right Shift'
	);
	await remote.keyboard.up('ShiftRight');
	await browser.close();
	browser = undefined;
	await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.screens',
		operation: 'edit',
		payload: {
			kind: 'ConfigureSurface',
			reference: routed.surface,
			definition: {
				source: null,
				crop: { x: 0, y: 0, width: 1, height: 1 },
				quad: {
					corners: [
						{ x: 0, y: 0 },
						{ x: 1, y: 0 },
						{ x: 1, y: 1 },
						{ x: 0, y: 1 }
					]
				},
				opacity: 1,
				enabled: true,
				calibration: 'Off'
			}
		}
	});
	await waitForFixture(
		() => native.log().includes('[mapgyver-browser-preview] renderer retired'),
		'The last browser preview consumer did not retire'
	);
	const previousClicks = clicks;
	const previousRequests = pageRequests;
	const publishedStreams = () => native.log().match(/browser texture ready/g)?.length ?? 0;
	const previousStreams = publishedStreams();
	await write('web_click', { Trigger: [] });
	await waitForFixture(
		() => clicks === previousClicks + 1,
		'The page lost input after removing visual demand'
	);
	assert.equal(publishedStreams(), previousStreams, 'Hidden interaction should keep frames paused');
	await observer.demand(reference, routed);
	await waitForFixture(
		() => publishedStreams() > previousStreams,
		'Returning Screen demand should publish a new stream'
	);
	await delay(500);
	await observer.observePixels('web-resumed-screen-after-hidden-input', [0, 255, 0, 255]);
	assert.equal(
		pageRequests,
		previousRequests,
		'Returning visual demand should preserve the same browser page'
	);
	await observer.finish();
} catch (error) {
	console.error(native?.log());
	console.error({ pageRequests, clicks, pointer, keys });
	throw error;
} finally {
	try {
		try {
			await browser?.close();
		} finally {
			await native?.close();
		}
	} finally {
		await new Promise((resolve) => fixture.close(resolve));
	}
}
