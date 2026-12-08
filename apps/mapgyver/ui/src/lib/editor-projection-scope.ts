import type { UiNodeDto } from 'golden_ui';
import type { GraphState } from 'golden_ui/store/graph.svelte';
import { editorHistoryMatches, type EditorReadHost } from 'golden_ui/store/editor-read-queue';

export interface ScopedEditorHost extends EditorReadHost {
	readonly graph?: { readonly state: GraphState };
	readonly historyBusy?: boolean;
}

type DependsOn = (node: UiNodeDto) => boolean;

/** A history receipt can outrun the editor read without changing its inputs. Compare only
 * changed paths in Golden's published graph, using both ancestries for removals and moves. */
export function editorProjectionMatches(
	host: ScopedEditorHost,
	history: unknown,
	accepted: GraphState | undefined,
	owner: string,
	dependsOn: DependsOn
) {
	const live = host.graph?.state;
	if (live && (live.requiresResync || !live.nodesById.getByUuid(owner))) return false;
	if (editorHistoryMatches(host, history)) return true;
	if (!live || !accepted) return false;
	const belongs = (graph: GraphState, start: number) => {
		let id: number | undefined = start;
		for (let depth = 0; id !== undefined && depth < 256; depth++) {
			if (graph.nodesById.get(id)?.uuid === owner) return true;
			id = graph.parentById.get(id);
		}
		return id !== undefined;
	};
	const relevant = (graph: GraphState, id: number) => {
		const node = graph.nodesById.get(id);
		return !!node && dependsOn(node) && belongs(graph, id);
	};
	let changed = false;
	live.nodesById.forEachChange(accepted.nodesById, (id) => {
		if (changed || (!relevant(live, id) && !relevant(accepted, id))) return;
		const before = accepted.nodesById.get(id);
		const after = live.nodesById.get(id);
		changed =
			before?.uuid !== after?.uuid ||
			before?.node_type !== after?.node_type ||
			before?.meta.enabled !== after?.meta.enabled ||
			before?.meta.label !== after?.meta.label;
	});
	live.paramsById.forEachChange(accepted.paramsById, (id) => {
		if (changed || Object.is(live.paramsById.get(id)?.value, accepted.paramsById.get(id)?.value))
			return;
		changed = relevant(live, id) || relevant(accepted, id);
	});
	live.childrenById.forEachChange(accepted.childrenById, (id) => {
		if (changed || (!belongs(live, id) && !belongs(accepted, id))) return;
		const before =
			accepted.childrenById.get(id)?.filter((child) => relevant(accepted, child)) ?? [];
		const after = live.childrenById.get(id)?.filter((child) => relevant(live, child)) ?? [];
		changed =
			before.length !== after.length || before.some((child, index) => child !== after[index]);
	});
	return !changed;
}
