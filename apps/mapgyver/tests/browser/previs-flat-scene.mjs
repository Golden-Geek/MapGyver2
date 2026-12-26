import assert from 'node:assert/strict';
import { join } from 'node:path';
import { openInstalledMedia } from './installed-media.mjs';
import { manualScene } from './previs-evaluation-scenes.mjs';

const [output, archive] = process.argv.slice(2);
assert(output && archive, 'Pass a fresh output directory and the packed Previs archive');
const host = await openInstalledMedia([{ name: 'previs', archive }]);
const { native, root, session, post, intent, set, refresh, node, child } = host;
const fps = 60;
const side = 8;
const spacing = 0.85;

try {
	await session();
	const {
		reference: { media }
	} = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::studio.previs:source',
			label: '64-part grid'
		}
	});
	await refresh();
	const timeline = child(node(media), 'timeline');
	await set(child(timeline, 'fps'), { Int: fps });
	await set(child(timeline, 'duration_ms'), { Float: 4000 });
	const propose = (request) =>
		native.page.evaluate(
			({ media, request }) =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|media_proposal', {
					media,
					request
				}),
			{ media, request }
		);
	const begin = await propose({ kind: 'begin' });
	const parts = Array.from({ length: side * side }, (_, index) => {
		const x = index % side;
		const z = Math.floor(index / side);
		return {
			label: 'Part ' + (index + 1),
			shape: 'box',
			size: [0.55, 0.38, 0.55],
			color: (x + z) % 2 ? [0.76, 0.43, 0.11, 1] : [0.35, 0.54, 0.81, 1],
			position: x
				? [x * spacing, 0, 0]
				: [(-(side - 1) * spacing) / 2, 0.45, (z - (side - 1) / 2) * spacing],
			...(x && { parent: 'Part ' + (index - x + 1) })
		};
	});
	const draft = manualScene(
		{
			id: 'Grid root',
			parts,
			tracks: [
				{
					label: 'Part 1',
					property: 'rotation',
					startS: 0,
					endS: 4,
					from: [0, 0, 0],
					to: [0, 65, 0]
				}
			],
			camera: { eye: [7.6, 7, -11.2], target: [0, 0.5, 0], fov: 40 }
		},
		begin.snapshot,
		fps
	);
	const { review } = await propose({ kind: 'preview', session: begin.session, ...draft });
	const inspected = await propose({ kind: 'inspect', review });
	assert(inspected.canApply, JSON.stringify(inspected.diff.diagnostics));
	assert.equal(
		inspected.after.items.filter(({ parent }) => parent?.fields[0] === 'surfaces').length,
		side * side
	);
	assert.deepEqual(await propose({ kind: 'apply', review }), { applied: true });
	assert((await post('project-save', { path: join(root, 'Grid.mapgyver') })).ok);
} finally {
	await native.close();
}
