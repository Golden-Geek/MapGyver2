import {
	appState,
	extensionViews,
	openExtensionView,
	type UiNodeDto,
	type WorkbenchSession
} from 'golden_ui';
import { getPanelById, showPanel } from 'golden_ui/store/ui-panels';
import { mediaIconKind } from '../icons/media-kind';
import { mediaIcons } from '../icons/tree';
import type { MediaKind } from './generated/MediaKind';

import openEditorIcon from '../icons/open-editor.svg';
export { openEditorIcon };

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

export const sceneEditor = editor('ParticleSystem', 'scene-editor', 'sceneEditor', '3D Editor');

const editorsByKind: Partial<Record<MediaKind, ReturnType<typeof editor>>> = mediaEditors;

export function extensionEditor(session: WorkbenchSession, node: UiNodeDto) {
	if (node.node_type !== 'mapgyver.media') return;
	const children = node.children.map((id) => session.getNodeData(id));
	const parameters = children.find(
		(child) => child?.decl_id === 'parameters' && child.node_type === 'folder'
	);
	const isSettings = (child: UiNodeDto | null) =>
		child?.decl_id === 'extension_settings' && child.authored_type;
	const target =
		parameters?.children.map((id) => session.getNodeData(id)).find(isSettings) ??
		children.find(isSettings);
	if (!target) return;
	const views = extensionViews(session).filter((view) => view.target === target.authored_type);
	const view = views.find((item) => item.category === '3D') ?? views[0];
	if (view) return { target, view, views };
}

export function mediaEditorsFor(session: WorkbenchSession, node: UiNodeDto) {
	const actions: { label: string; panelId: string; icon: string }[] = [];
	if (
		node.node_type === 'mapgyver.media' &&
		node.children.some((id) => session.getNodeData(id)?.node_type === 'golden.timeline.sequence')
	) {
		actions.push(mediaEditors.Sequence);
	}
	const extension = extensionEditor(session, node);
	if (extension) {
		if (extension.view.category === '3D') actions.push(sceneEditor);
		for (const view of extension.views) {
			if (view.category === '3D') continue;
			actions.push({ label: `Open ${view.label}`, panelId: view.id, icon: openEditorIcon });
		}
	} else if (!actions.length) {
		const kind = mediaIconKind(node, (id) => session.getNodeData(id));
		const editor = kind && editorsByKind[kind];
		if (editor) actions.push(editor);
	}
	return actions;
}

export function openMediaEditor(session: WorkbenchSession, node: UiNodeDto, panelId: string) {
	const current = session.getNodeData(node.node_id);
	if (appState.session !== session || current?.uuid !== node.uuid) return;
	if (!mediaEditorsFor(session, current).some((editor) => editor.panelId === panelId)) return;
	if (panelId === mediaEditors.Sequence.panelId) {
		session.selectNode(current.node_id);
		openPanel(mediaEditors.Sequence);
		return;
	}
	const extension = extensionEditor(session, current);
	if (extension) {
		session.selectNode(current.node_id);
		if (panelId === sceneEditor.panelId) openPanel(sceneEditor);
		else {
			const view = extension.views.find((item) => item.id === panelId);
			if (view) openExtensionView(session, view, extension.target);
		}
		return;
	}
	const kind = mediaIconKind(current, (id) => session.getNodeData(id));
	const editor = kind && editorsByKind[kind];
	if (!editor) return;
	if (session.selectedNodeId !== current.node_id) session.selectNode(current.node_id);
	openPanel(editor);
}
function openPanel({ panelId, panelType }: typeof sceneEditor) {
	const panel = getPanelById(panelId);
	if (panel) {
		panel.setActive();
	} else {
		showPanel({
			panelId,
			panelType,
			position: { referencePanelId: 'screen-warp', direction: 'within' }
		});
	}
}
