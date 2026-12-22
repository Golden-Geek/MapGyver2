import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenDesktop, openInitialScreenHeadless } from './initial-screen-host.mjs';

export async function runColorHost(
	directory,
	name,
	args,
	check,
	{ executable, desktop = false } = {}
) {
	const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg';
	const python = process.env.MAPGYVER_TEST_PYTHON;
	const root = path.join(directory, name);
	await mkdir(root, { recursive: true });
	const registry = path.join(root, 'registry.json');
	const openHost = desktop ? openInitialScreenDesktop : openInitialScreenHeadless;
	const desktopTimeout = Number(process.env.MAPGYVER_NATIVE_DESKTOP_TIMEOUT_MS ?? 60000);
	const frameTimeout = Number(process.env.MAPGYVER_TEST_PREVIEW_TIMEOUT_MS ?? 15000);
	assert(Number.isFinite(desktopTimeout) && desktopTimeout > 0);
	assert(Number.isFinite(frameTimeout) && frameTimeout > 0);
	const host = await openHost(root, {
		executable,
		watchdogMs: (desktop ? desktopTimeout : 0) + Math.max(120000, frameTimeout * 4),
		environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' },
		launchArgs: ['--show-output', ...args, '--export-extension-registry', registry]
	});
	let token;
	async function request(route, body) {
		const response = await fetch(`${host.base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, `${route} ${response.status} ${response.ok ? '' : await response.text()}`);
		return response;
	}
	const post = async (route, body) => (await request(route, body)).json();
	async function edit(body, success = true) {
		const ack = await post('intent', body);
		assert.equal(ack.success, success, JSON.stringify(ack));
		return ack;
	}
	const intent = async (body) => (await edit(body)).result?.value;
	const media = (payload) =>
		intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		});
	function readPixel(image, x, y) {
		if (python) {
			const sample = `
import io, sys
from PIL import Image
image = Image.open(io.BytesIO(sys.stdin.buffer.read())).convert("RGB")
x = 2 * int((image.width - 2) * float(sys.argv[1]) / 2)
y = 2 * int((image.height - 2) * float(sys.argv[2]) / 2)
sample = image.crop((x, y, x + 2, y + 2)).resize((1, 1), Image.Resampling.BOX)
sys.stdout.buffer.write(sample.tobytes())
`;
			return execFileSync(python, ['-c', sample, String(x), String(y)], {
				input: image,
				timeout: 5000
			});
		}
		return execFileSync(
			ffmpeg,
			[
				'-v',
				'error',
				'-threads',
				'1',
				'-i',
				'pipe:0',
				'-vf',
				`crop=2:2:(iw-2)*${x}:(ih-2)*${y},scale=1:1`,
				'-frames:v',
				'1',
				'-pix_fmt',
				'rgb24',
				'-threads',
				'1',
				'-f',
				'rawvideo',
				'pipe:1'
			],
			{ input: image, timeout: 5000 }
		);
	}
	async function frame(label, reference, expected, [x, y] = [0.5, 0.5]) {
		const deadline = Date.now() + frameTimeout;
		const source = 'kind' in reference ? reference : { kind: 'Channel', reference };
		const matches =
			typeof expected === 'function'
				? expected
				: (rgb) => rgb.every((value, index) => Math.abs(value - expected[index]) <= 8);
		let image;
		let rgb;
		while (Date.now() < deadline) {
			const response = await request('browser-preview', {
				source: JSON.stringify(source),
				quality: 'high',
				refresh: true
			});
			if (response.status === 200) {
				image = Buffer.from(await response.arrayBuffer());
				rgb = Array.from(readPixel(image, x, y));
				if (rgb.length === 3 && matches(rgb)) {
					console.log(JSON.stringify({ label, rgb }));
					return image;
				}
			}
			await delay(80);
		}
		if (image) await writeFile(path.join(root, 'last-preview.jpg'), image);
		assert.fail(`${label}: last pixel ${JSON.stringify(rgb)}\n${host.log()}`);
	}
	try {
		if (desktop) {
			// This fixture has no external browser client. A WebSocket snapshot here
			// means the native WebView has loaded the workbench and connected.
			const deadline = Date.now() + desktopTimeout;
			while (!host.log().includes('[ui-ws] snapshot request_id=')) {
				assert(Date.now() < deadline && host.app.exitCode === null, host.log());
				await delay(100);
			}
		}
		token = (await post('session', {})).token;
		await check({
			report: JSON.parse(await readFile(registry, 'utf8')),
			post,
			edit,
			intent,
			media,
			frame
		});
	} finally {
		try {
			await host.close();
		} finally {
			await writeFile(path.join(root, 'host.log'), host.log());
		}
	}
}
