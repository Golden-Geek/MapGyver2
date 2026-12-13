import {
	appState,
	provideExtensionPanelFrames,
	provideExtensionPanelInputs,
	provideExtensionPanelViews,
	type UiNodeDto,
	type WorkbenchSession
} from 'golden_ui';
import { extensionPanelRequest } from 'golden_ui/extensions/panel';
import type { MediaExtensionEditor } from './generated/MediaExtensionEditor';
import type { MediaExtensionMenuContribution } from './generated/MediaExtensionMenuContribution';
import { channelParameter, mediaChannels } from './hierarchy';
import type { PreviewSource } from '../preview/generated/PreviewSource';
import { invokeMediaEdit } from './operations';
import ComputeViewport from './ComputeViewport.svelte';

let catalog = $state.raw<{
	session: WorkbenchSession;
	editors: ReadonlyMap<string, MediaExtensionEditor>;
	menus: readonly MediaExtensionMenuContribution[];
}>();

export function loadExtensionEditors(session: WorkbenchSession) {
	let active = true;
	void invokeMediaEdit(session, { kind: 'InspectExtensionEditors' }).then(
		(result) => {
			if (active && result.kind === 'ExtensionEditors')
				catalog = {
					session,
					editors: new Map(result.editors.map((editor) => [editor.extension_type, editor])),
					menus: result.menus
				};
		},
		() => {}
	);
	return () => {
		active = false;
		if (catalog?.session === session) catalog = undefined;
	};
}

export function extensionMediaMenus(session: WorkbenchSession) {
	return catalog?.session === session ? catalog.menus : [];
}

export function extensionMenuTarget(session: WorkbenchSession, type: string, collection: string) {
	if (session.status !== 'connected' || session.loading.visible || session.hasActiveEditSession)
		return;
	const parents = session.graph.state.parentById;
	let owner = session.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId);
	while (owner && owner.node_type !== 'mapgyver.media') {
		const parent = parents.get(owner.node_id);
		owner = parent == null ? null : session.getNodeData(parent);
	}
	if (!owner || extensionMediaType(session, owner) !== type) return;
	let node = extensionMediaSettings(session, owner);
	if (!node?.extension?.available) return;
	let path = '';
	for (const segment of collection.split('/')) {
		path = path ? `${path}/${segment}` : segment;
		node = node?.children
			.map((id) => session.getNodeData(id))
			.find((child) => child?.decl_id === path);
	}
	return node?.children.length ? owner.uuid : undefined;
}

export function provideMediaExtensionFrames() {
	provideExtensionPanelInputs(async ({ session, panel, target, name, bytes }) => {
		const media = extensionEditorMedia(session, target);
		if (!media || !extensionViewport(session, target, panel.id))
			throw new Error('Compute input is unavailable for this panel');
		await session.invokeAppOperation(
			{
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'write-compute-input',
				payload: { media: media.uuid, name, bytes: Array.from(bytes) }
			},
			undefined,
			{ activity: 'background' }
		);
	});
	provideExtensionPanelViews((panel, target) => {
		const session = appState.session;
		const viewport = session && target && extensionViewport(session, target, panel.id);
		return viewport
			? { component: ComputeViewport, embedPackage: viewport.embed_panel != null }
			: undefined;
	});
	provideExtensionPanelFrames(async ({ session, panel, target, after, signal }) => {
		const parents = session.graph.state.parentById;
		const parameters = parents.get(target.node_id);
		const owner = parameters == null ? undefined : parents.get(parameters);
		const media = owner == null ? undefined : session.getNodeData(owner);
		if (!media || extensionMediaSettings(session, media)?.node_id !== target.node_id) return null;
		if (extensionViewport(session, target, panel.id)) return null;
		const editor = extensionEditorFor(session, media);
		if (editor?.request.panelType !== extensionPanelRequest(panel.id).panelType) return null;
		const [channel] = mediaChannels(media, (id) => session.getNodeData(id));
		const kind = channelParameter(session, channel, 'source_kind');
		if (!channel || kind?.kind !== 'enum' || kind.value !== 'Extension') return null;
		const source: PreviewSource = {
			kind: 'Channel',
			reference: { media: media.uuid, channel: channel.uuid }
		};
		return (
			(await session.client.browserPreview?.(
				{ source: JSON.stringify(source), quality: 'high', after: after ?? null, refresh: false },
				signal
			)) ?? null
		);
	});
}

export function extensionViewport(session: WorkbenchSession, target: UiNodeDto, panel?: string) {
	const media = extensionEditorMedia(session, target);
	if (!media || catalog?.session !== session || !target.extension?.available) return;
	const type = extensionMediaType(session, media);
	const editor = type ? catalog.editors.get(type) : undefined;
	if (editor?.node_type === target.extension.type_id && (!panel || editor.panel_id === panel))
		return editor.viewport;
}

export function extensionEditorMedia(session: WorkbenchSession, target: UiNodeDto) {
	const parents = session.graph.state.parentById;
	const parameters = parents.get(target.node_id);
	const owner = parameters == null ? undefined : parents.get(parameters);
	const media = owner == null ? undefined : session.getNodeData(owner);
	return media && extensionMediaSettings(session, media)?.node_id === target.node_id ? media : null;
}

export function extensionEditorFor(session: WorkbenchSession, media: UiNodeDto) {
	if (catalog?.session !== session) return;
	const settings = extensionMediaSettings(session, media);
	if (!settings?.extension?.available) return;
	const type = extensionMediaType(session, media);
	const editor = type ? catalog.editors.get(type) : undefined;
	if (editor?.node_type !== settings.extension.type_id) return;
	const request = {
		...extensionPanelRequest(editor.panel_id, settings.uuid),
		title: `${editor.label} Â· ${media.meta.label}`
	};
	return {
		request,
		panelId: `${request.panelType}:${settings.uuid}`,
		panelType: request.panelType,
		label: `Open ${editor.label}`
	};
}

function extensionMediaSettings(session: WorkbenchSession, media: UiNodeDto) {
	return extensionMediaParameters(session, media)
		?.children.map((id) => session.getNodeData(id))
		.find((child) => child?.decl_id === 'parameters/extension_settings');
}

function extensionMediaParameters(session: WorkbenchSession, media: UiNodeDto) {
	if (media.node_type !== 'mapgyver.media') return;
	return media.children
		.map((id) => session.getNodeData(id))
		.find((child) => child?.decl_id === 'parameters');
}

export function extensionMediaType(session: WorkbenchSession, media: UiNodeDto) {
	const parameters = extensionMediaParameters(session, media);
	const type = parameters?.children
		.map((id) => session.getNodeData(id))
		.find((child) => child?.decl_id === 'parameters/extension_type');
	const value = type?.data.kind === 'parameter' ? type.data.param.value : null;
	return value?.kind === 'str' && value.value ? value.value : undefined;
}

export function extensionMediaIcon(session: WorkbenchSession, media: UiNodeDto) {
	const type = extensionMediaType(session, media);
	if (!type) return;
	const root = session.graph.state.rootId;
	const manager =
		root == null
			? undefined
			: session
					.getNodeData(root)
					?.children.map((id) => session.getNodeData(id))
					.find((child) => child?.node_type === 'mapgyver.media.manager');
	return manager?.creatable_user_items?.find(
		(item) => item.node_type === `mapgyver.media.extension:${type}`
	)?.icon;
}
