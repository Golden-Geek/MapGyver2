import type { UiNodeDto, WorkbenchSession } from 'golden_ui';

type ReadNode = (id: number) => UiNodeDto | null | undefined;

export const channelsType = 'mapgyver.media.channels';
const particleScene = 'mapgyver.particle.scene';

function particleCamera(media: UiNodeDto | null | undefined, read: ReadNode) {
	return media?.children
		.map(read)
		.find((child) => child?.node_type === particleScene)
		?.children.map(read)
		.find((child) => child?.node_type === 'mapgyver.particle.camera');
}

function roomCamera(media: UiNodeDto | null | undefined, read: ReadNode) {
	const camera = particleCamera(media, read);
	const mode = camera?.children.map(read).find((child) => child?.decl_id === 'projection');
	const value = mode?.data.kind === 'parameter' ? mode.data.param.value : null;
	return value?.kind === 'enum' && value.value === 'Room' ? camera : null;
}

export function particleOutputFaces(
	channels: UiNodeDto,
	session: WorkbenchSession | null | undefined
) {
	const read = (id: number) => session?.getNodeData(id);
	const owner = session?.graph.state.parentById.get(channels.node_id);
	const room = owner == null ? null : roomCamera(read(owner), read);
	return (room?.children.map(read).find((child) => child?.decl_id === 'room')?.children ?? [])
		.map(read)
		.filter((child): child is UiNodeDto => child?.node_type === 'mapgyver.media.channel')
		.map((output) => ({ row: output, output }));
}

export function mediaChannels(media: UiNodeDto | null | undefined, read: ReadNode) {
	const container = media?.children.map(read).find((child) => child?.node_type === channelsType);
	return (container?.children ?? [])
		.map(read)
		.filter((child): child is UiNodeDto => child?.node_type === 'mapgyver.media.channel');
}

export function channelOwner(session: WorkbenchSession | null | undefined, channel: UiNodeDto) {
	const parents = session?.graph.state.parentById;
	const container = parents?.get(channel.node_id);
	if (container == null) return null;
	if (channel.decl_id === 'channel_output' || channel.decl_id.startsWith('room/')) {
		let id = container;
		while (id != null) {
			const node = session?.getNodeData(id);
			if (node?.node_type === 'mapgyver.media') return node;
			const parent = parents?.get(id);
			if (parent == null) break;
			id = parent;
		}
		return null;
	}
	if (session?.getNodeData(container)?.node_type !== channelsType) return null;
	const id = parents?.get(container);
	return id == null ? null : (session?.getNodeData(id) ?? null);
}

export function sequenceOutputRows(
	channels: UiNodeDto,
	session: WorkbenchSession | null | undefined
) {
	const read = (id: number) => session?.getNodeData(id);
	const owner = session?.graph.state.parentById.get(channels.node_id);
	const timeline =
		owner == null
			? null
			: read(owner)
					?.children.map(read)
					.find((child) => child?.node_type === 'golden.timeline.sequence');
	const result: { row: UiNodeDto; output: UiNodeDto }[] = [];
	const pending = [...(timeline?.children ?? [])].reverse();
	while (pending.length) {
		const row = read(pending.pop()!);
		if (!row) continue;
		if (row.node_type === 'golden.timeline.group') {
			for (let i = row.children.length - 1; i >= 0; i--) pending.push(row.children[i]);
		} else if (row.node_type !== 'mapgyver.sequence.media_layer') continue;
		const children = row.children.map(read);
		const exposed = children.find((child) => child?.decl_id === 'expose_channel');
		const output = children.find((child) => child?.decl_id === 'channel_output');
		if (
			output &&
			exposed?.data.kind === 'parameter' &&
			exposed.data.param.value.kind === 'bool' &&
			exposed.data.param.value.value
		)
			result.push({ row, output });
	}
	return result;
}

export function channelParameter(
	session: WorkbenchSession,
	owner: UiNodeDto | undefined,
	field: string
) {
	const read = (id: number) => session.getNodeData(id);
	const folder = owner?.children.map(read).find((child) => child?.decl_id === 'parameters');
	const child = folder?.children
		.map(read)
		.find((child) => child?.decl_id === `parameters/${field}`);
	return child?.data.kind === 'parameter' ? child.data.param.value : null;
}

/** The normal Inspector shows only the public Matrix outputs, matching the source picker. */
export function visibleChannel(node: UiNodeDto, session: WorkbenchSession | null | undefined) {
	if (node.node_type !== 'mapgyver.media.channel' || !session) return true;
	const parameter = (owner: UiNodeDto | undefined, field: string) =>
		channelParameter(session, owner, field);
	const kind = parameter(node, 'source_kind');
	if (kind?.kind === 'enum' && kind.value === 'ParticleSystem') {
		const room = roomCamera(channelOwner(session, node), (id) => session.getNodeData(id));
		return node.decl_id.startsWith('room/') ? !!room : !room;
	}
	if (kind?.kind !== 'enum' || kind.value !== 'Matrix') return true;
	const output = parameter(node, 'output_kind');
	if (output?.kind === 'enum' && output.value === 'Final') return true;
	const item = parameter(node, 'output_item');
	if (item?.kind !== 'reference') return false;
	const exposed = parameter(session.graph.state.nodesById.getByUuid(item.uuid), 'expose_channel');
	return exposed?.kind === 'bool' && exposed.value;
}
