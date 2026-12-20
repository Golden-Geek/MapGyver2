import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { runColorHost } from './extension-color-host.mjs';

const [archive, invalidArchive, output, chalkArchive] = process.argv.slice(2);
assert(
	archive && invalidArchive && output && process.env.MAPGYVER_TEST_BINARY,
	'Set MAPGYVER_TEST_BINARY and pass the valid archive, invalid-output archive and a new directory'
);
const directory = path.resolve(output);
await mkdir(directory);
const project = path.join(directory, 'drawing.mapgyver');
const packageId = 'studio.pressure-marks';
const chalkId = 'studio.chalk-dots';
const black = [0, 0, 0],
	red = [255, 0, 0],
	blue = [0, 0, 255],
	green = [0, 255, 0];
const hash = (data) => createHash('sha256').update(data).digest('hex');
async function enable(filename, id) {
	const absolute = path.resolve(filename);
	return [
		'--install-extension',
		absolute,
		'--enable-extension',
		id,
		hash(await readFile(absolute))
	];
}

let reference;
let saved;
let savedImage;
const graph = async (post) => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (nodes, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
const children = (nodes, parent) =>
	(parent.children ?? []).map((id) => nodes.find((node) => node.node_id === id));
const settings = (nodes, reference) =>
	child(
		nodes,
		child(
			nodes,
			nodes.find((node) => node.uuid === reference.media),
			'parameters'
		),
		'extension_settings'
	);
const row = (parent, initial = {}) => ({
	kind: 'createUserItem',
	parent: parent.node_id,
	node_type: 'golden.extension.row',
	initial_params: Object.entries(initial).map(([decl_id, value]) => ({ decl_id, value }))
});
const set = (node, value) => ({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const create = (media, id) =>
	media({
		kind: 'CreateMediaByType',
		media_type: `blueprint::extensions::${id}:source`
	});
function drawing(nodes) {
	const root = settings(nodes, reference);
	assert.equal(root.authored_type, `${packageId}:drawing`);
	return children(nodes, child(nodes, root, 'strokes')).map((stroke) => ({
		id: stroke.uuid,
		color: child(nodes, stroke, 'color').data.param.value.Color,
		samples: children(nodes, child(nodes, stroke, 'samples')).map((point) => ({
			id: point.uuid,
			position: child(nodes, point, 'position').data.param.value.Vec2,
			pressure: child(nodes, point, 'pressure').data.param.value.Float
		}))
	}));
}

const args = await enable(archive, packageId);
const invalidArgs = await enable(invalidArchive, packageId);
const chalkArgs = chalkArchive ? await enable(chalkArchive, chalkId) : [];
assert.notEqual(
	invalidArgs.at(-1),
	args.at(-1),
	'the invalid-output witness must use a distinct guest'
);
await runColorHost(
	directory,
	'authoring',
	[...args, ...chalkArgs],
	async ({ report, post, edit, intent, media, frame }) => {
		assert.equal(report.status.active[packageId].selection.digest, args.at(-1));
		({ reference } = await create(media, packageId));
		const strokes = (nodes) => child(nodes, settings(nodes, reference), 'strokes');
		async function append(color, [x, y, pressure]) {
			await edit(row(strokes(await graph(post)), { color: { Color: color } }));
			const nodes = await graph(post);
			const stroke = children(nodes, strokes(nodes)).at(-1);
			const sample = children(nodes, child(nodes, stroke, 'samples'))[0];
			await edit(set(child(nodes, sample, 'position'), { Vec2: [x, y] }));
			await edit(set(child(nodes, sample, 'pressure'), { Float: pressure }));
		}
		await frame('empty drawing', reference, black);
		await append([1, 0, 0, 1], [0.5, 0.5, 0.2]);
		await frame('light stroke center', reference, red);
		await frame('default canvas keeps the light stroke narrow', reference, black, [0.539, 0.5]);
		const size = (size) =>
			media({ kind: 'ConfigureMediaResolution', media: reference.media, size });
		await size({ kind: 'Fixed', extent: { width: 160, height: 320 } });
		await frame('guest uses the portrait canvas extent', reference, red, [0.539, 0.5]);
		await size({ kind: 'Automatic' });
		await frame('automatic extent restores the narrow stroke', reference, black, [0.539, 0.5]);

		await append([0, 0, 1, 1], [0.5, 0.5, 1]);
		await append([0, 0, 1, 1], [1, 0.75, 0.7]);
		await frame('pressure widens the new stroke', reference, blue, [0.539, 0.5]);
		await frame('edge mark clips at its original center', reference, blue, [0.995, 0.75]);
		const nodes = await graph(post);
		const second = children(nodes, strokes(nodes))[1];
		await edit({ kind: 'removeNode', node: second.node_id });
		await frame('row removal restores the first mark', reference, red);
		await intent({ kind: 'undo' });
		await frame('undo restores the order', reference, blue);

		saved = drawing(await graph(post));
		savedImage = hash(await frame('closed editor drawing', reference, blue));
		await post('project-save', { path: project });

		if (chalkArchive) {
			assert.equal(report.status.active[chalkId].selection.digest, chalkArgs.at(-1));
			const chalk = (await create(media, chalkId)).reference;
			await frame('empty Chalk Board', chalk, black);
			let nodes = await graph(post);
			const chains = child(nodes, child(nodes, settings(nodes, chalk), 'ink'), 'chains');
			await edit(row(chains));
			nodes = await graph(post);
			const chain = children(
				nodes,
				nodes.find((node) => node.node_id === chains.node_id)
			)[0];
			const point = children(nodes, child(nodes, chain, 'dots'))[0];
			await edit(set(child(nodes, point, 'across'), { Float: 0.75 }));
			await edit(set(child(nodes, point, 'down'), { Float: 0.25 }));
			await frame(
				'Chalk Dots reads its own scalar fields and shared tint',
				chalk,
				green,
				[0.75, 0.25]
			);
			await frame('Chalk Dots preserves the declared coordinate order', chalk, black, [0.25, 0.75]);
			assert.equal(
				hash(await frame('Pressure Marks keeps its own output beside Chalk Dots', reference, blue)),
				savedImage
			);
		}
	}
);

await runColorHost(directory, 'without-package', [], async ({ post, frame }) => {
	await post('project-load', { path: project });
	assert.deepEqual(drawing(await graph(post)), saved);
	await frame('drawing when its package is absent', reference, black);
});
await runColorHost(directory, 'reopened', args, async ({ post, frame }) => {
	await post('project-load', { path: project });
	assert.deepEqual(drawing(await graph(post)), saved);
	assert.equal(hash(await frame('reopened drawing', reference, blue)), savedImage);
});
await runColorHost(directory, 'invalid-output', invalidArgs, async ({ report, post, frame }) => {
	assert.equal(report.status.active[packageId].selection.digest, invalidArgs.at(-1));
	await post('project-load', { path: project });
	assert.deepEqual(drawing(await graph(post)), saved);
	await frame('invalid canvas output withheld atomically', reference, black);
});
console.log(
	JSON.stringify({ result: 'pass', packages: chalkArchive ? [packageId, chalkId] : [packageId] })
);
