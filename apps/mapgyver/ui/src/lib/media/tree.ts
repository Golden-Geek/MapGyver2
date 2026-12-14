import type { UiNodeDto } from 'golden_ui';
import { mediaIconKind } from '../icons/media-kind.ts';
import { ASSET_NODE_TYPE } from './generated/constants.ts';

export const fxManagerType = 'mapgyver.media.fx';
export const isBuiltinFx = (node: UiNodeDto) => node.node_type.startsWith(fxManagerType + '.');
export const textEffectsType = 'mapgyver.media.text_effects';
export const isTextEffect = (node: UiNodeDto) =>
	node.node_type.startsWith('mapgyver.media.text_effect.');
export const isMediaSource = (node: UiNodeDto) =>
	node.node_type === 'mapgyver.media' || node.node_type === 'mapgyver.media.reference';

export const isMediaTreeNode = (node: UiNodeDto | null): node is UiNodeDto =>
	!!node &&
	(isBuiltinFx(node) ||
		[
			'mapgyver.media.reference',
			'mapgyver.media',
			'mapgyver.media.folder',
			ASSET_NODE_TYPE
		].includes(node.node_type));

export function mediaFxManager(
	node: UiNodeDto,
	read: (id: number) => UiNodeDto | null | undefined
) {
	for (const id of node.children) {
		const child = read(id);
		if (child?.node_type === fxManagerType) return child;
	}
	return undefined;
}

/** Channels and FX managers are hidden traversal links, not Outliner rows. */
export const canRenderMediaTreeChildren = (
	node: UiNodeDto,
	read: (id: number) => UiNodeDto | null | undefined,
	parent?: UiNodeDto | null
): boolean =>
	parent?.node_type !== fxManagerType &&
	(parent == null ||
		mediaIconKind(parent, read) !== 'Matrix' ||
		node.node_type === fxManagerType) &&
	[
		'mapgyver.media.folder',
		'mapgyver.media',
		'mapgyver.media.reference',
		'mapgyver.media.channels',
		'mapgyver.media.channel',
		'mapgyver.media.reference.output',
		fxManagerType
	].includes(node.node_type);
