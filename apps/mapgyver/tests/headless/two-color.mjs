import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { runColorHost } from './extension-color-host.mjs';

const [archive, output] = process.argv.slice(2);
assert(
	archive && output && process.env.MAPGYVER_TEST_BINARY,
	'Set MAPGYVER_TEST_BINARY and pass the extension archive and a new output directory'
);
const filename = path.resolve(archive);
const directory = path.resolve(output);
await mkdir(directory);
const project = path.join(directory, 'generator.mapgyver');
const packageId = 'studio.two-color';
const type = `blueprint::extensions::${packageId}:source`;
const digest = createHash('sha256')
	.update(await readFile(filename))
	.digest('hex');
const install = ['--install-extension', filename];
const red = [255, 0, 0];
const purple = [188, 0, 188];
const blue = [0, 0, 255];

const byUuid = (nodes, uuid) => nodes.find((node) => node.uuid === uuid);
const child = (nodes, node, key) =>
	nodes.find(
		(entry) =>
			node.children.includes(entry.node_id) && (entry.decl_id === key || entry.node_type === key)
	);
function generator(nodes, uuid) {
	const root = byUuid(nodes, uuid);
	assert(root, uuid);
	assert.equal(root.node_type, 'mapgyver.media');
	const settings = child(nodes, child(nodes, root, 'parameters'), 'extension_settings');
	assert.equal(settings.node_type, 'folder');
	assert.equal(settings.authored_type, `${packageId}:settings`);
	assert.equal(settings.meta.can_be_disabled, false);
	const mix = child(nodes, settings, 'mix');
	assert.equal(typeof mix.data.param.value.Float, 'number');
	for (const key of ['first', 'second']) {
		assert.equal(child(nodes, settings, key).data.param.value.Color.length, 4);
	}
	const channels = child(nodes, root, 'channels');
	assert.equal(channels.children.length, 1);
	const channel = child(nodes, channels, 'mapgyver.media.channel');
	assert.equal(channel.meta.label, 'Final');
	return { root, settings, mix, reference: { media: root.uuid, channel: channel.uuid } };
}
const created = (nodes, ack) => nodes.find((node) => node.node_id === ack.created_node.node_id);
const mediaEdit = (payload) => ({
	kind: 'invokeAppOperation',
	namespace: 'mapgyver.media',
	operation: 'edit',
	payload
});
const graph = async (post) => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const verifyOwners = (nodes, entries) => {
	for (const [ownerId, mediaId] of entries) {
		const owner = byUuid(nodes, ownerId);
		assert(owner.children.includes(generator(nodes, mediaId).root.node_id));
	}
};

