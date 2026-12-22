import assert from 'node:assert/strict';
import test from 'node:test';
import { clipRows, groupTiming } from '../../../ui/src/lib/timeline/clip-layout.ts';

function scene() {
	const field = (decl_id, value, kind = 'enum') => ({
		decl_id,
		data: { kind: 'parameter', param: { value: { kind, value } } }
	});
	const settings = { children: [field('tracks', 'All'), field('parts', 'Full')] };
	const controls = {
		layers: ['tracks'],
		blocks: ['parts'],
		layerModes: [{ by: 'all', value: 'All', label: 'One' }],
		blockModes: [{ by: 'all', value: 'Full' }]
	};
	const action = (uuid, start, length) => ({
		node: { uuid, meta: { enabled: true }, children: [field('follow_cues', true, 'bool')] },
		timing: { start, length, offset: 50, fadeIn: 100, fadeOut: 50 }
	});
	const layer = (node_id, blocks) => ({
		node: {
			node_id,
			uuid: 'layer' + node_id,
			node_type: 'golden.timeline.clips',
			meta: { enabled: true }
		},
		parent: 0,
		blocks
	});
	const rows = [
		layer(1, [action('a', 1000, 1000), action('b', 2000, 500)]),
		layer(2, [action('c', 1000, 400), action('d', 1600, 900)])
	];
	const locked = new Set();
	const read = (detail = false) =>
		clipRows(rows, [], { settings: 'root', layout: controls }, detail, {
			children: (n) => n.children,
			find: () => settings,
			locked: (id) => locked.has(id)
		});
	return { read, rows, locked, controls };
}

test('group moves and resizes use shared frame coordinates without mutating sources', () => {
	const { read, rows } = scene();
	const saved = structuredClone(rows);
	const [block] = read().rows[0].blocks;
	assert.equal(block.members.length, 4);
	const transformed = (handle, changes) =>
		groupTiming(block, handle, { ...block.timing, ...changes }, 60).map((a) => a.timing);
	const moved = transformed('move', { start: 1500 });
	assert.deepEqual(
		moved.map((a) => a.start),
		[1500, 2500, 1500, 2100]
	);
	const [a, b, c, d] = transformed('right', { length: 3000 });
	assert.equal(a.start + a.length, b.start);
	assert.equal(b.start + b.length, d.start + d.length);
	assert.equal(c.offset, 100);
	assert.equal(d.fadeIn, 200);
	const left = transformed('left', { start: 1750, length: 750 });
	assert.equal(left[0].start, 1750);
	assert.equal(left[1].start + left[1].length, 2500);
	assert.throws(() => transformed('right', { length: 1000 / 60 }), /one frame/);
	assert.deepEqual(rows, saved);
});

test('group fades affect only the outer edges and respect short members', () => {
	const block = scene().read().rows[0].blocks[0];
	for (const [handle, expected] of [
		['fadeIn', [900, 100, 400, 100]],
		['fadeOut', [50, 500, 50, 900]]
	]) {
		const edits = groupTiming(block, handle, { ...block.timing, [handle]: 900 }, 60);
		assert.deepEqual(
			edits.map((e) => e.timing[handle]),
			expected
		);
	}
});

test('folding respects parent boundaries, locks, enabled state and follow cues', () => {
	const { read, rows, locked } = scene();
	rows[1].parent = 5;
	assert.equal(read().rows.length, 2);
	rows[1].parent = 0;
	locked.add(1);
	assert.equal(read().rows.length, 2);
	assert.equal(read().conflicts.size, 1);
	locked.clear();
	rows[0].blocks[0].node.meta.enabled = false;
	assert.equal(read().rows[0].blocks.length, 4);
	rows[0].blocks[0].node.meta.enabled = true;
	rows[0].blocks[0].node.children[0].data.param.value.value = false;
	assert.equal(read().conflicts.size, 1);
	assert.equal(read(true).conflicts.size, 0);
	assert.equal(read(true).rows.length, 2);
});

test('overlapping actions get separate hit areas and adjacent actions reuse slots', () => {
	const { read, controls } = scene();
	controls.blockModes[0].by = 'source';
	const [row] = read().rows;
	assert.equal(row.slots, 2);
	assert.deepEqual(
		row.blocks.map((b) => b.slot),
		[0, 1, 1, 0]
	);
});
