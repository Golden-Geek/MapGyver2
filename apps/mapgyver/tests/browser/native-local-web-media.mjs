import assert from 'node:assert/strict';
import { cp, mkdir, mkdtemp, symlink, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const output = path.resolve('target/mapgyver-native-local-web');
await mkdir(output, { recursive: true });
const directory = await mkdtemp(path.join(output, 'run-'));
const projectDirectory = path.join(directory, 'project');
const pages = path.join(projectDirectory, 'site');
const project = path.join(projectDirectory, 'Local Web.mapgyver');
await mkdir(projectDirectory, { recursive: true });
await cp(new URL('../fixtures/web/local/', import.meta.url), pages, { recursive: true });
await writeFile(path.join(projectDirectory, 'web-private.txt'), 'outside the mounted directory');
await symlink(projectDirectory, path.join(pages, 'outside'), 'junction');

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

async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });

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

function parameter(nodes, reference, name) {
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const parameters = channel.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	return parameters.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === `parameters/${name}`);
}

try {
	token = (await post('/api/ui/session', {})).token;
	assert.equal((await post('/api/ui/project-save', { path: project })).ok, true);
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Offline page'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 360, height: 240 } }
	});
	const settings = {
		kind: 'Web',
		input: {
			kind: 'LocalHtml',
			file: { kind: 'project_relative', path: 'site/Start Here.html' }
		}
	};
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Web', input: { kind: 'LocalHtml', file: null } }
	});
	await native.page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await native.page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Offline page', exact: true })
		.click();
	const inspector = native.page.locator(`.inspector[data-inspected-uuid="${reference.media}"]`);
	await inspector.getByText('Mouse Position', { exact: true }).waitFor();
	assert.equal(await inspector.getByRole('textbox', { name: 'URL', exact: true }).count(), 0);
	const file = inspector.getByRole('textbox', { name: 'HTML File', exact: true });
	await file.fill(settings.input.file.path);
	await file.press('Enter');
	const readyUntil = Date.now() + 5000;
	for (;;) {
		const { snapshot } = await media({ kind: 'InspectChannel', reference });
		if (snapshot?.definition.source.input.file?.path === settings.input.file.path) break;
		assert(Date.now() < readyUntil, 'The HTML File edit did not commit');
		await delay(50);
	}
	const observer = await createPreviewOutputObserver(post, directory, native.page);
	const outputRoute = await observer.demand(reference);
	await observe(observer, 'offline-webgpu-and-sibling-assets', [0, 255, 0, 255]);
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const write = (name, value) =>
		intent({
			kind: 'setParam',
			node: parameter(nodes, reference, name).node_id,
			value,
			behaviour: 'Append'
		});
	await write('web_mouse_position', { Vec2: [0.75, 0.75] });
	await write('web_click', { Trigger: [] });
	await observe(observer, 'site-storage-written', [255, 255, 0, 255]);
	await write('web_reload', { Trigger: [] });
	await observe(observer, 'reloaded-with-session-storage', [0, 255, 255, 255]);

	const channel = nodes.find((node) => node.uuid === reference.channel);
	await intent({
		kind: 'duplicateNode',
		source: channel.node_id,
		new_parent: nodes.find((node) => node.uuid === reference.media).node_id,
		new_prev_sibling: channel.node_id,
		initial_params: []
	});
	const { page } = await media({
		kind: 'InspectChannels',
		query: { media: reference.media, start: 0, count: 8 }
	});
	const duplicate = page.channels.find(({ reference: peer }) => peer.channel !== reference.channel);
	assert.deepEqual(duplicate.definition.source, settings);
	await observer.demand(duplicate.reference, outputRoute);
	await observe(observer, 'duplicate-starts-with-clean-storage', [0, 255, 0, 255]);
	await observer.demand(reference, outputRoute);
	await observe(observer, 'original-retains-live-session', [0, 255, 255, 255]);
	assert.equal((await post('/api/ui/project-save', { path: project })).ok, true);

	assert.equal((await post('/api/ui/project-new', {})).ok, true);
	const loaded = await post('/api/ui/project-load', { path: project });
	assert.equal(path.resolve(loaded.path), project);
	await observe(observer, 'reopen-restores-cookie-and-local-storage-only', [0, 0, 255, 255]);
	await observer.demand(duplicate.reference, outputRoute);
	await observe(observer, 'reopen-keeps-duplicate-storage-isolated', [0, 255, 0, 255]);
	const outside = path.join(directory, 'outside site');
	await cp(new URL('../fixtures/web/local/', import.meta.url), outside, { recursive: true });
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: {
			kind: 'Web',
			input: {
				kind: 'LocalHtml',
				file: { kind: 'absolute', path: path.join(outside, 'Start Here.html') }
			}
		}
	});
	await observer.demand(reference, outputRoute);
	await observe(observer, 'absolute-html-outside-project', [0, 0, 255, 255]);
	await observer.finish();
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
