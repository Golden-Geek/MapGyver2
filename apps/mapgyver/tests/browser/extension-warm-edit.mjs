import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises';
import { arch, release } from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';
import { openProjectOutliner } from './project-outliner.mjs';

const [toolDirectory, evidenceDirectory, unrelatedArchive] = process.argv.slice(2);
assert(toolDirectory && evidenceDirectory && unrelatedArchive,
	'Pass the portable author tool, a fresh evidence directory, and the independent Cue Bank archive.');
const directory = path.resolve(evidenceDirectory);
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const portable = path.resolve(toolDirectory);
const node = path.join(portable, 'bin', 'node.exe');
const cli = path.join(portable, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
const source = path.join(directory, 'source');
const entry = path.join(source, 'revision.ts');
const archive = path.join(directory, 'warm-edit.golden-extension');
const sdk = path.join(directory, 'sdk');
const id = 'studio.warm-edit';
const unrelated = 'studio.cue-bank';
const measuredCount = 50;
const warmupCount = 5;
const digest = async (file) => createHash('sha256').update(await readFile(file)).digest('hex');
const save = (name, data) => writeFile(path.join(directory, name), JSON.stringify(data, null, 2) + '\n');
const distribution = (values) => {
	const sorted = [...values].sort((a, b) => a - b);
	const percentile = (fraction) => sorted[Math.ceil(sorted.length * fraction) - 1];
	return { p50: percentile(0.5), p95: percentile(0.95), max: sorted.at(-1) };
};
const env = { ...process.env, PATH: path.join(process.env.SystemRoot, 'System32') };
for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'GOLDEN_EXTENSION_ARCHIVE', 'GOLDEN_EXTENSION_TEST', 'GOLDEN_EXTENSION_SDK_ARCHIVE'])
	delete env[name];
const execute = promisify(execFile);
const isolation = { APPDATA: path.join(directory, 'profile'), LOCALAPPDATA: path.join(directory, 'local') };

await mkdir(directory);
await cp(fileURLToPath(new URL('../fixtures/extensions/warm-edit', import.meta.url)), source, { recursive: true });
await execute(executable, ['--export-extension-sdk', sdk], {
	cwd: directory, windowsHide: true, env: { ...env, ...isolation }, timeout: 30000
});
const packStart = performance.now();
await execute(node, [cli, 'pack', source, '--host', path.join(sdk, 'sdk.json'), '--out', archive, '--json'],
	{ cwd: directory, windowsHide: true, env, timeout: 30000 });
const coldPackMs = performance.now() - packStart;
const untouched = path.resolve(unrelatedArchive);
const receipt = {
	result: 'failed',
	platform: { os: process.platform, version: release(), arch: arch(), node: process.version },
	binary: await digest(executable), archive: await digest(archive), unrelated: await digest(untouched),
	coldPackMs, warmups: [], samples: []
};
const desktopStart = performance.now();
const native = await openNativeEditor({
	executable, appDataDirectory: isolation.APPDATA, environment: { LOCALAPPDATA: isolation.LOCALAPPDATA },
	launchArguments: ['--install-extension', archive, '--install-extension', untouched,
		'--enable-extension', unrelated, receipt.unrelated]
});
receipt.coldDesktopMs = performance.now() - desktopStart;
const { page } = native;
page.setDefaultTimeout(10000);
let token;
let author;
let exited;
let playback;
let stopPreview = false;
let stderr = '';
const events = [];
const profilePath = path.join(isolation.APPDATA, 'MapGyver', 'extensions', 'profile.json');

