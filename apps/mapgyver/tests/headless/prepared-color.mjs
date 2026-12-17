import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const [archive, output] = process.argv.slice(2);
assert(archive && output && process.env.MAPGYVER_TEST_BINARY,
	'Set MAPGYVER_TEST_BINARY and pass the extension archive and a new output directory');
const filename = path.resolve(archive);
const directory = path.resolve(output);
await mkdir(directory);
const project = path.join(directory, 'color.mapgyver');
const contract = 'mapgyver.media.prepared-color@1';
const packageId = 'studio.invert-color';
const provider = `${packageId}:invert`;
const digest = createHash('sha256').update(await readFile(filename)).digest('hex');
const enable = ['--install-extension', filename, '--enable-extension', packageId, digest];
const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg';

async function run(name, args, check) {
	const root = path.join(directory, name);
	await mkdir(root, { recursive: true });
	const registry = path.join(root, 'registry.json');
	const host = await openInitialScreenHeadless(root, {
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
	async function intent(body) {
		const ack = await post('intent', body);
		assert(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	}
	const media = (payload) => intent({
		kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload
	});
	async function frame(label, reference, expected) {
		const deadline = Date.now() + 15000;
		let rgb;
		while (Date.now() < deadline) {
			const response = await request('browser-preview', {
				source: JSON.stringify({ kind: 'Channel', reference }), quality: 'high', refresh: true
			});
			if (response.status === 200) {
				rgb = Array.from(execFileSync(ffmpeg, [
					'-v', 'error', '-threads', '1', '-i', 'pipe:0', '-vf', 'crop=2:2,scale=1:1',
					'-frames:v', '1', '-pix_fmt', 'rgb24', '-threads', '1', '-f', 'rawvideo', 'pipe:1'
				], { input: Buffer.from(await response.arrayBuffer()), timeout: 5000 }));
				if (rgb.length === 3 && rgb.every((value, index) => Math.abs(value - expected[index]) <= 8)) {
					console.log(JSON.stringify({ label, rgb }));
					return;
				}
			}
			await delay(80);
		}
		assert.fail(`${label}: last pixel ${JSON.stringify(rgb)}\n${host.log()}`);
	}
	try {
		token = (await post('session', {})).token;
		await check({ report: JSON.parse(await readFile(registry, 'utf8')), post, intent, media, frame });
	} finally {
		await host.close();
		await writeFile(path.join(root, 'host.log'), host.log());
	}
}

const red = [255, 0, 0];
const cyan = [0, 255, 255];
let reference;
await run('enabled', enable, async ({ report, post, intent, media, frame }) => {
	assert.equal(report.status.active[packageId].selection.digest, digest);
	const choice = report.projectChoices.find((entry) => entry.contract === contract);
	assert(choice?.editable && choice.candidates.includes(provider));
	({ reference } = await media({ kind: 'CreateMediaByType', media_type: 'mapgyver.media.solid_color' }));
	const setColor = (rgba) => media({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	await setColor([1, 0, 0, 1]);
	await frame('identity', reference, red);
	await intent({
		kind: 'setExtensionProjectChoice', contract, expected: null, requested: provider,
		project_generation: report.projectGeneration, registry_epoch: report.status.epoch
	});
	await frame('selected', reference, cyan);
	await intent({ kind: 'undo' });
	await frame('undo', reference, red);
	await intent({ kind: 'redo' });
	await frame('redo', reference, cyan);
	await setColor([0, 1, 0, 1]);
	await frame('authored input changed', reference, [255, 0, 255]);
	await intent({ kind: 'undo' });
	await frame('authored input restored', reference, cyan);
	await post('project-save', { path: project });
});
await run('missing', [], async ({ post, frame }) => {
	await post('project-load', { path: project });
	await frame('reopened without provider', reference, red);
});
await run('restored', enable, async ({ post, frame }) => {
	await post('project-load', { path: project });
	await frame('restored provider after reopen', reference, cyan);
});
