import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { runColorHost } from './extension-color-host.mjs';

const [archive, invalidArchive, output] = process.argv.slice(2);
assert(
	archive && invalidArchive && output && process.env.MAPGYVER_TEST_BINARY,
	'Set MAPGYVER_TEST_BINARY and pass the valid archive, invalid-output archive and a new directory'
);
const directory = path.resolve(output);
await mkdir(directory);
const project = path.join(directory, 'drawing.mapgyver');
const packageId = 'studio.pressure-marks';
const mediaType = `blueprint::extensions::${packageId}:source`;
const black = [0, 0, 0];
const red = [255, 0, 0];
const blue = [0, 0, 255];
const hash = (data) => createHash('sha256').update(data).digest('hex');
async function enable(filename) {
	const absolute = path.resolve(filename);
	return [
		'--install-extension',
		absolute,
		'--enable-extension',
		packageId,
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
const editMedia = (payload) => ({
	kind: 'invokeAppOperation',
	namespace: 'mapgyver.media',
	operation: 'edit',
	payload
});
const points = (...samples) => samples.map(([x, y, pressure]) => ({ position: [x, y], pressure }));
function drawing(nodes) {
	const media = nodes.find((node) => node.uuid === reference.media);
	const settings = child(nodes, child(nodes, media, 'parameters'), 'extension_settings');
	assert.equal(settings.authored_type, `${packageId}:drawing`);
	const brush = child(nodes, settings, 'brush');
	const strokes = children(nodes, child(nodes, settings, 'strokes')).map((row) => ({
		id: row.uuid,
		color: child(nodes, row, 'color').data.param.value.Color,
		samples: children(nodes, child(nodes, row, 'samples')).map((point) => ({
			id: point.uuid,
			position: child(nodes, point, 'position').data.param.value.Vec2,
			pressure: child(nodes, point, 'pressure').data.param.value.Float
		}))
	}));
	return { brush, strokes };
}

const args = await enable(archive);
const invalidArgs = await enable(invalidArchive);
assert.notEqual(invalidArgs.at(-1), args.at(-1), 'the invalid-output witness must use a distinct guest');
await runColorHost(
	directory,
	'authoring',
	args,
	async ({ report, post, edit, intent, media, frame }) => {
		assert.equal(report.status.active[packageId].selection.digest, args.at(-1));
		({ reference } = await media({ kind: 'CreateMediaByType', media_type: mediaType }));
		await frame('empty drawing', reference, black);
		const append = (samples, success = true) =>
			edit(
				editMedia({
					kind: 'AppendMarkStroke',
					media: reference.media,
					samples
				}),
				success
			);
		const clear = () => edit(editMedia({ kind: 'ClearMarkStrokes', media: reference.media }));
		const first = await append(points([0.5, 0.5, 0.2]));
		await frame('light stroke center', reference, red);
		await frame('light stroke stays narrow', reference, black, [0.539, 0.5]);
		await append(points([0.5, 0.5, 0.8], [0.8, 0.6, 1.01]), false);
		const narrow = drawing(await graph(post));
		assert.equal(narrow.strokes.length, 1);
		assert.deepEqual(
			narrow.strokes[0].samples.map(({ pressure }) => pressure),
			[0.2]
		);
		const initialBrush = child(await graph(post), narrow.brush, 'color');
		const colored = await edit({
			kind: 'setParam',
			node: initialBrush.node_id,
			value: { Color: [0, 0, 1, 1] },
			behaviour: 'Append'
		});
		assert.equal(colored.history.undo_len, first.history.undo_len + 1);
		await frame('existing stroke keeps its brush', reference, red);

		const second = await append(points([0.5, 0.5, 1], [1, 0.75, 0.7]));
		assert.equal(second.history.undo_len, colored.history.undo_len + 1);
		await frame('pressure widens the new stroke', reference, blue, [0.539, 0.5]);
		await frame('edge mark clips at its original center', reference, blue, [0.995, 0.75]);
		await intent({ kind: 'undo' });
		await frame('undo stroke uncovers the first', reference, red);
		await intent({ kind: 'redo' });
		await frame('redo restores paint order', reference, blue);

		await append(
			Array.from({ length: 33 }, () => ({ position: [0.1, 0.1], pressure: 0 })),
			false
		);
		for (let index = 2; index < 16; index++) await append(points([0.15, 0.15, 0]));
		const overflow = await append(points([0.15, 0.15, 0]), false);
		assert.equal(overflow.history.undo_len, second.history.undo_len + 14);
		saved = drawing(await graph(post)).strokes;
		assert.equal(saved.length, 16);
		assert.deepEqual(
			saved[1].samples.map(({ pressure }) => pressure),
			[1, 0.7]
		);
		assert.deepEqual(
			saved.slice(0, 2).map(({ color }) => color),
			[
				[1, 0, 0, 1],
				[0, 0, 1, 1]
			]
		);
		const cleared = await clear();
		assert.equal(cleared.history.undo_len, overflow.history.undo_len + 1);
		await frame('clear all strokes', reference, black);
		assert.equal(drawing(await graph(post)).strokes.length, 0);
		await intent({ kind: 'undo' });
		savedImage = hash(await frame('undo clear', reference, blue));
		assert.deepEqual(drawing(await graph(post)).strokes, saved);
		await post('project-save', { path: project });
	}
);

await runColorHost(directory, 'without-package', [], async ({ post, edit, frame }) => {
	await post('project-load', { path: project });
	assert.deepEqual(drawing(await graph(post)).strokes, saved);
	await edit(editMedia({ kind: 'ClearMarkStrokes', media: reference.media }), false);
	await frame('drawing when its package is absent', reference, black);
});
await runColorHost(directory, 'reopened', args, async ({ post, frame }) => {
	await post('project-load', { path: project });
	assert.deepEqual(drawing(await graph(post)).strokes, saved);
	assert.equal(hash(await frame('reopened drawing', reference, blue)), savedImage);
});
await runColorHost(
	directory,
	'invalid-output',
	invalidArgs,
	async ({ report, post, frame }) => {
		assert.equal(report.status.active[packageId].selection.digest, invalidArgs.at(-1));
		await post('project-load', { path: project });
		assert.deepEqual(drawing(await graph(post)).strokes, saved);
		await frame('invalid canvas output withheld atomically', reference, black);
	}
);
console.log(JSON.stringify({ result: 'pass', package: packageId }));
