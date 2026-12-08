import type { UiNodeDto } from 'golden_ui';
import { ASSET_NODE_TYPE } from './generated/constants.ts';

const structuralTypes = [
	'mapgyver.matrix.layer',
	'mapgyver.matrix.group',
	'mapgyver.matrix.column',
	'mapgyver.matrix.column_group',
	'mapgyver.matrix.cell'
];

export const isMediaTreeNode = (node: UiNodeDto | null): node is UiNodeDto =>
	!!node &&
	[
		'mapgyver.media.reference',
		'mapgyver.media',
		'mapgyver.media.folder',
		ASSET_NODE_TYPE,
		...structuralTypes
	].includes(node.node_type);

/** Channels bridge the real Matrix hierarchy; Parameters and placement metadata stay hidden. */
export const canRenderMediaTreeChildren = (node: UiNodeDto): boolean =>
	[
		'mapgyver.media.folder',
		'mapgyver.media',
		'mapgyver.media.channels',
		'mapgyver.media.channel',
		'mapgyver.media.reference.output',
		...structuralTypes
	].includes(node.node_type);
