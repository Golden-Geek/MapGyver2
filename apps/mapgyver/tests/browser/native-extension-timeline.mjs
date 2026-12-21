// node apps/mapgyver/tests/browser/native-extension-timeline.mjs <fresh directory>
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

assert(process.argv[2], 'Supply a fresh evidence directory');
const root = path.resolve(process.argv[2]);
await mkdir(root);
const profile = path.join(root, 'profile');
const environment = { LOCALAPPDATA: path.join(root, 'local') };
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const run = promisify(execFile);
const sdk = path.join(root, 'host.json');
const project = path.join(root, 'Scores.mapgyver');
const digest = async (file) =>
	createHash('sha256')
		.update(await readFile(file))
		.digest('hex');
const proof = {
	platform: process.platform,
	arch: process.arch,
	host: await digest(executable),
	archives: {},
	cases: []
};
await run(executable, ['--export-extension-host', sdk], {
	windowsHide: true,
	env: { ...process.env, ...environment, APPDATA: profile }
});
const cases = [
	{
		name: 'light-score',
		label: 'Lighting Score',
		layer: 'Dimmer Layer',
		field: 'blackout',
		change: { Bool: true },
		tracks: 'levels',
		member: 'brightness'
	},
	{
		name: 'title-score',
		label: 'Title Score',
		layer: 'Caption Layer',
		field: 'caption',
		change: { Str: 'Curtain call' },
		tracks: 'words',
		member: 'position'
	}
];
const launchArguments = [];
for (const { name } of cases) {
	const archive = path.join(root, name + '.golden-extension');
	await run(
		process.execPath,
		[
			'golden/packages/golden-extension-tool/cli.mjs',
			'pack',
			'apps/mapgyver/tests/fixtures/extensions/' + name,
			'--host',
			sdk,
			'--out',
			archive,
			'--json'
		],
		{
			windowsHide: true,
			env: {
				...process.env,
				GOLDEN_EXTENSION_ARCHIVE:
					process.env.GOLDEN_EXTENSION_ARCHIVE ??
					path.resolve('golden/target/debug/golden_extension_archive.exe')
			}
		}
	);
	proof.archives['studio.' + name] = await digest(archive);
	launchArguments.push('--install-extension', archive);
}

