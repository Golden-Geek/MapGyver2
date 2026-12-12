import { appState, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
import { getPanelById, showPanel } from 'golden_ui/store/ui-panels';
import { mediaIconKind } from '../icons/media-kind';
import { mediaIcons } from '../icons/tree';
import type { MediaKind } from './generated/MediaKind';
import { extensionEditorFor } from './extension-editors.svelte';

export { default as openEditorIcon } from '../icons/open-editor.svg';

type EditorKind = 'Composition' | 'Matrix' | 'ParticleSystem' | 'Sequence' | 'Shader' | 'Web';

function editor(kind: EditorKind, panelId: string, panelType: string, title: string) {
	return { panelId, panelType, title, label: `Open ${title}`, icon: mediaIcons[kind] };
}

export const mediaEditors = {
	Composition: editor('Composition', 'composition', 'composition', 'Composition'),
	Matrix: editor('Matrix', 'matrix', 'matrix', 'Matrix'),
	ParticleSystem: editor('ParticleSystem', 'particle-editor', 'particleEditor', 'Particle Editor'),
	Sequence: editor('Sequence', 'timeline', 'timeline', 'Sequence Editor'),
	Shader: editor('Shader', 'shader-editor', 'shaderEditor', 'Shader Editor'),
	Web: editor('Web', 'web-interaction', 'webInteraction', 'Web Interaction')
};

const editorsByKind: Partial<Record<MediaKind, ReturnType<typeof editor>>> = mediaEditors;

export function mediaEditorFor(session: WorkbenchSession, node: UiNodeDto) {
	const kind = mediaIconKind(node, (id) => session.getNodeData(id));
	return kind === 'Extension'
		? extensionEditorFor(session, node)
		: kind
			? editorsByKind[kind]
			: undefined;
}

export function openMediaEditor(session: WorkbenchSession, node: UiNodeDto) {
	const current = session.getNodeData(node.node_id);
	if (appState.session !== session || current?.uuid !== node.uuid) return;
	const editor = mediaEditorFor(session, current);
	if (!editor) return;
	if (session.selectedNodeId !== current.node_id) session.selectNode(current.node_id);
	const { panelId, panelType } = editor;
	const panel = getPanelById(panelId);
	const extension = 'request' in editor ? editor.request : undefined;
	if (panel) {
		if (extension?.title) panel.setTitle(extension.title);
		panel.setActive();
	} else {
		showPanel({
			...extension,
			panelId,
			panelType,
			position: { referencePanelId: 'screen-warp', direction: 'within' }
		});
	}
}
