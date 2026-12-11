import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { clearMatrixScene } from './matrix-scene.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const native = await openNativeEditor();
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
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
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function intent(intent) {
	const ack = await post('/api/ui/intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const edit = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
async function fxManager(reference) {
	const nodes = await graph();
	const owner = nodes.find((node) => node.uuid === reference.media);
	const fx = nodes.find((node) => owner.children.includes(node.node_id) && node.decl_id === 'fx');
	assert.equal(fx.node_type, 'mapgyver.media.fx');
	return fx;
}
async function readEffects(manager) {
	const nodes = await graph();
	const fx = nodes.find((node) => node.uuid === manager.uuid);
	return fx.children.map((id) => {
		const media = nodes.find((node) => node.node_id === id);
		const channel = nodes.find(
			(node) =>
				nodes.some(
					(container) =>
						media.children.includes(container.node_id) &&
						container.decl_id === 'channels' &&
						container.children.includes(node.node_id)
				) && node.node_type === 'mapgyver.media.channel'
		);
		return { reference: { media: media.uuid, channel: channel.uuid }, id };
	});
}
const shader = (expression) => `void main() {
	vec4 c = texture(iChannel0, vec2(0.5));
	vec2 inputSize = vec2(textureSize(iChannel0, 0));
	if (any(notEqual(inputSize, iResolution.xy))) {
		fragColor = vec4(1, 0, 1, 1);
	} else {
		fragColor = ${expression};
	}
}`;
const green = [0, 255, 0, 255];
const blue = [0, 0, 255, 255];
const red = [255, 0, 0, 255];
const yellow = [255, 255, 0, 255];
const selectTab = (name) =>
	page
		.getByRole('tab')
		.filter({ hasText: new RegExp(`^${name}$`) })
		.click();

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference: parent } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'FX source'
	});
	const configure = (reference, source) => edit({ kind: 'ConfigureChannel', reference, source });
	await configure(parent, { kind: 'SolidColor', rgba: [1, 0, 0, 1] });
	const resize = (media, width, height) =>
		edit({
			kind: 'ConfigureMediaResolution',
			media,
			size: { kind: 'Fixed', extent: { width, height } }
		});
	await resize(parent.media, 48, 32);
	const { reference: secondChannel } = await edit({
		kind: 'AddChannel',
		media: parent.media,
		label: 'Second source'
	});
	await configure(secondChannel, { kind: 'SolidColor', rgba: [0, 1, 0, 1] });
	const { reference: existingShader } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Route green to blue'
	});
	await resize(existingShader.media, 12, 8);
	const configureShader = (reference, code, texture0 = null) =>
		configure(reference, {
			kind: 'Shader',
			format: 'GLSL',
			input: { kind: 'Embedded', code },
			textures: [texture0, null, null, null]
		});
	await configureShader(
		existingShader,
		shader('iResolution.x == 60.0 ? vec4(1, 1, 0, 1) : vec4(c.r, 0, c.g, c.a)'),
		secondChannel.channel
	);

	await selectTab('Medias');
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'FX source', exact: true }).click();
	const fx = await fxManager(parent);
	const section = page.locator(`.node-inspector[data-node-id="${fx.node_id}"]`);
	await section.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Custom Shader', exact: true }).click();
	await section.getByRole('button', { name: 'Remove effect', exact: true }).waitFor();
	assert.equal(
		await section.getByRole('button', { name: 'Inspect effect', exact: true }).count(),
		0
	);
	assert.equal(await section.getByRole('button', { name: 'Copy Shader Media into FX' }).count(), 0);
	const [first] = await readEffects(fx);
	await configureShader(first.reference, shader('vec4(c.b, c.r, c.g, c.a)'));
	const sourceShader = (await graph()).find((node) => node.uuid === existingShader.media);
	await intent({
		kind: 'duplicateNode',
		source: sourceShader.node_id,
		new_parent: fx.node_id,
		new_prev_sibling: first.id
	});
	const [, second] = await readEffects(fx);
	assert.notEqual(second.reference.media, existingShader.media);

	const observer = await createPreviewOutputObserver(post, native.directory, page);
	const output = await observer.demand(parent);
	async function pixels(phase, rgba) {
		await delay(600);
		await observer.observePixels(phase, rgba);
	}
	await pixels('effects run in authored order and inherit 48 x 32', blue);
	await observer.demand(secondChannel, output);
	await pixels('another channel runs the same media FX stack', [0, 0, 0, 255]);
	await observer.demand(first.reference, output);
	await pixels('first stage is independently routable', green);
	await observer.demand(parent, output);

	const firstRow = section.locator(`.node-inspector[data-node-id="${first.id}"]`);
	await firstRow.getByRole('button', { name: 'Move effect down', exact: true }).click();
	await pixels('reordering changes the result', green);
	await intent({ kind: 'undo' });
	await pixels('undo restores the effect order', blue);
	await intent({ kind: 'redo' });
	await pixels('redo reapplies the effect order', green);
	await intent({ kind: 'undo' });
	await intent({ kind: 'patchMeta', node: first.id, patch: { enabled: false } });
	await pixels('disabled effect is bypassed', red);
	await intent({ kind: 'patchMeta', node: first.id, patch: { enabled: true } });
	await resize(parent.media, 60, 40);
	await pixels('both stages follow a changed parent resolution', yellow);

	const project = path.join(native.directory, 'Media FX.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	await intent({ kind: 'removeNode', node: second.id });
	await pixels('removing an effect publishes the preceding stage', green);
	assert.equal(path.resolve((await post('/api/ui/project-load', { path: project })).path), project);
	await pixels('effects and their order survive project reload', yellow);

	const create = async (media_kind, label) =>
		(await edit({ kind: 'CreateMedia', media_kind, label })).reference;
	const raw = await create('SolidColor', 'Matrix FX source');
	await configure(raw, { kind: 'SolidColor', rgba: [1, 0, 0, 1] });
	await resize(raw.media, 96, 64);
	const matrix = await create('Matrix', 'Matrix FX');
	await clearMatrixScene(edit, matrix.media);
	await resize(matrix.media, 96, 64);
	const matrixEdit = (value) => edit({ kind: 'Matrix', media: matrix.media, edit: value });
	const {
		items: [item]
	} = await matrixEdit({ kind: 'AddLayers', parent: null, count: 1 });
	await matrixEdit({
		kind: 'ConfigureLayer',
		layer: item.id,
		settings: {
			position: [0, 0],
			size: { width: 96, height: 64 }
		}
	});
	await matrixEdit({
		kind: 'ConfigureItem',
		item,
		settings: { opacity: 1, blend: 'Normal', enabled: true, expose_channel: true }
	});
	const {
		columns: [column]
	} = await matrixEdit({ kind: 'AddColumns', count: 1 });
	await matrixEdit({ kind: 'SetCells', assignments: [{ layer: item.id, column, source: raw }] });
	const { snapshot } = await matrixEdit({ kind: 'Inspect' });
	const layer = snapshot.items[0].channel;
	const matrixFx = await fxManager(matrix);
	await intent({
		kind: 'createUserItem',
		parent: matrixFx.node_id,
		node_type: 'mapgyver.media.fx.shader'
	});
	const [effect] = await readEffects(matrixFx);
	await configureShader(effect.reference, shader('vec4(c.b, c.r, c.g, c.a)'));
	await matrixEdit({ kind: 'LaunchColumn', column, mode: 'Cut' });
	await observer.demand(matrix, output);
	await pixels('Matrix Final receives the stack once', green);
	await observer.demand(layer, output);
	await pixels('exposed Matrix Layer receives the same stack', green);
	assert.deepEqual(errors, []);
	console.log(JSON.stringify({ observations: observer.observations }));
} finally {
	await native.close();
}