const native = await openNativeEditor({
	executable,
	environment,
	appDataDirectory: profile,
	launchArguments
});
const { page, base } = native;
page.setDefaultTimeout(10000);
const errors = [];
page.on('pageerror', (error) => errors.push(error.message));
let token;
async function post(route, body) {
	const response = await fetch(base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(10000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}
const intent = async (body) => {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
};
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
let graph;
async function refresh() {
	graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
}
const node = (uuid) => graph.find((n) => n.uuid === uuid);
const children = (parent) =>
	(parent.children ?? []).map((id) => graph.find((n) => n.node_id === id));
const child = (parent, name) => children(parent).find((n) => n.decl_id === name);
const items = (parent, kind) =>
	children(parent).filter((n) => n.node_type === 'golden.timeline.' + kind);
const number = (parent, field) => child(parent, field).data.param.value.Float;
const settings = (parent) => child(parent, 'extension_settings');
let stage = 'start';
async function until(test) {
	const deadline = Date.now() + 8000;
	for (;;) {
		await refresh();
		if (test()) return;
		assert(Date.now() < deadline, 'Timed out during ' + stage);
		await delay(60);
	}
}
const timeline = (uuid) => items(node(uuid), 'sequence')[0];
const cues = (uuid) =>
	items(child(timeline(uuid), 'cues'), 'cue').sort(
		(a, b) => number(a, 'time_ms') - number(b, 'time_ms')
	);
const layers = (uuid) => items(timeline(uuid), 'clips');
const clips = (uuid) => items(layers(uuid)[0], 'clip');
function timing(uuid) {
	const seq = timeline(uuid);
	const fps = child(seq, 'fps').data.param.value.Int;
	const frame = (ms) => Math.round((ms * fps) / 1000);
	const block = child(clips(uuid)[0], 'timing');
	const [a, b] = cues(uuid).map((c) => frame(number(c, 'time_ms')));
	const start = frame(number(block, 'start_ms'));
	return {
		a,
		b,
		start,
		end: start + frame(number(block, 'length_ms')),
		duration: frame(number(seq, 'duration_ms'))
	};
}
const manager = page.locator('section[data-panel-id="media-manager"]');
async function open(uuid, label) {
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	const row = manager
		.locator('.outliner-item-content')
		.filter({ has: page.getByRole('button', { name: label, exact: true }) });
	await row.getByRole('button', { name: 'Open Sequence Editor' }).click();
	const editor = page.locator(
		'[data-panel-id="timeline"][data-editor-sequence="' + timeline(uuid).uuid + '"]'
	);
	await editor.waitFor();
	return editor;
}
async function insert(surface, fraction) {
	const rect = await surface.boundingBox();
	assert(rect);
	await surface.dblclick({
		position: { x: Math.round(rect.width * fraction), y: Math.round(rect.height / 2) }
	});
}
async function drag(marker, current, delta, invert = false) {
	// The engine acknowledges history edits before the WebView receives their projection.
	await page.waitForFunction(
		({ button, percent }) => Math.abs(parseFloat(button.style.left) - percent) < 0.01,
		{ button: await marker.elementHandle(), percent: (100 * current.a) / current.duration }
	);
	await marker.hover();
	const box = await marker.boundingBox();
	assert(box);
	const x = box.x + 5,
		y = box.y + box.height / 2;
	await page.mouse.move(x, y);
	if (invert) await page.keyboard.down('Alt');
	await page.mouse.down();
	if (invert) await page.keyboard.up('Alt');
	await page.mouse.move(x + delta, y, { steps: 6 });
	await page.mouse.up();
}
const saved = [];
try {
	token = (await post('session', {})).token;
	for (const fixture of cases) {
		const { name, label, layer, field, change, tracks, member } = fixture;
		stage = name + ' create';
		const { reference } = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'CreateMediaByType',
				media_type: 'blueprint::extensions::studio.' + name + ':source',
				label
			}
		});
		const id = reference.media;
		await refresh();
		assert.equal(items(node(id), 'sequence').length, 1);
		const editor = await open(id, label);
		const toggle = editor.getByRole('button', { name: 'Ripple cues' });
		assert.equal(await toggle.getAttribute('aria-pressed'), 'false');
		const bar = editor.getByRole('button', { name: 'Cue bar insertion area' });
		stage = name + ' cue fields';
		await insert(bar, 0.3);
		await until(() => cues(id).length === 1);
		const first = cues(id)[0];
		await page.locator('.inspector[data-inspected-uuid="' + first.uuid + '"]').waitFor();
		const instruction = child(settings(first), field);
		assert(instruction);
		await set(instruction, change);
		await insert(bar, 0.7);
		await until(() => cues(id).length === 2);
		assert.deepEqual(node(instruction.uuid).data.param.value, change);
		stage = name + ' add layer';
		await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
		await until(() => layers(id).length === 1);
		assert.equal(layers(id)[0].meta.label, layer);
		assert.equal(settings(layers(id)[0]).authored_type, 'studio.' + name + ':layer');
		stage = name + ' add clip';
		const track = editor.locator('[data-clip-layer]');
		await track.waitFor();
		await insert(track, 0.15);
		await until(() => clips(id).length === 1);
		const clip = clips(id)[0];
		const collection = child(settings(clip), tracks);
		assert.equal(collection.children.length, 1);
		const memberNode = child(children(collection)[0], member);
		assert(memberNode);
		if (name === 'light-score') assert.equal(memberNode.node_type, 'animation_curve');
		else assert.deepEqual(memberNode.data.param.value, { Vec2: [0.5, 0.5] });
		await intent({
			kind: 'createUserItem',
			parent: collection.node_id,
			node_type: 'golden.extension.row',
			initial_params: []
		});
		await set(child(child(clip, 'timing'), 'length_ms'), { Float: 10500 });
		await refresh();
		const before = timing(id);
		assert(before.start < before.a && before.end > before.a && before.end < before.b);
		const marker = editor.getByRole('button', { name: first.meta.label, exact: true });
		stage = name + ' stretch';
		await drag(marker, before, 40);
		await until(() => timing(id).a > before.a);
		await delay(250);
		await refresh();
		const stretch = timing(id);
		assert.equal(stretch.b, before.b);
		assert.equal(stretch.duration, before.duration);
		assert.equal(stretch.start, Math.round((before.start * stretch.a) / before.a));
		assert.equal(
			stretch.end,
			Math.round(
				stretch.a + ((before.end - before.a) * (before.b - stretch.a)) / (before.b - before.a)
			)
		);
		stage = name + ' undo';
		await intent({ kind: 'undo' });
		await refresh();
		assert.deepEqual(timing(id), before);
		await intent({ kind: 'redo' });
		await refresh();
		assert.deepEqual(timing(id), stretch);
		stage = name + ' ripple';
		await toggle.click();
		assert.equal(await toggle.getAttribute('aria-pressed'), 'true');
		await drag(marker, stretch, 45);
		await until(() => timing(id).duration > stretch.duration);
		await delay(250);
		await refresh();
		const ripple = timing(id);
		const delta = ripple.a - stretch.a;
		assert.equal(ripple.b, stretch.b + delta);
		assert.equal(ripple.duration, stretch.duration + delta);
		assert.equal(ripple.end, stretch.end + delta);
		await intent({ kind: 'undo' });
		await refresh();
		assert.deepEqual(timing(id), stretch);
		await intent({ kind: 'redo' });
		await refresh();
		assert.deepEqual(timing(id), ripple);
		stage = name + ' detach and invert';
		await set(child(clip, 'follow_cues'), { Bool: false });
		await drag(marker, ripple, -32, true);
		await until(() => timing(id).a < ripple.a);
		await delay(250);
		await refresh();
		const detached = timing(id);
		assert.deepEqual({ ...detached, a: ripple.a }, ripple);
		assert.equal(await toggle.getAttribute('aria-pressed'), 'true');
		await editor.screenshot({ path: path.join(root, name + '.png') });
		saved.push({
			id,
			label,
			clip: clip.uuid,
			collection: collection.uuid,
			instruction: instruction.uuid,
			change,
			detached
		});
		const fps = child(timeline(id), 'fps').data.param.value.Int;
		proof.cases.push({
			name,
			field,
			layer,
			tracks,
			member,
			fps,
			before,
			stretch,
			ripple,
			detached
		});
	}
	stage = 'reject incompatible clip schema';
	const rejected = await post('intent', {
		kind: 'duplicateNode',
		source: node(saved[0].clip).node_id,
		new_parent: layers(saved[1].id)[0].node_id,
		new_prev_sibling: node(saved[1].clip).node_id,
		initial_params: []
	});
	assert.equal(rejected.success, false);
	assert.match(JSON.stringify(rejected), /destination schema/);
	await refresh();
	assert.equal(clips(saved[1].id).length, 1);
	proof.rejectedIncompatibleClip = true;
	stage = 'save and reopen';
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await until(() => saved.every(({ id }) => !node(id)));
	assert.equal((await post('project-load', { path: project })).path, project);
	await until(() => saved.every(({ id }) => node(id)));
	for (const entry of saved) {
		assert.deepEqual(timing(entry.id), entry.detached);
		assert.deepEqual(node(entry.instruction).data.param.value, entry.change);
		assert.equal(node(entry.collection).children.length, 2);
		assert.equal(child(node(entry.clip), 'follow_cues').data.param.value.Bool, false);
		const editor = await open(entry.id, entry.label);
		await editor
			.locator('[data-timeline-clip="' + entry.clip + '"]')
			.locator('.block')
			.waitFor();
	}
	assert.equal(proof.host, await digest(executable));
	assert.deepEqual(errors, []);
	proof.reopened = true;
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		path.join(root, 'failure.log'),
		stage + '\n' + native.log() + '\n' + errors.join('\n')
	);
	throw new Error(stage, { cause: error });
} finally {
	await native.close();
}