async function post(route, payload) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
		body: JSON.stringify(payload), signal: AbortSignal.timeout(6000)
	});
	if (!response.ok) assert.fail(`${route} ${response.status} ${await response.text()}`);
	return response.json();
}
const edit = async (intent) => {
	const ack = await post('intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack;
};
const media = async (payload) => (await edit({
	kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload
})).result.value;
const graph = () => post('snapshot', { scope: 'wholeGraph' });
const field = (snapshot, owner, id) => {
	const child = snapshot.nodes.find((entry) => owner.children.includes(entry.node_id) && entry.decl_id === id);
	assert(child, `Missing ${id} under ${owner.meta.label}`);
	return child;
};
const set = (field, value) => edit({ kind: 'setParam', node: field.node_id, value, behaviour: 'Append' });
const status = async () => (await page.evaluate(() =>
	window.__TAURI_INTERNALS__.invoke('manage_extensions', { request: { kind: 'status' } })
)).status;
const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
const button = (name) => dialog.getByRole('button', { name, exact: true });
const openManager = async () => {
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
	await dialog.waitFor();
};

async function waitApplied(after) {
	const deadline = performance.now() + 12000;
	while (performance.now() < deadline) {
		const eligible = events.slice(after);
		assert(!eligible.some(({ event }) => event === 'buildFailed' || event === 'rejected'),
			JSON.stringify(eligible));
		const accepted = eligible.find(({ event }) => event === 'applied');
		if (accepted) return accepted;
		assert(author.exitCode === null && author.signalCode === null, stderr);
		await delay(5);
	}
	throw new Error('The author did not receive publication confirmation.');
}

async function observePreview(sequence) {
	const timings = [];
	let previewDigest;
	while (!stopPreview) {
		const response = await fetch(`${native.base}/api/ui/browser-preview`, {
			method: 'POST',
			headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
			body: JSON.stringify({ source: JSON.stringify({ kind: 'Channel', reference: sequence }), quality: 'low', refresh: true }),
			signal: AbortSignal.timeout(6000)
		});
		if (!response.ok) assert.fail(`Unrelated Sequence preview returned ${response.status}.`);
		if (response.status === 200) {
			const bytes = Buffer.from(await response.arrayBuffer());
			assert(bytes.length > 100 && bytes[0] === 255 && bytes[1] === 216, 'Expected a JPEG from the Sequence.');
			previewDigest ??= createHash('sha256').update(bytes).digest('hex');
			timings.push(performance.now());
		}
		await delay(125);
	}
	return { previewDigest, timings };
}

try {
	token = (await post('session', {})).token;
	await openManager();
	const details = extensionDetails(dialog, id);
	if ((await details.getAttribute('aria-expanded')) === 'false') await details.click();
	const scopes = [/command.*sample/i, /project read.*sample/i, /project write.*sample/i, /project read.*meter/i];
	for (const name of scopes) await dialog.getByRole('checkbox', { name }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await button('Apply').click();
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	await button('Close').click();

	const blueprint = 'blueprint::extensions::authored::studio.warm-edit:state';
	const items = await graph();
	const parent = items.nodes.find((entry) => entry.creatable_user_items?.some((item) => item.node_type === blueprint));
	assert(parent, 'The fixture is missing from the authored item catalog.');
	await edit({ kind: 'createUserItem', parent: parent.node_id, node_type: blueprint, label: 'Live sample' });
	const solid = (await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Unrelated solid' })).reference;
	const sequence = (await media({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Unrelated playback' })).reference;
	await media({ kind: 'ConfigureMediaResolution', media: sequence.media, size: { kind: 'Fixed', extent: { width: 128, height: 72 } } });
	const before = await graph();
	const item = before.nodes.find((entry) => entry.meta.label === 'Live sample');
	const value = field(before, item, 'value');
	const timeline = field(before, before.nodes.find(({ uuid }) => uuid === sequence.media), 'timeline');
	const position = field(before, timeline, 'position_ms');
	await set(field(before, timeline, 'duration_ms'), { Float: 600000 });
	await edit({ kind: 'createUserItem', parent: timeline.node_id, node_type: 'mapgyver.sequence.media_layer' });
	const contents = await graph();
	const layer = contents.nodes.find((entry) =>
		entry.node_type === 'mapgyver.sequence.media_layer' && contents.nodes.find(({ uuid }) => uuid === timeline.uuid).children.includes(entry.node_id));
	assert(layer);
	await media({ kind: 'DropSequenceSource', layer: layer.uuid, source: solid.channel, start_ms: 0, copy: false });
	const block = (await graph()).nodes.find((entry) => entry.node_type === 'mapgyver.sequence.media_block');
	assert(block);
	await media({
		kind: 'SetSequenceBlockTiming', block: block.uuid,
		start_ms: null, length_ms: 600000, offset_ms: null, fade_in_ms: null, fade_out_ms: null
	});
	await post('project-save', { path: path.join(directory, 'warm-edit.mapgyver') });

	await openManager();
	const expanded = extensionDetails(dialog, id);
	if ((await expanded.getAttribute('aria-expanded')) === 'false') await expanded.click();
	await button('Development').click();
	assert.equal(await dialog.getByRole('textbox', { name: 'Package ID' }).inputValue(), id);
	for (const name of scopes) await dialog.getByRole('checkbox', { name }).check();
	await button('Start Development').click();
	const connect = await dialog.getByRole('textbox', { name: 'Connection address' }).inputValue();
	assert(/^golden-dev:\/\/127\.0\.0\.1:\d+\/[a-f0-9]{32}$/.test(connect));
	const confirmed = await readFile(profilePath, 'utf8');
	const coldAuthorStart = performance.now();
	author = spawn(node, [cli, 'dev', source, '--connect', connect, '--json'], { cwd: directory, env, windowsHide: true });
	exited = once(author, 'close');
	exited.catch(() => {});
	author.stderr.on('data', (data) => { stderr += data; });
	createInterface({ input: author.stdout }).on('line', (line) => {
		events.push({ ...JSON.parse(line), receivedMs: performance.now() });
	});
	let applied = await waitApplied(0);
	receipt.coldAuthorMs = applied.receivedMs - coldAuthorStart;
	await button('Close').click();

	const find = await openProjectOutliner(page);
	await (await find('Live sample')).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Open Warm Edit Meter', exact: true }).click();
	await page.keyboard.press('Escape');
	const viewport = page.locator('.extension-viewport:visible');
	const output = viewport.getByRole('status', { name: 'Extension viewport status' });
	await output.filter({ hasText: /^Revision 0 · Sample 0$/ }).waitFor();
	const box = await viewport.boundingBox();
	assert(box);
	await set(field(before, timeline, 'play'), { Trigger: [] });
	playback = observePreview(sequence);
	playback.catch(() => {});
	const playbackAt = (snapshot) => snapshot.nodes.find((entry) => entry.uuid === position.uuid).data.param.value.Float;
	const unaffected = (await status()).active[unrelated];
	assert(unaffected);
	let lastPosition = playbackAt(await graph());
	await page.screenshot({ path: path.join(directory, 'visible-editor.png') });

	for (let revision = 1; revision <= warmupCount + measuredCount; revision++) {
		assert.equal(await viewport.count(), 1);
		const checkpoint = events.length;
		await writeFile(entry, `export const revision = ${revision};\n`);
		const written = performance.now();
		const next = await waitApplied(checkpoint);
		assert(next.revision > applied.revision && next.active.generation !== applied.active.generation);
		assert.equal(next.active.origin.kind, 'development');
		applied = next;
		const command = await edit({
			kind: 'invokeAppOperation', namespace: 'golden.extension-command', operation: 'invoke',
			payload: { id: 'studio.warm-edit:sample', target: item.uuid }
		});
		const called = performance.now();
		assert.equal(command.result.value.implementation, 'studio.warm-edit:read-revision');
		assert.equal(command.result.value.output.value.Float, revision);
		await output.filter({ hasText: new RegExp(`^Revision ${revision} · Sample ${revision}$`) }).waitFor();
		const displayed = performance.now();
		assert.deepEqual(await viewport.boundingBox(), box);
		const settled = await graph();
		assert.deepEqual(settled.nodes.find((entry) => entry.uuid === value.uuid).data.param.value, { Float: revision });
		assert.deepEqual((await status()).active[unrelated], unaffected);
		const positionMs = playbackAt(settled);
		assert(positionMs > lastPosition, `Playback stopped or restarted at edit ${revision}.`);
		lastPosition = positionMs;
		assert(next.authorTimingMs && next.hostTimingMs, 'Use the author tool and host with development timing enabled.');
		const { debounce, build, finalValidation, submissionToReply } = next.authorTimingMs;
		const { prepare, commit } = next.hostTimingMs;
		const timingMs = {
			debounce, compileAndPack: build - finalValidation, finalValidation, prepare, commit,
			submissionToReply, appliedToCall: called - next.receivedMs
		};
		assert(Object.values(timingMs).every((time) => Number.isFinite(time) && time >= 0));
		const sample = {
			revision, publication: next.revision, generation: next.active.generation, digest: next.active.selection.digest,
			writeToAppliedMs: next.receivedMs - written, appliedToCallMs: called - next.receivedMs,
			writeToCallMs: called - written, writeToViewMs: displayed - written, playbackMs: positionMs,
			writtenMs: written, calledMs: called, timingMs
		};
		(revision <= warmupCount ? receipt.warmups : receipt.samples).push(sample);
		console.log(JSON.stringify(sample));
	}

	stopPreview = true;
	receipt.preview = await playback;
	for (const { revision, writtenMs, calledMs } of receipt.samples) {
		assert(receipt.preview.timings.some((at) => at >= writtenMs && at <= calledMs),
			`The Sequence produced no preview during timed edit ${revision}.`);
	}
	assert.equal(events.filter(({ event }) => event === 'applied').length, 1 + warmupCount + measuredCount);
	assert.equal(await readFile(profilePath, 'utf8'), confirmed);
	await openManager();
	await button('Development').click();
	await button('Stop Development').click();
	await button('Start Development').waitFor();
	assert.deepEqual(await exited, [0, null], stderr);
	assert.equal(events.at(-1)?.event, 'detached');
	assert.equal((await status()).active[id].selection.digest, receipt.archive);
	receipt.latencyMs = distribution(receipt.samples.map(({ writeToCallMs }) => writeToCallMs));
	receipt.viewLatencyMs = distribution(receipt.samples.map(({ writeToViewMs }) => writeToViewMs));
	receipt.stagesMs = Object.fromEntries(Object.keys(receipt.samples[0].timingMs).map((stage) =>
		[stage, distribution(receipt.samples.map(({ timingMs }) => timingMs[stage]))]
	));
	receipt.result = receipt.latencyMs.p95 < 1000 ? 'pass' : 'target-missed';
	console.log(JSON.stringify({ result: receipt.result, latencyMs: receipt.latencyMs }));
	if (receipt.result !== 'pass') process.exitCode = 1;
} catch (error) {
	receipt.failure = String(error);
	await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {});
	throw error;
} finally {
	stopPreview = true;
	if (playback) await playback.catch(() => {});
	if (author && author.exitCode === null && author.signalCode === null) author.kill();
	if (exited) await exited;
	await save('verification.json', receipt);
	await save('author-events.json', events);
	await writeFile(path.join(directory, 'author-stderr.log'), stderr);
	await writeFile(path.join(directory, 'host.log'), native.log());
	await native.close();
}
