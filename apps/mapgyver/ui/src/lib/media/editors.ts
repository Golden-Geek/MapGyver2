import {
	appState,
	extensionViews,
	openExtensionView,
	type ExtensionPanelResolver,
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

export const sceneEditor = editor('ParticleSystem', 'scene-editor', 'sceneEditor', 'Spatial Editor');

type ExtensionView = ReturnType<typeof extensionViews>[number];

export function isSpatialView(view: ExtensionView) {
	return view.hostPanel
		? view.hostPanel === 'mapgyver:spatial-editor'
		: view.category === '3D';
}

export const resolveExtensionPanel: ExtensionPanelResolver = (view, target) => {
	if (!isSpatialView(view)) return;
	return {
		panelType: sceneEditor.panelType,
		panelId: view.hostPanel ? `${sceneEditor.panelId}:${view.id}` : sceneEditor.panelId,
		title: view.label,
		params: { editor: view.id, targetUuid: target?.uuid ?? null },
		position: { referencePanelId: 'screen-warp', direction: 'within' }
	};
};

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
	const spatialView = views.find(isSpatialView);
	const view = spatialView ?? views[0];
	if (view) return { target, view, views, spatialView };
}

export function mediaEditorsFor(session: WorkbenchSession, node: UiNodeDto) {
	const actions: { label: string; panelId: string; icon: string; rowIcon?: string }[] = [];
	if (
		node.node_type === 'mapgyver.media' &&
		node.children.some((id) => session.getNodeData(id)?.node_type === 'golden.timeline.sequence')
	) {
		actions.push(mediaEditors.Sequence);
	}
	const extension = extensionEditor(session, node);
	if (extension) {
		for (const view of extension.views) {
			actions.push({
				label: `Open ${view.label}`,
				panelId: view.id,
				icon: view.icon ?? openEditorIcon,
				rowIcon: view.icon
			});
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
		const view = extension.views.find((item) => item.id === panelId);
		if (!view) return;
		const panel = resolveExtensionPanel(view, extension.target);
		if (panel) showPanel(panel);
		else openExtensionView(session, view, extension.target);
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
