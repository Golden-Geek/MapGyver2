import assert from 'node:assert/strict';
import test from 'node:test';
import type { GraphState } from 'golden_ui/store/graph.svelte';
import { VersionedNodeMap } from 'golden_ui/store/graph-index';
import { editorProjectionMatches } from '../ui/src/lib/editor-projection-scope.ts';

const node = (uuid: string, decl_id: string) => ({
	uuid,
	decl_id,
	node_type: 'fixture',
	meta: { enabled: true, label: uuid }
});

const withUuidLookup = <T extends { uuid: string }>(map: VersionedNodeMap<T>) =>
	Object.assign(map, {
		getByUuid: (uuid: string) => [...map.values()].find((node) => node.uuid === uuid)
	});

function graphs() {
	const base = {
		rootId: 1,
		requiresResync: false,
		nodesById: withUuidLookup(
			new VersionedNodeMap([
				[1, node('root', 'root')],
				[2, node('screen', 'screen')],
				[3, node('matrix', 'matrix')],
				[4, node('surface-a', 'surface')],
				[5, node('surface-b', 'surface')],
				[6, node('crop', 'geometry')],
				[7, node('opacity', 'presentation')],
				[8, node('scope', 'choice')]
			])
		),
		parentById: new VersionedNodeMap([
			[2, 1],
			[3, 1],
			[4, 2],
			[5, 2],
			[6, 4],
			[7, 4],
			[8, 3]
		]),
		childrenById: new VersionedNodeMap([
			[1, [2, 3]],
			[2, [4, 5]],
			[3, [8]],
			[4, [6, 7]]
		]),
		paramsById: new VersionedNodeMap([
			[6, { value: 0 }],
			[7, { value: 1 }],
			[8, { value: 'Previous' }]
		])
	};
	const live = {
		...base,
		nodesById: withUuidLookup(base.nodesById.fork()),
		parentById: base.parentById.fork(),
		childrenById: base.childrenById.fork(),
		paramsById: base.paramsById.fork()
	};
	const matches = () =>
		editorProjectionMatches(
			{
				graph: { state: live as unknown as GraphState },
				currentHistoryStateId: 2,
				status: 'connected',
				snapshotGeneration: 1,
				loading: { visible: false }
			},
			1,
			base as unknown as GraphState,
			'screen',
			(node) => ['screen', 'surface', 'geometry'].includes(node.decl_id)
		);
	return { live, matches };
}

test('a late read does not lock the editor after foreign or presentation-only changes', () => {
	const { live, matches } = graphs();
	live.paramsById.set(8, { value: 'Current' });
	live.paramsById.set(7, { value: 0.5 });
	assert(matches());
	live.paramsById.set(6, { value: 0.1 });
	assert(!matches(), 'an actual crop change still requires fresh geometry');
});

test('moves, removals and reordered children keep the geometry fence', () => {
	const { live, matches } = graphs();
	live.childrenById.set(2, [5, 4]);
	assert(!matches(), 'a different Surface order is a different projection');
	live.childrenById.set(2, [4, 5]);
	assert(matches(), 'the original order does not invalidate the projection');
	live.childrenById.set(2, [4]);
	live.childrenById.set(3, [8, 5]);
	live.parentById.set(5, 3);
	assert(!matches(), 'the old parent loses a Surface even when it still exists');
	live.nodesById.delete(2);
	assert(!matches(), 'a missing editor owner cannot accept input');
});
