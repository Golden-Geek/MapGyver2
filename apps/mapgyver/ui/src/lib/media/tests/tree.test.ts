import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { UiNodeDto } from 'golden_ui';
import { isMediaTreeNode, canRenderMediaTreeChildren } from '../tree.ts';

test('media manager admits media and folders, with channels only bridging visible children', () => {
	for (const type of ['mapgyver.media', 'mapgyver.media.reference', 'mapgyver.media.folder'])
		assert(isMediaTreeNode({ node_type: type } as UiNodeDto), type);
	for (const type of [
		'parameter',
		'folder',
		'mapgyver.composition.placement',
		'mapgyver.matrix.layer',
		'mapgyver.matrix.group',
		'mapgyver.matrix.cell',
		'mapgyver.matrix.column',
		'mapgyver.matrix.column_group'
	]) {
		const node = { node_type: type } as UiNodeDto;
		assert.equal(isMediaTreeNode(node), false, type);
		assert.equal(
			canRenderMediaTreeChildren(node, () => undefined),
			false,
			type
		);
	}
	const channel = { node_type: 'mapgyver.media.channel' } as UiNodeDto;
	assert.equal(isMediaTreeNode(channel), false);
	assert.equal(
		canRenderMediaTreeChildren(channel, () => undefined),
		true
	);
});

test('Matrix is a leaf in Medias without hiding other media hierarchies', () => {
	const root = { node_type: 'mapgyver.media', children: [1, 3] } as UiNodeDto;
	for (const [kind, expected] of [
		['Matrix', false],
		['Composition', true]
	] as const) {
		const nodes = new Map<number, UiNodeDto>([
			[1, { decl_id: 'parameters', children: [2] } as UiNodeDto],
			[
				2,
				{
					decl_id: 'parameters/media_kind',
					data: { kind: 'parameter', param: { value: { kind: 'enum', value: kind } } }
				} as UiNodeDto
			]
		]);
		assert.equal(
			canRenderMediaTreeChildren(root, (id) => nodes.get(id)),
			expected,
			kind
		);
	}
});
