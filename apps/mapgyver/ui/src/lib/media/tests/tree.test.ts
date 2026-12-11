import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { UiNodeDto } from 'golden_ui';
import {
	isMediaTreeNode,
	canRenderMediaTreeChildren,
	fxManagerType,
	mediaFxManager
} from '../tree.ts';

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

test('Matrix internals remain hidden while Matrix FX are traversable', () => {
	const root = { node_type: 'mapgyver.media', children: [1, 3] } as UiNodeDto;
	const channels = { node_type: 'mapgyver.media.channels' } as UiNodeDto;
	const fx = { node_type: fxManagerType, children: [4, 5] } as UiNodeDto;
	const builtin = { node_type: 'mapgyver.media.fx.brightness' } as UiNodeDto;
	const custom = { node_type: 'mapgyver.media' } as UiNodeDto;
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
			],
			[3, fx],
			[4, builtin],
			[5, custom]
		]);
		const read = (id: number) => nodes.get(id);
		assert.equal(mediaFxManager(root, read), fx);
		assert.equal(canRenderMediaTreeChildren(channels, read, root), expected, kind);
		assert.equal(canRenderMediaTreeChildren(root, read), true);
		assert.equal(canRenderMediaTreeChildren(fx, read, root), true);
		assert.equal(isMediaTreeNode(fx), false);
		assert.equal(isMediaTreeNode(builtin), true);
		assert.equal(isMediaTreeNode(custom), true);
		assert.equal(canRenderMediaTreeChildren(custom, read, fx), false);
	}
});
