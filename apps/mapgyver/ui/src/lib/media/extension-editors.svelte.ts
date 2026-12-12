import { provideExtensionPanelFrames, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
import { extensionPanelRequest } from 'golden_ui/extensions/panel';
import type { MediaExtensionEditor } from './generated/MediaExtensionEditor';
import { channelParameter, mediaChannels } from './hierarchy';
import type { PreviewSource } from '../preview/generated/PreviewSource';
import { invokeMediaEdit } from './operations';

let catalog = $state.raw<{
	session: WorkbenchSession;
	editors: ReadonlyMap<string, MediaExtensionEditor>;
}>();

export function loadExtensionEditors(session: WorkbenchSession) {
	let active = true;
	void invokeMediaEdit(session, { kind: 'InspectExtensionEditors' }).then(
		(result) => {
			if (active && result.kind === 'ExtensionEditors')
				catalog = {
					session,
					editors: new Map(result.editors.map((editor) => [editor.extension_type, editor]))
				};
		},
		() => {}
	);
	return () => {
		active = false;
		if (catalog?.session === session) catalog = undefined;
	};
}

export function provideMediaExtensionFrames() {
	provideExtensionPanelFrames(async ({ session, panel, target, after, signal }) => {
		const owner = session.graph.state.parentById.get(target.node_id);
		const media = owner == null ? undefined : session.getNodeData(owner);
		if (media?.node_type !== 'mapgyver.media' || target.decl_id !== 'extension_settings')
			return null;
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

export function extensionEditorFor(session: WorkbenchSession, media: UiNodeDto) {
	if (catalog?.session !== session) return;
	const children = media.children.map((id) => session.getNodeData(id));
	const settings = children.find((child) => child?.decl_id === 'extension_settings');
	if (!settings?.extension?.available) return;
	const parameters = children.find((child) => child?.decl_id === 'parameters');
	const type = parameters?.children
		.map((id) => session.getNodeData(id))
		.find((child) => child?.decl_id === 'parameters/extension_type');
	const value = type?.data.kind === 'parameter' ? type.data.param.value : null;
	const editor = value?.kind === 'str' ? catalog.editors.get(value.value) : undefined;
	if (editor?.node_type !== settings.extension.type_id) return;
	const request = {
		...extensionPanelRequest(editor.panel_id, settings.uuid),
		title: `${editor.label} · ${media.meta.label}`
	};
	return {
		request,
		panelId: `${request.panelType}:${settings.uuid}`,
		panelType: request.panelType,
		label: `Open ${editor.label}`
	};
}
