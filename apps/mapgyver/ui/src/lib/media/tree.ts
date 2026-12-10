import type { UiNodeDto } from 'golden_ui';
import { mediaIconKind } from '../icons/media-kind.ts';
import { ASSET_NODE_TYPE } from './generated/constants.ts';

export const isMediaTreeNode = (node: UiNodeDto | null): node is UiNodeDto =>
	!!node &&
	['mapgyver.media.reference', 'mapgyver.media', 'mapgyver.media.folder', ASSET_NODE_TYPE].includes(
		node.node_type
	);

/** Matrix internals are authored in the editor, not in the Medias tree. */
export const canRenderMediaTreeChildren = (
	node: UiNodeDto,
	read: (id: number) => UiNodeDto | null | undefined
): boolean =>
	[
		'mapgyver.media.folder',
		'mapgyver.media',
		'mapgyver.media.channels',
		'mapgyver.media.channel',
		'mapgyver.media.reference.output'
	].includes(node.node_type) && mediaIconKind(node, read) !== 'Matrix';
