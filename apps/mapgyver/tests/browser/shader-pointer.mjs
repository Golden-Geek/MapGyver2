// Use --local-ui after npm run build:mapgyver to test the current UI against an existing host.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const work = path.resolve('.work');
await mkdir(work, { recursive: true });
const directory = await mkdtemp(path.join(work, 'shader-pointer-'));
const localUi = process.argv.includes('--local-ui');
const hostname = 'mapgyver.test';
let host, browser, page, frontend;
const errors = [];
let token;
const post = (route, body) =>
	fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});

async function json(route, body) {
	const response = await post(route, body);
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function intent(body) {
	const ack = await json('intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const edit = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const graph = () => json('snapshot', { scope: 'wholeGraph' });
const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });

async function wait(read, accepts, description) {
	const deadline = performance.now() + 8000;
	while (true) {
		const value = await read();
		if (accepts(value)) return value;
		assert(performance.now() < deadline, `${description}: ${JSON.stringify(value)}`);
		await delay(40);
	}
}

async function pixel(reference) {
	const response = await post('browser-preview', {
		source: JSON.stringify({ kind: 'Channel', reference }),
		quality: 'high',
		refresh: true
	});
	if (response.status === 204) return null;
	if (!response.ok) assert.fail(await response.text());
	const jpeg = Buffer.from(await response.arrayBuffer()).toString('base64');
	return page.evaluate(async (data) => {
		const image = await createImageBitmap(
			new Blob([Uint8Array.fromBase64(data)], { type: 'image/jpeg' })
		);
		const canvas = new OffscreenCanvas(1, 1);
		const context = canvas.getContext('2d');
		context.drawImage(image, 0, 0, 1, 1);
		image.close();
		return Array.from(context.getImageData(0, 0, 1, 1).data).slice(0, 3);
	}, jpeg);
}

try {
	let frontendUrl;
	let frontendPort;
	if (localUi) {
		const socket = createServer().listen(0, '127.0.0.1');
		await once(socket, 'listening');
		frontendPort = socket.address().port;
		await new Promise((resolve) => socket.close(resolve));
		frontendUrl = `http://${hostname}:${frontendPort}`;
	}
	host = await openInitialScreenHeadless(directory, {
		frontend: !localUi,
		browserHostname: hostname,
		executable: process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe',
		environment: {
			MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1',
			...(frontendUrl ? { GC_UI_FRONTEND_URL: frontendUrl } : {})
		}
	});
	if (frontendUrl) {
		const { preview } = await import('vite');
		frontend = await preview({
			configFile: false,
			root: path.resolve('apps/mapgyver/ui'),
			build: { outDir: 'build' },
			preview: {
				host: '127.0.0.1',
				port: frontendPort,
				strictPort: true,
				allowedHosts: [hostname],
				proxy: {
					'/.well-known/golden-ui': { target: host.base, changeOrigin: true },
					'/api/ui': { target: host.base, changeOrigin: true, ws: true }
				}
			}
		});
	}
	browser = await chromium.launch({
		args: ['--no-proxy-server', `--host-resolver-rules=MAP ${hostname} 127.0.0.1`]
	});
	page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	page.setDefaultTimeout(15000);
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(frontendUrl ?? host.browserBase);
	token = (await json('session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Pointer Test'
	});
	const position = {
		NAME: 'pointerPosition',
		TYPE: 'point2D',
		LABEL: 'Interaction/Pointer Position',
		DEFAULT: [0.5, 0.5],
		MIN: [0, 0],
		MAX: [1, 1]
	};
	const buttons = {
		NAME: 'pointerState',
		TYPE: 'long',
		LABEL: 'Interaction/Pointer State',
		DEFAULT: 0,
		MIN: 0,
		MAX: 7
	};
	const origin = { ...position, NAME: 'pointerOrigin', LABEL: 'Interaction/Click Origin' };
	const configure = (inputs, output) =>
		edit({
			kind: 'ConfigureChannel',
			reference,
			source: {
				kind: 'Shader',
				format: 'ISF',
				input: {
					kind: 'Embedded',
					code: `/*${JSON.stringify({ ISFVSN: '2', INPUTS: inputs })}*/
void main() { gl_FragColor = ${output}; }`
				}
			}
		});
	await configure(
		[position, origin, buttons],
		'vec4(pointerPosition, float(pointerState & 7) / 7.0, 1.0)'
	);
	if ((await tab('Medias').getAttribute('aria-selected')) !== 'true') await tab('Medias').click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Pointer Test', exact: true })
		.click();
	await tab('Shader Editor').click();
	const panel = page.locator('[data-panel-id="shader-editor"]');
	const canvas = panel.getByRole('button', { name: 'Steer shader' });
	const smoothingBar = panel.getByRole('group', { name: 'Pointer Smoothing' });
	const smoothingField = smoothingBar.getByRole('spinbutton');
	await canvas.waitFor();
	await smoothingField.waitFor();
	assert.equal(await smoothingField.inputValue(), '0');
	const bounds = await canvas.boundingBox();
	assert(bounds);
	const { x, y, width, height } = bounds;
	const inside = (u, v) => page.mouse.move(x + width * u, y + height * (1 - v));
	const outside = x > 12 ? x - 10 : x + width + 10;
	const edge = outside < x ? 0 : 1;
	const values = async () => {
		const { nodes, history } = await graph();
		const value = (name) =>
			nodes.find(({ decl_id }) => decl_id === `parameters/shader_uniforms/${name}`)?.data.param
				.value;
		return {
			point: value('pointerPosition')?.Vec2,
			origin: value('pointerOrigin')?.Vec2,
			mask: value('pointerState')?.Int,
			history,
			smoothing: nodes.find(({ decl_id }) => decl_id === 'parameters/shader_pointer_smoothing')
				?.data.param.value.Float
		};
	};
	const closeTo = (actual, expected) => Math.abs(actual - expected) < 0.02;
	const verify = (mask, u, v) =>
		wait(
			values,
			(value) =>
				value.mask === mask && closeTo(value.point?.[0], u) && closeTo(value.point?.[1], v),
			`Expected pointer ${u}, ${v} with mask ${mask}`
		);

	await inside(0.25, 0.75);
	await page.mouse.down();
	await verify(1, 0.25, 0.75);
	await page.mouse.down({ button: 'right' });
	await verify(3, 0.25, 0.75);
	await page.mouse.down({ button: 'middle' });
	await verify(7, 0.25, 0.75);
	await page.mouse.move(outside, y + height * 0.75);
	await verify(7, edge, 0.25);
	await wait(
		() => pixel(reference),
		(rgb) =>
			rgb && Math.abs(rgb[0] - 255 * edge) < 12 && Math.abs(rgb[1] - 137) < 12 && rgb[2] > 243,
		'Shader renders the clamped point and all three button bits'
	);
	await page.mouse.up();
	await verify(6, edge, 0.25);
	await page.mouse.up({ button: 'right' });
	await verify(4, edge, 0.25);
	await page.mouse.up({ button: 'middle' });
	await verify(0, edge, 0.25);
	await wait(
		() => pixel(reference),
		(rgb) => rgb && rgb[2] < 12,
		'Shader renders the released button state'
	);
	await intent({ kind: 'undo' });
	await verify(0, 0.5, 0.5);

	await inside(0.6, 0.4);
	await page.mouse.down({ button: 'right' });
	await verify(2, 0.6, 0.4);
	await page.mouse.move(outside, y + height * 0.5);
	await verify(2, edge, 0.5);
	await page.keyboard.press('Escape');
	await verify(0, edge, 0.5);
	await page.mouse.up({ button: 'right' });
	await inside(0.7, 0.6);
	await page.mouse.down({ button: 'middle' });
	await verify(4, 0.7, 0.6);
	await page.mouse.up({ button: 'middle' });
	await verify(0, 0.7, 0.6);

	await canvas.evaluate((element) => {
		element.addEventListener(
			'pointerdown',
			(event) => {
				element.dataset.testPointerId = String(event.pointerId);
			},
			{ once: true }
		);
	});
	await inside(0.6, 0.5);
	await page.mouse.down();
	await verify(1, 0.6, 0.5);
	await page.mouse.move(outside, y + height * 0.5);
	await verify(1, edge, 0.5);
	await canvas.evaluate((element) =>
		element.releasePointerCapture(Number(element.dataset.testPointerId))
	);
	await page.mouse.move(outside, y + height * 0.7);
	await verify(0, edge, 0.5);
	await page.mouse.up();

	await smoothingField.fill('1000');
	await smoothingField.press('Enter');
	await wait(values, ({ smoothing }) => smoothing === 1000, 'Panel edits the Golden duration');
	const { point: start, history: beforeClick } = await values();
	const target = [edge === 0 ? 0.84 : 0.16, 0.82];
	await page.mouse.click(x + width * target[0], y + height * (1 - target[1]));
	await wait(
		values,
		({ point, origin, mask }) =>
			mask === 0 &&
			closeTo(origin?.[0], target[0]) &&
			closeTo(origin?.[1], target[1]) &&
			point[1] > start[1] + 0.005 &&
			point[1] < target[1] - 0.04,
		'Released click advances through an intermediate position with the original click origin'
	);
	await wait(
		values,
		({ point, origin, mask, history }) =>
			mask === 0 &&
			point.every((coordinate, axis) => coordinate === origin[axis]) &&
			!history.active_edit_session &&
			history.undo_len === beforeClick.undo_len + 1,
		'Click settles exactly at its target and commits one undo step'
	);
	await intent({ kind: 'undo' });
	await verify(0, ...start);
	assert.equal((await values()).smoothing, 1000);

	await page.mouse.click(x + width * target[0], y + height * (1 - target[1]));
	await inside(0.45, 0.25);
	await page.mouse.down();
	await wait(
		values,
		({ origin, mask }) => mask === 1 && closeTo(origin?.[0], 0.45) && closeTo(origin?.[1], 0.25),
		'A second press takes over during smoothing'
	);
	await page.mouse.up();
	await verify(0, 0.45, 0.25);
	await wait(
		values,
		({ point, origin }) => point.every((coordinate, axis) => coordinate === origin[axis]),
		'Second click settles exactly at its target'
	);

	await page.mouse.click(x + width * target[0], y + height * (1 - target[1]));
	await wait(
		values,
		({ point }) => point[1] > 0.29 && point[1] < 0.75,
		'Click is easing before Escape'
	);
	await page.keyboard.press('Escape');
	await delay(200);
	const stopped = (await values()).point;
	await delay(1000);
	assert.deepEqual((await values()).point, stopped);
	assert(stopped[1] < target[1] - 0.02);

	await page.mouse.click(x + width * target[0], y + height * (1 - target[1]));
	await wait(
		values,
		({ point, history }) => point[1] > stopped[1] + 0.005 && history.active_edit_session,
		'Click is easing before Undo'
	);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await verify(0, ...stopped);
	assert.equal((await values()).smoothing, 1000);

	const stateLabel = page.getByText('Pointer State', { exact: true });
	await stateLabel.waitFor();
	await configure([position], 'vec4(pointerPosition, 0.0, 1.0)');
	await stateLabel.waitFor({ state: 'detached' });
	await inside(0.3, 0.2);
	await page.mouse.down();
	await page.mouse.move(outside, y + height * 0.6);
	await page.mouse.up();
	await verify(undefined, edge, 0.4);
	await inside(0.4, 0.6);
	await page.mouse.click(x + width * 0.4, y + height * 0.4);
	await verify(undefined, 0.4, 0.6);

	const positionLabel = page.getByText('Pointer Position', { exact: true });
	await positionLabel.waitFor();
	await configure([buttons], 'vec4(0.0, 0.0, float(pointerState & 7) / 7.0, 1.0)');
	await positionLabel.waitFor({ state: 'detached' });
	await smoothingBar.waitFor({ state: 'detached' });
	await stateLabel.waitFor();
	await canvas.hover();
	await page.mouse.down({ button: 'middle' });
	await wait(values, ({ point, mask }) => point === undefined && mask === 4, 'State-only press');
	await page.mouse.up({ button: 'middle' });
	await wait(values, ({ mask }) => mask === 0, 'State-only release');
	const project = path.join(directory, 'smoothing.mapgyver');
	await json('project-save', { path: project });
	await json('project-load', { path: project });
	await wait(values, ({ smoothing }) => smoothing === 1000, 'Duration survives reopening');
	const legacy = path.join(directory, 'before-smoothing.mapgyver');
	const document = JSON.parse(await readFile(project, 'utf8'));
	function removeSmoothing(node) {
		const index = node.children?.findIndex(
			(child) => child.meta?.decl_id === 'parameters/shader_pointer_smoothing'
		);
		if (index >= 0) {
			node.children.splice(index, 1);
			return true;
		}
		return node.children?.some(removeSmoothing);
	}
	assert(removeSmoothing(document.root));
	await writeFile(legacy, JSON.stringify(document));
	await json('project-load', { path: legacy });
	await wait(
		values,
		({ smoothing }) => smoothing === 0,
		'Older projects acquire an instant default'
	);

	assert.deepEqual(errors, []);
	console.log(
		JSON.stringify({
			result: 'pass',
			edge,
			buttonMasks: [1, 3, 7, 6, 4, 0, 2, 4],
			releaseOutside: true,
			cancelOutside: true,
			lostCapture: true,
			nextGesture: true,
			undo: true,
			rendered: true,
			smoothing: {
				intermediate: true,
				exactTarget: true,
				interruptible: true,
				persisted: true,
				legacyDefault: true
			},
			positionOnly: true,
			stateOnly: true
		})
	);
} catch (error) {
	console.error(
		await page
			?.locator('body')
			.innerText({ timeout: 1000 })
			.catch(() => ''),
		errors,
		host?.log().split('\n').slice(-12).join('\n')
	);
	throw error;
} finally {
	try {
		await browser?.close();
	} finally {
		try {
			await frontend?.close();
			await host?.close();
		} finally {
			assert.equal(path.dirname(path.resolve(directory)), work);
			await rm(directory, { recursive: true, force: true });
		}
	}
}
