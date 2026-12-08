import type { UiNodeDto, WorkbenchSession } from 'golden_ui';

type ReadNode = (id: number) => UiNodeDto | null | undefined;

export const channelsType = 'mapgyver.media.channels';

export function mediaChannels(media: UiNodeDto | null | undefined, read: ReadNode) {
	const container = media?.children.map(read).find((child) => child?.node_type === channelsType);
	return (container?.children ?? [])
		.map(read)
		.filter((child): child is UiNodeDto => child?.node_type === 'mapgyver.media.channel');
}

export function channelOwner(session: WorkbenchSession | null | undefined, channel: UiNodeDto) {
	const parents = session?.graph.state.parentById;
	const container = parents?.get(channel.node_id);
	if (container == null || session?.getNodeData(container)?.node_type !== channelsType) return null;
	const id = parents?.get(container);
	return id == null ? null : (session?.getNodeData(id) ?? null);
}

/** The normal Inspector shows only the public Matrix outputs, matching the source picker. */
export function visibleChannel(node: UiNodeDto, session: WorkbenchSession | null | undefined) {
	if (node.node_type !== 'mapgyver.media.channel' || !session) return true;
	const parameter = (owner: UiNodeDto | undefined, field: string) => {
		const read = (id: number) => session.getNodeData(id);
		const folder = owner?.children.map(read).find((child) => child?.decl_id === 'parameters');
		const child = folder?.children
			.map(read)
			.find((child) => child?.decl_id === `parameters/${field}`);
		return child?.data.kind === 'parameter' ? child.data.param.value : null;
	};
	const kind = parameter(node, 'source_kind');
	if (kind?.kind !== 'enum' || kind.value !== 'Matrix') return true;
	const output = parameter(node, 'output_kind');
	if (output?.kind === 'enum' && output.value === 'Final') return true;
	const item = parameter(node, 'output_item');
	if (item?.kind !== 'reference') return false;
	const exposed = parameter(session.graph.state.nodesById.getByUuid(item.uuid), 'expose_channel');
	return exposed?.kind === 'bool' && exposed.value;
}
