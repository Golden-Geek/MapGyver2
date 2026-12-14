import { buildCreatableItemMenu, type WorkbenchSession } from 'golden_ui';

export function mediaManagerNode(session: WorkbenchSession | null | undefined) {
	const graph = session?.graph.state;
	if (graph?.rootId == null) return undefined;
	return graph.childrenById
		.get(graph.rootId)
		?.map((id) => graph.nodesById.get(id))
		.find((node) => node?.node_type === 'mapgyver.media.manager');
}

export function buildOwnedMediaAddMenu(
	session: WorkbenchSession | null | undefined,
	create: (mediaType: string) => void | Promise<void>
) {
	const catalog = mediaManagerNode(session)?.creatable_user_items ?? [];
	return buildCreatableItemMenu(
		catalog.filter(
			(item) => item.item_kind === 'mapgyver.media' || item.item_kind === 'mapgyver.media.reference'
		),
		(item) => create(item.node_type)
	);
}
