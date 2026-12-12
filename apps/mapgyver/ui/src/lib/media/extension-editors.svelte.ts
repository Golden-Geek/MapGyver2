import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
import { extensionPanelRequest } from 'golden_ui/extensions/panel';
import type { MediaExtensionEditor } from './generated/MediaExtensionEditor';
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