let reference;
let owners;
await runColorHost(
	directory,
	'enabled',
	install,
	async ({ report, post, edit, intent, media, frame }) => {
		assert.equal(report.status.active[packageId].selection.digest, digest);
		let nodes = await graph(post);
		const manager = nodes.find((node) => node.node_type === 'mapgyver.media.manager');
		const catalog = manager.creatable_user_items.find((item) => item.node_type === type);
		assert.deepEqual(catalog?.menu_path, ['Generators']);
		assert.match(catalog.icon, /^data:image\/svg\+xml;base64,/);
		const add = await edit({ kind: 'createUserItem', parent: manager.node_id, node_type: type });
		nodes = await graph(post);
		const main = generator(nodes, created(nodes, add).uuid);
		reference = main.reference;
		await frame('mix at zero', reference, red);
		const mix = (value) =>
			edit({
				kind: 'setParam',
				node: main.mix.node_id,
				value: { Float: value },
				behaviour: 'Append'
			});
		await mix(0.5);
		await frame('mix at one half', reference, purple);
		await edit({
			kind: 'setParam',
			node: child(nodes, main.settings, 'second').node_id,
			value: { Color: [0, 1, 0, 1] },
			behaviour: 'Append'
		});
		await frame('edited second color', reference, [188, 188, 0]);
		await intent({ kind: 'undo' });
		await frame('restored second color', reference, purple);
		await mix(1);
		await frame('mix at one', reference, blue);
		await mix(1.1);
		assert.equal(generator(await graph(post), reference.media).mix.data.param.value.Float, 1);
		await intent({ kind: 'undo' });
		await frame('undo mix', reference, purple);
		await intent({ kind: 'redo' });
		await frame('redo mix', reference, blue);

		await edit({ kind: 'createUserItem', parent: main.root.node_id, node_type: type }, false);
		const { folder } = await media({ kind: 'CreateFolder', label: 'Generators' });
		const folderNode = byUuid(await graph(post), folder);
		const inFolder = await edit({
			kind: 'createUserItem',
			parent: folderNode.node_id,
			node_type: type
		});
		const inFolderUuid = created(await graph(post), inFolder).uuid;
		const named = (
			await media({ kind: 'CreateMediaByType', folder, media_type: type, label: 'Named Generator' })
		).reference;
		const aliasAdded = await edit({
			kind: 'createUserItem',
			parent: folderNode.node_id,
			node_type: 'mapgyver.media.reference',
			initial_params: [
				{ decl_id: 'parameters/target', value: { Reference: { uuid: named.media } } },
				{ decl_id: 'parameters/channel', value: { Reference: { uuid: named.channel } } }
			]
		});
		nodes = await graph(post);
		const alias = created(nodes, aliasAdded);
		const referenceOutput = (nodes, root) =>
			child(nodes, child(nodes, root, 'channels'), 'mapgyver.media.reference.output').uuid;
		await frame(
			'reference routed to generator',
			{ media: alias.uuid, channel: referenceOutput(nodes, alias) },
			red
		);
		const create = async (media_kind) =>
			(await media({ kind: 'CreateMedia', media_kind })).reference;
		const composition = await create('Composition');
		const placement = await media({
			kind: 'Composition',
			reference: composition,
			edit: {
				kind: 'CreateMediaByType',
				media_type: type,
				position: { x: 120, y: 80 }
			}
		});
		const matrix = await create('Matrix');
		const matrixEdit = (edit) => media({ kind: 'Matrix', media: matrix.media, edit });
		const {
			items: [layer]
		} = await matrixEdit({ kind: 'AddLayers', parent: null, count: 1 });
		const {
			columns: [column]
		} = await matrixEdit({ kind: 'AddColumns', parent: null, count: 1 });
		const cell = await matrixEdit({
			kind: 'CreateCellMediaByType',
			layer: layer.id,
			column,
			media_type: type
		});
		const sequence = await create('Sequence');
		nodes = await graph(post);
		const timeline = child(nodes, byUuid(nodes, sequence.media), 'timeline');
		const layerAdded = await edit({
			kind: 'createUserItem',
			parent: timeline.node_id,
			node_type: 'mapgyver.sequence.media_layer'
		});
		const sequenceLayer = created(await graph(post), layerAdded).uuid;
		const block = await media({
			kind: 'CreateSequenceMedia',
			layer: sequenceLayer,
			media_type: type,
			start_ms: 125
		});
		owners = [
			[manager.uuid, reference.media],
			[folder, inFolderUuid],
			[folder, named.media],
			[composition.media, placement.instances[0].instance],
			[cell.cell, cell.media],
			[block.block, block.media]
		];
		verifyOwners(await graph(post), owners);
		await intent({ kind: 'undo' });
		assert(!byUuid(await graph(post), block.block));
		await intent({ kind: 'redo' });
		verifyOwners(await graph(post), owners);

		await edit({
			kind: 'duplicateNode',
			source: main.root.node_id,
			new_parent: folderNode.node_id
		});
		nodes = await graph(post);
		const originalChildren = [inFolderUuid, named.media, alias.uuid];
		const copiedRoot = nodes.find(
			(node) =>
				byUuid(nodes, folder).children.includes(node.node_id) &&
				!originalChildren.includes(node.uuid)
		);
		const copied = generator(nodes, copiedRoot.uuid);
		assert.notEqual(copied.reference.channel, reference.channel);
		await frame('duplicated settings', copied.reference, blue);
		await media({ kind: 'RemoveMedia', media: copied.reference.media });
		assert(!byUuid(await graph(post), copied.reference.media));
		await intent({ kind: 'undo' });
		assert.deepEqual(generator(await graph(post), copied.reference.media).reference, copied.reference);
		await frame('undo delete', copied.reference, blue);
		await intent({ kind: 'redo' });
		assert(!byUuid(await graph(post), copied.reference.media));
		await edit({ kind: 'duplicateNode', source: folderNode.node_id, new_parent: manager.node_id });
		nodes = await graph(post);
		const copiedFolder = nodes.find(
			(node) => node.node_type === 'mapgyver.media.folder' && node.uuid !== folder
		);
		const copiedNamed = nodes.find(
			(node) =>
				copiedFolder.children.includes(node.node_id) && node.meta.label === 'Named Generator'
		);
		const copiedAlias = child(nodes, copiedFolder, 'mapgyver.media.reference');
		const copiedParameters = child(nodes, copiedAlias, 'parameters');
		assert.equal(
			child(nodes, copiedParameters, 'parameters/target').data.param.value.Reference.uuid,
			copiedNamed.uuid
		);
		assert.equal(
			child(nodes, copiedParameters, 'parameters/channel').data.param.value.Reference.uuid,
			generator(nodes, copiedNamed.uuid).reference.channel
		);
		await frame(
			'duplicate remapped the route',
			{ media: copiedAlias.uuid, channel: referenceOutput(nodes, copiedAlias) },
			red
		);

		const { script } = await media({ kind: 'CreateScript', label: 'Generator factory' });
		const scriptNode = byUuid(await graph(post), script).node_id;
		const { config } = await post('script-state', { node: scriptNode });
		await post('script-config', {
			node: scriptNode,
			config: {
				...config,
				source: {
					kind: 'inline',
					text: `function init() {
				local.createMedia("generator", "${type}", "From Script");
				local.createCompositionMedia("owned-generator", "${composition.media}", "${composition.channel}", "${type}", "Owned From Script", 120, 80);
			}`
				}
			},
			force_reload: true
		});
		const deadline = Date.now() + 5000;
		let scripted;
		let ownedScripted;
		for (;;) {
			nodes = await graph(post);
			scripted = nodes.find((node) => node.meta.label === 'From Script');
			ownedScripted = nodes.find((node) => node.meta.label === 'Owned From Script');
			if (scripted && ownedScripted) break;
			assert(Date.now() < deadline, 'Named script media factory timed out');
			await delay(40);
		}
		owners.push([composition.media, ownedScripted.uuid]);
		verifyOwners(nodes, owners);
		await frame('script factory', generator(nodes, scripted.uuid).reference, red);
		await media({ kind: 'RemoveMedia', media: scripted.uuid });
		await intent({ kind: 'removeNode', node: scriptNode });
		await post('project-save', { path: project });
	}
);
await runColorHost(directory, 'missing', [], async ({ post, edit, frame }) => {
	await post('project-load', { path: project });
	const nodes = await graph(post);
	verifyOwners(nodes, owners);
	const manager = nodes.find((node) => node.node_type === 'mapgyver.media.manager');
	await edit(mediaEdit({ kind: 'CreateMediaByType', media_type: type }), false);
	await edit({ kind: 'createUserItem', parent: manager.node_id, node_type: type }, false);
	await frame('unavailable package output', reference, [0, 0, 0]);
});
await runColorHost(directory, 'restored', install, async ({ post, frame }) => {
	await post('project-load', { path: project });
	verifyOwners(await graph(post), owners);
	await frame('reopened generator', reference, blue);
});
console.log(JSON.stringify({ result: 'pass', package: packageId }));
