import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const development = process.argv.includes('--dev');
let vite;
const native = await openNativeEditor({
	development,
	prepareFrontend: development
		? async (port, directory) => {
				const { createServer } = await import('vite');
				vite = await createServer({
					root: path.resolve('apps/mapgyver/ui'),
					cacheDir: path.join(directory, 'vite-cache'),
					define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
					server: { host: '127.0.0.1', port: 0 }
				});
				await vite.listen();
				return vite.resolvedUrls.local[0];
			}
		: undefined,
	windowState: {
		version: 1,
		outer_position: { x: 24, y: 24 },
		local_position: { x: 24, y: 24 },
		outer_size: { width: 1440, height: 900 },
		monitor: null,
		maximized: false
	}
}).catch(async (error) => {
	await vite?.close();
	throw error;
});
const { page } = native;
if (development) page.setDefaultTimeout(20000);
const errors = [];
page.on('pageerror', (error) => errors.push(error.message));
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
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function intent(payload) {
	const result = await post('/api/ui/intent', payload);
	assert(result.success, JSON.stringify(result));
	return result.result?.value;
}
const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
async function until(read, test, description) {
	const deadline = Date.now() + 10000;
	while (true) {
		const value = await read();
		if (test(value)) return value;
		assert(Date.now() < deadline, `${description}: ${JSON.stringify(value)}`);
		await delay(40);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Chip test'
	});
	const source = [
		'/*{"INPUTS":[{"NAME":"inputImage","TYPE":"image"},{"NAME":"gain","LABEL":"Color/Levels/Gain","TYPE":"float","DEFAULT":0.5},{"NAME":"speed","LABEL":"Motion/Speed","TYPE":"float","DEFAULT":0.5}]}*/',
		'void main() { gl_FragColor = IMG_THIS_NORM_PIXEL(inputImage) * gain * speed; }'
	].join('\n');
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Shader', format: 'ISF', input: { kind: 'Embedded', code: source } }
	});
	const byUuid = async (uuid) => (await graph()).find((node) => node.uuid === uuid);
	const channel = await byUuid(reference.channel);
	const nodes = await graph();
	const parameters = nodes.find(
		(node) => channel.children.includes(node.node_id) && node.decl_id === 'parameters'
	);
	const field = (declId) => nodes.find((node) => node.decl_id === declId);
	const code = field('parameters/shader_code');
	const textures = field('parameters/shader_textures');
	const slot = field('parameters/shader_textures/shader_texture_0');
	assert(parameters.children.includes(textures.node_id));
	assert(textures.children.includes(slot.node_id));
	assert.equal(textures.meta.can_be_disabled, false);

	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Chip test', exact: true })
		.click();
	const inspector = page.locator('[data-panel-id="inspector"]');
	const channelUi = inspector.locator(`.node-inspector[data-node-id="${channel.node_id}"]`);
	const chip = channelUi.getByText('ISF', { exact: true });
	await chip.waitFor();
	assert(
		await chip.evaluate((element) => {
			const chip = element.getBoundingClientRect();
			const row = element.parentElement.getBoundingClientRect();
			return (
				chip.right >= row.right - 12 && parseFloat(getComputedStyle(element).borderRadius) > 10
			);
		}),
		'the detected format is a pill at the right edge of the channel header'
	);
	const textureToggle = channelUi.getByRole('switch', { name: 'Textures', exact: true });
	await textureToggle.waitFor();
	assert.equal(await textureToggle.getAttribute('aria-checked'), 'false');
	const folderUi = (node) => channelUi.locator(`.node-inspector[data-node-id="${node.node_id}"]`);
	const accent = (node) =>
		folderUi(node).evaluate((element) =>
			getComputedStyle(element).getPropertyValue('--container-color').trim()
		);
	assert.match(await accent(textures), /119,\s*175,\s*233/);
	const slotUi = channelUi.locator(`.parameter-inspector[data-node-id="${slot.node_id}"]`);
	assert.equal(await slotUi.count(), 0);
	await textureToggle.press('Enter');
	await slotUi.waitFor();
	assert.equal(await folderUi(textures).locator('.parameter-inspector').count(), 1);
	const uniforms = channelUi.getByRole('switch', { name: 'Shader Parameters', exact: true });
	assert.equal(await uniforms.getAttribute('aria-checked'), 'true');
	for (const name of ['Color', 'Levels', 'Motion']) {
		const group = channelUi.getByRole('switch', { name, exact: true });
		assert.equal(await group.getAttribute('aria-checked'), 'true');
	}
	await channelUi.getByText('Gain', { exact: true }).waitFor();
	await channelUi.getByText('Speed', { exact: true }).waitFor();
	const color = field('parameters/shader_uniforms/@Color');
	const levels = field('parameters/shader_uniforms/@Color/@Levels');
	const motion = field('parameters/shader_uniforms/@Motion');
	assert.match(await accent(color), /88,\s*199,\s*196/);
	assert.match(await accent(levels), /234,\s*174,\s*105/);
	assert.match(await accent(motion), /185,\s*165,\s*240/);

	const codeRow = channelUi.locator(`.parameter-inspector[data-node-id="${code.node_id}"]`);
	const preview = codeRow.locator('.first-line');
	assert.equal(await preview.textContent(), source.split('\n')[0]);
	assert.equal(await codeRow.locator('textarea, [contenteditable]').count(), 0);
	await codeRow.getByRole('button', { name: 'Open Shader Code in Text Editor' }).click();
	const panel = page.locator('section[aria-label="Text Editor"]');
	const editor = panel.getByRole('textbox', { name: 'Shader Code', exact: true });
	await editor.waitFor();
	await panel.getByText('GLSL', { exact: true }).waitFor();
	await editor
		.locator('span')
		.filter({ hasText: /^void$/ })
		.waitFor();
	assert.equal(await editor.innerText(), source);
	const next = '// Edited in Text Editor\nvoid main() { fragColor = vec4(1.0); }';
	await editor.fill(next);
	assert.equal(await preview.textContent(), source.split('\n')[0]);
	await until(
		() => panel.getByRole('button', { name: 'Apply' }).isEnabled(),
		Boolean,
		'editor ready to apply'
	);
	await editor.press('Control+Enter');
	await until(
		() => byUuid(code.uuid),
		(node) => node.data.param.value.Str === next,
		'apply text'
	);
	await until(
		() => preview.textContent(),
		(value) => value === next.split('\n')[0],
		'preview updated'
	);
	await textureToggle.waitFor({ state: 'hidden' });
	await intent({ kind: 'undo' });
	await until(
		() => editor.innerText(),
		(value) => value === source,
		'undo updates CodeMirror'
	);
	await textureToggle.waitFor();
	await slotUi.waitFor();
	await intent({ kind: 'redo' });
	await until(
		() => editor.innerText(),
		(value) => value === next,
		'redo updates CodeMirror'
	);
	await textureToggle.waitFor({ state: 'hidden' });

	// Rewrite a real sparse save to the previous schema. Reopening must keep the authored
	// reference and the Parameter identity at its new location.
	const input = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Texture input'
	});
	await intent({
		kind: 'setParam',
		node: slot.node_id,
		value: { Reference: { uuid: input.reference.media } },
		behaviour: 'Append'
	});
	const project = path.join(native.directory, 'legacy-shader.mapgyver');
	const saved = await post('/api/ui/project-save', { path: project });
	assert(saved.ok, JSON.stringify(saved));
	const document = JSON.parse(await readFile(project, 'utf8'));
	function find(record, uuid) {
		if (record.uuid === uuid) return record;
		for (const child of record.children ?? []) {
			const match = find(child, uuid);
			if (match) return match;
		}
	}
	const stored = find(document.root, channel.uuid).children.find(
		(node) => node.meta?.decl_id === 'parameters'
	);
	const folderIndex = stored.children.findIndex(
		(node) => node.meta?.decl_id === 'parameters/shader_textures'
	);
	assert(folderIndex >= 0);
	const [folder] = stored.children.splice(folderIndex, 1);
	for (const record of folder.children) {
		record.meta.decl_id = record.meta.decl_id.replace('parameters/shader_textures/', 'parameters/');
		stored.children.push(record);
	}
	await writeFile(project, JSON.stringify(document));
	const loaded = await post('/api/ui/project-load', { path: project });
	assert.equal(path.resolve(loaded.path), project);
	const reloaded = await byUuid(slot.uuid);
	assert.equal(reloaded.decl_id, slot.decl_id);
	assert.equal(reloaded.data.param.value.Reference.uuid, input.reference.media);
	assert.deepEqual(errors, []);
	console.log(
		'PASS shader chip, folder defaults, highlighted editor, apply/undo/redo, and legacy texture link'
	);
} finally {
	try {
		await native.close();
	} finally {
		await vite?.close();
	}
}
