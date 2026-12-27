import type { UiNodeDto } from 'golden_ui';
import type { MediaKind } from '../media/generated/MediaKind';

type ReadNode = (id: number) => UiNodeDto | null | undefined;

function mediaParameter(node: UiNodeDto, name: string, read: ReadNode) {
	const parameters = node.children.find((id) => read(id)?.decl_id === 'parameters');
	const leaf =
		parameters === undefined
			? undefined
			: read(parameters)?.children.find((id) => read(id)?.decl_id === `parameters/${name}`);
	const data = leaf === undefined ? undefined : read(leaf)?.data;
	return data?.kind === 'parameter' ? data.param.value : null;
}

/** Read the declared immutable kind for presentation; authored domain behavior stays backend-owned. */
export function mediaIconKind(node: UiNodeDto, read: ReadNode): MediaKind | null {
	if (node.node_type === 'mapgyver.media.reference') return 'Reference';
	if (node.node_type !== 'mapgyver.media') return null;
	const value = mediaParameter(node, 'media_kind', read);
	if (value?.kind !== 'enum') return null;
	const kind = value.value;
	return [
		'Picture',
		'Video',
		'Shader',
		'ParticleSystem',
		'Web',
		'KinectV2',
		'Webcam',
		'SolidColor',
		'Extension',
		'Text',
		'SharedTexture',
		'Ndi',
		'Omt',
		'Composition',
		'Matrix',
		'Sequence'
	].includes(kind)
		? (kind as MediaKind)
		: null;
}

export function extensionMediaIcon(node: UiNodeDto, read: ReadNode, manager?: UiNodeDto) {
	const source = mediaParameter(node, 'extension_source', read);
	if (source?.kind !== 'str' || !source.value) return;
	const type = `blueprint::extensions::${source.value}`;
	return manager?.creatable_user_items?.find((item) => item.node_type === type)?.icon;
}
