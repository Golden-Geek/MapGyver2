<script lang="ts">
	import { untrack } from 'svelte';
	import { chooseNewMediaSource, chooseSourceEvent } from '../lib/media/choose-source';
	import { channelsType, visibleChannel } from '../lib/media/hierarchy';
	import {
		appState,
		MainWindow,
		useApplicationHost,
		provideExtensionViewportBackground,
		provideExtensionViewTools,
		registerNodeInspector,
		registerNodeInspectorMatcher,
		registerActionIcon,
		type PanelComponent,
		type PanelMenuOverrides,
		type PanelSpawnRequest,
		type UserPanelDefinitionMap
	} from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import { BrowserPreviewQuality } from 'golden_video_ui';
	import explorerIcon from 'golden_ui/style/icons/node/folder.svg';
	import { usePreview } from '../lib/preview/context.svelte';
	import MediaManagerPanel from '../lib/media/MediaManagerPanel.svelte';
	import GenerationDialog from '../lib/media/GenerationDialog.svelte';
	import ProposalTools from '../lib/media/ProposalTools.svelte';
	import MapGyverFileExplorer from '../lib/media/MapGyverFileExplorer.svelte';
	import { provideThumbnailSize } from '../lib/media/thumbnail-size.svelte';
	import { isBuiltinFx, isTextEffect } from '../lib/media/tree';
	import ChannelsInspector from '../lib/media/ChannelsInspector.svelte';
	import MediaPreviewPanel from '../lib/media/MediaPreviewPanel.svelte';
	import CanvasSourceViewport from '../lib/media/CanvasSourceViewport.svelte';
	import WebInteractionPanel from '../lib/media/WebInteractionPanel.svelte';
	import ShaderEditorPanel from '../lib/shader/ShaderEditorPanel.svelte';
	import ShaderLibraryPanel from '../lib/shader/ShaderLibraryPanel.svelte';
	import shaderIcon from 'golden_ui/style/icons/node/script.svg';
	import ScreenManagerPanel from '../lib/screens/ScreenManagerPanel.svelte';
	import ScreenWarpPanel from '../lib/screens/ScreenWarpPanel.svelte';
	import SurfaceSourcePanel from '../lib/screens/SurfaceSourcePanel.svelte';
	import CompositionPanel from '../lib/spatial/SpatialPanel.svelte';
	import MatrixPanel from '../lib/matrix/MatrixPanel.svelte';
	import SequenceEditorPanel from '../lib/timeline/SequenceEditorPanel.svelte';
	import GeometryTrackInspector from '../lib/timeline/GeometryTrackInspector.svelte';
	import { resolveExtensionPanel, sceneEditor } from '../lib/media/editors';
	import ParticleEditorPanel from '../lib/particle/ParticleEditorPanel.svelte';
	import DomainInspector from '../lib/DomainInspector.svelte';
	import VideoRuntimeFooter from '../lib/runtime/VideoRuntimeFooter.svelte';
	import { provideVideoStatus } from '../lib/runtime/context.svelte';
	import { registerParameterVisibility } from '../lib/parameter-visibility';
	import { registerSenderAdornment } from '../lib/media/sender-adornment';
	import { registerMediaTargetPicker } from '../lib/media/target-picker';
	import { ASSET_NODE_TYPE } from '../lib/media/generated/constants';
	import { registerMatrixContextMenu } from '../lib/matrix/context-menu';
	import { registerMatrixPresetLinkDrop } from '../lib/matrix/preset-link-drag';
	import { registerMediaContextMenus } from '../lib/media/context-menu';
	import { mediaEditors } from '../lib/media/editors';
	import { registerCompositionContextMenu } from '../lib/composition/context-menu';
	import removeIcon from 'golden_ui/style/icons/panels/close.svg';
	import '../lib/workbench.css';
	import { treeIcons, panelIcons } from '../lib/icons/tree';
	import { provideDocumentSelection } from '../lib/selection.svelte';
	import { provideRecorder, recorderTrackType } from '../lib/recording/state.svelte';
	import RecorderPanel from '../lib/recording/RecorderPanel.svelte';
	import RecorderToolbar from '../lib/recording/RecorderToolbar.svelte';
	import MediaExportDialog from '../lib/recording/MediaExportDialog.svelte';
	const host = useApplicationHost(),
		preview = usePreview();
	provideDocumentSelection();
	provideExtensionViewTools(ProposalTools);
	provideExtensionViewportBackground((_view, target) => {
		if (target.decl_id === 'extension_settings' && target.authored_type)
			return CanvasSourceViewport;
	});
	provideThumbnailSize();
	const recorder = provideRecorder();
	provideVideoStatus();
	registerParameterVisibility();
	registerSenderAdornment();
	registerMediaTargetPicker();
	registerMatrixContextMenu();
	registerMatrixPresetLinkDrop();
	registerMediaContextMenus(recorder.openExport, () => recorder.canExport);
	registerCompositionContextMenu();
	registerActionIcon('remove', removeIcon);
	registerNodeInspectorMatcher(
		'mapgyver.geometry-track',
		(node) => {
			if (node.user_item_kind !== 'golden.extension.row') return false;
			const graph = appState.session?.graph.state;
			let parent = node.node_id;
			for (let depth = 0; graph && depth < 3; depth++) {
				const id = graph.parentById.get(parent);
				if (id === undefined) return false;
				if (graph.nodesById.get(id)?.node_type === 'golden.timeline.clip') return true;
				parent = id;
			}
			return false;
		},
		{ component: GeometryTrackInspector }
	);
	registerNodeInspectorMatcher(
		'mapgyver.derived.channels',
		(node) => {
			if (node.node_type !== channelsType) return false;
			const session = appState.session;
			const owner = session?.graph.state.parentById.get(node.node_id);
			return (
				owner != null &&
				session
					?.getNodeData(owner)
					?.children.some((id) =>
						['golden.timeline.sequence', 'mapgyver.particle.scene'].includes(
							session.getNodeData(id)?.node_type ?? ''
						)
					) === true
			);
		},
		{ component: ChannelsInspector }
	);
	registerNodeInspectorMatcher(
		'mapgyver.ordinary.channels',
		(node) => node.node_type === channelsType,
		{
			childFilter: (node) => visibleChannel(node, appState.session)
		}
	);
	for (const type of ['mapgyver.sequence.media_layer', 'golden.timeline.group'])
		registerNodeInspector(type, { childFilter: (child) => child.decl_id !== 'channel_output' });
	let lastSourceRequest: { session: typeof appState.session; sequence: number } | null = null;
	$effect(() => {
		const session = appState.session;
		const sequence = session?.getCustomEventSequence(chooseSourceEvent) ?? 0;
		const media = session?.getCustomEventPayload<string>(chooseSourceEvent);
		if (lastSourceRequest?.session === session && lastSourceRequest.sequence === sequence) return;
		lastSourceRequest = { session, sequence };
		if (!session || !media || !sequence) return;
		untrack(() => {
			// A catalog create is also available to OSCQuery and other sessions. Only
			// the workbench with a local create in flight should open a native dialog.
			if (session.userActionCurrentLabel?.startsWith('Creating '))
				void chooseNewMediaSource(session, media);
		});
	});
	// Medias is a container. Its children are already presented in the Medias panel.
	registerNodeInspector('mapgyver.media.manager', { childFilter: () => false });
	registerNodeInspectorMatcher('mapgyver.media.fx.builtin', isBuiltinFx, {
		component: DomainInspector
	});
	registerNodeInspectorMatcher('mapgyver.media.text_effect', isTextEffect, {
		component: DomainInspector
	});
	registerNodeInspectorMatcher(
		'mapgyver.media.fx.colors',
		(node) => {
			if (node.node_type !== 'folder' || node.decl_id !== 'colors') return false;
			const session = appState.session;
			const parent = session?.graph.state.parentById.get(node.node_id);
			return (
				parent != null && session?.getNodeData(parent)?.node_type === 'mapgyver.media.fx.color_key'
			);
		},
		{ component: DomainInspector }
	);
	registerNodeInspector('mapgyver.recorder', {
		childFilter: (child) => child.node_type !== recorderTrackType
	});
	for (const type of [
		'mapgyver.media',
		'mapgyver.media.fx',
		'mapgyver.media.reference',
		'mapgyver.media.channel',
		ASSET_NODE_TYPE,
		'mapgyver.media.folder',
		'mapgyver.screen',
		'mapgyver.surface',
		'mapgyver.matrix.column',
		'mapgyver.matrix.cell',
		'mapgyver.app_control'
	])
		registerNodeInspector(type, { component: DomainInspector });
	for (const type of ['mapgyver.matrix.layer', 'mapgyver.matrix.group'])
		registerNodeInspector(type, { childFilter: (child) => child.decl_id === 'parameters' });
	registerNodeInspector('mapgyver.matrix.column_group', {
		childFilter: (child) => child.decl_id === 'parameters' || child.decl_id === 'app_control'
	});
	const { Composition, Matrix, ParticleSystem, Sequence, Shader, Web } = mediaEditors;
	const mediaEditorPanel = (
		{ title, icon }: (typeof mediaEditors)[keyof typeof mediaEditors],
		component: PanelComponent
	) => ({ title, icon, component, category: 'Media Editors' });
	const userPanels: UserPanelDefinitionMap = {
		mediaManager: { title: 'Medias', icon: panelIcons.media, component: MediaManagerPanel },
		mediaPreview: { title: 'Media Preview', icon: panelIcons.media, component: MediaPreviewPanel },
		[Web.panelType]: mediaEditorPanel(Web, WebInteractionPanel),
		[Shader.panelType]: mediaEditorPanel(Shader, ShaderEditorPanel),
		screenManager: { title: 'Screens', icon: panelIcons.screen, component: ScreenManagerPanel },
		recorder: { title: 'Recorder', icon: panelIcons.recorder, component: RecorderPanel },
		screenWarp: { title: 'Screen Warping', icon: panelIcons.screen, component: ScreenWarpPanel },
		surfaceSource: {
			title: 'Surface Source',
			icon: panelIcons.surface,
			component: SurfaceSourcePanel
		},
		[Composition.panelType]: mediaEditorPanel(Composition, CompositionPanel),
		[Matrix.panelType]: mediaEditorPanel(Matrix, MatrixPanel),
		[Sequence.panelType]: mediaEditorPanel(Sequence, SequenceEditorPanel),
		[sceneEditor.panelType]: mediaEditorPanel(sceneEditor, ParticleEditorPanel),
		[ParticleSystem.panelType]: mediaEditorPanel(ParticleSystem, ParticleEditorPanel),
		...(hasDesktopHost()
			? {
					fileExplorer: {
						title: 'File Explorer',
						icon: explorerIcon,
						component: MapGyverFileExplorer
					},
					shaderLibrary: {
						title: 'Shader Library',
						icon: shaderIcon,
						component: ShaderLibraryPanel
					}
				}
			: {})
	};
	const panelMenu = {
		logger: { category: 'General' },
		warnings: { category: 'General' },
		dashboard: { category: 'General' },
		inspector: { category: 'Edition / Inspection' },
		outliner: { category: 'Edition / Inspection' },
		fileExplorer: { category: 'Edition / Inspection' },
		textEditor: { category: 'Edition / Inspection' },
		shaderLibrary: { category: 'Edition / Inspection' },
		[sceneEditor.panelType]: { hidden: true },
		screenManager: { category: 'Output' },
		screenWarp: { category: 'Output' },
		surfaceSource: { category: 'Output', title: 'Surface Editor' },
		recorder: { category: 'Output' },
		mediaManager: { category: 'Media' },
		mediaPreview: { category: 'Media' },
		presetManager: { category: 'Presets', title: 'Preset' },
		presetMatrix: { category: 'Presets' }
	} satisfies PanelMenuOverrides;
	const width = typeof window === 'undefined' ? 0 : window.innerWidth;
	const height = typeof window === 'undefined' ? 0 : window.innerHeight;
	const recorderSplitHeight = height * 0.615;
	const desktop = hasDesktopHost();
	const initialPanels: PanelSpawnRequest[] = [
		// Create the three columns before splitting them vertically.
		{
			panelId: 'media-manager',
			panelType: 'mediaManager',
			required: true
		},
		{
			panelId: 'screen-warp',
			panelType: 'screenWarp',
			required: true,
			initialWidth: width * 0.81,
			position: { referencePanelId: 'media-manager', direction: 'right' }
		},
		{
			panelId: 'inspector',
			panelType: 'inspector',
			initialWidth: width * 0.282,
			position: { referencePanelId: 'screen-warp', direction: 'right' }
		},
		...(desktop
			? [
					{
						panelId: 'file-explorer',
						panelType: 'fileExplorer',
						inactive: true,
						position: { referencePanelId: 'media-manager', direction: 'within' as const }
					},
					{
						panelId: 'shader-library',
						panelType: 'shaderLibrary',
						initialHeight: recorderSplitHeight,
						position: { referencePanelId: 'media-manager', direction: 'below' as const }
					}
				]
			: []),
		{
			panelId: 'recorder',
			panelType: 'recorder',
			initialHeight: desktop ? undefined : recorderSplitHeight,
			position: desktop
				? { referencePanelId: 'shader-library', direction: 'within' }
				: { referencePanelId: 'media-manager', direction: 'below' }
		},
		{
			panelId: 'surface-source',
			panelType: 'surfaceSource',
			required: true,
			position: { referencePanelId: 'screen-warp', direction: 'within' }
		},
		{
			panelId: ParticleSystem.panelId,
			panelType: ParticleSystem.panelType,
			inactive: true,
			position: { referencePanelId: 'screen-warp', direction: 'within' }
		},
		{
			panelId: Matrix.panelId,
			panelType: Matrix.panelType,
			required: true,
			initialHeight: height * 0.427,
			position: { referencePanelId: 'screen-warp', direction: 'below' }
		},
		{
			panelId: Sequence.panelId,
			panelType: Sequence.panelType,
			inactive: true,
			position: { referencePanelId: Matrix.panelId, direction: 'within' }
		},
		{
			panelId: Composition.panelId,
			panelType: Composition.panelType,
			required: true,
			inactive: true,
			position: { referencePanelId: Matrix.panelId, direction: 'within' }
		},
		{
			panelId: Shader.panelId,
			panelType: Shader.panelType,
			inactive: true,
			position: { referencePanelId: Matrix.panelId, direction: 'within' }
		},
		{
			panelId: 'media-preview',
			panelType: 'mediaPreview',
			initialHeight: height * 0.289,
			position: { referencePanelId: 'inspector', direction: 'below' }
		},
		// Split off Screens last so it starts focused.
		{
			panelId: 'screen-manager',
			panelType: 'screenManager',
			required: true,
			initialHeight: height * 0.198,
			position: { referencePanelId: 'media-manager', direction: 'above' }
		}
	];
</script>

<div
	class="app"
	style:--gc-workbench-background={preview.state.transparent ? 'transparent' : undefined}>
	<MainWindow
		application={host.application}
		appIcon="/mapgyver-icon.png"
		{initialPanels}
		{userPanels}
		{panelMenu}
		{resolveExtensionPanel}
		nodeIcons={treeIcons}
		httpBaseUrl={host.endpoints.httpBaseUrl}
		wsUrl={host.endpoints.wsUrl}>
		{#snippet header()}
			<RecorderToolbar />
			{#if !hasDesktopHost()}<BrowserPreviewQuality />{/if}
		{/snippet}
		{#snippet footer()}<VideoRuntimeFooter />{/snippet}
	</MainWindow>
	<GenerationDialog />
	{#if recorder.exportSource}
		{#key recorder.exportSource.uuid}
			<MediaExportDialog source={recorder.exportSource} />
		{/key}
	{/if}
</div>

<style>
	.app {
		height: 100%;
		width: 100%;
	}
</style>
