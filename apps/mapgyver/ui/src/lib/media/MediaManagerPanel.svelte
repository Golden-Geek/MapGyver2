<script lang="ts">
	import {
		appState,
		FileDropFeedback,
		ManagerListPanel,
		type CustomDropDestination,
		type FileDropDestination,
		type PanelProps,
		type PanelState,
		type UiNodeDto
	} from 'golden_ui';
	import { isMediaTreeNode, canRenderMediaTreeChildren } from './tree';
	import MediaTreeActions from './MediaTreeActions.svelte';
	import { invokeMediaEdit } from './operations';
	import { mediaFileDrop } from './file-drop';
	import { provideMediaActivity } from './activity.svelte';
	import { loadLibraryShader, matchesShaderDrag, readShaderDrop } from '../shader/library';
	let props: PanelProps = $props();
	let area: HTMLElement | undefined = $state();
	let visible = $state(false);
	$effect(() => props.panelApi.observeVisibility((next) => (visible = next)));
	provideMediaActivity(() => visible);
	export const setPanelState = (_next: PanelState) => {};
	const selectedFolder = $derived.by(() => {
		const session = appState.session;
		const node =
			session?.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId);
		return node?.node_type === 'mapgyver.media.folder' ? node : null;
	});

	const outlinerRow = (element: Element) =>
		element.closest<HTMLElement>('.outliner-item-content[data-node-id]');

	function canRenderChildren(node: UiNodeDto) {
		const session = appState.session;
		const parent = session?.graph.state.parentById.get(node.node_id);
		return canRenderMediaTreeChildren(
			node,
			(id) => session?.getNodeData(id),
			parent == null ? null : session?.getNodeData(parent)
		);
	}

	function fileDestination(element: Element): FileDropDestination | null {
		const session = appState.session;
		if (!area || !session) return null;
		const row = outlinerRow(element);
		const node = row ? session.getNodeData(Number(row.dataset.nodeId)) : null;
		const folder = node?.node_type === 'mapgyver.media.folder';
		const replace = node?.node_type === 'mapgyver.media';
		if (row && !folder && !replace) return null;
		return mediaFileDrop(
			{
				bounds: row ?? area,
				label: replace
					? `Replace file in ${node.meta.label}`
					: folder
						? `Import into ${node.meta.label}`
						: 'Import Media',
				action: replace ? 'replace' : 'add'
			},
			async (path, session) => {
				await invokeMediaEdit(session, {
					kind: 'DropMediaFile',
					path,
					target: node?.uuid ?? null
				});
			}
		);
	}

	function shaderDestination(element: Element): CustomDropDestination | null {
		const session = appState.session;
		if (
			!area ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession
		)
			return null;
		const row = outlinerRow(element);
		const folder = row ? session.getNodeData(Number(row.dataset.nodeId)) : null;
		if (row && folder?.node_type !== 'mapgyver.media.folder') return null;
		const generation = session.snapshotGeneration;
		return {
			bounds: row ?? area,
			label: folder ? `Import into ${folder.meta.label}` : 'Import Shader',
			action: 'add',
			async drop(event, signal) {
				const selection = readShaderDrop(event);
				if (!selection) return;
				const shader = await loadLibraryShader(selection);
				if (
					signal.aborted ||
					appState.session !== session ||
					session.snapshotGeneration !== generation ||
					session.status !== 'connected' ||
					session.loading.visible ||
					session.hasActiveEditSession
				)
					return;
				await invokeMediaEdit(session, {
					kind: 'ImportLibraryShader',
					shader,
					folder: folder?.uuid ?? null
				});
			}
		};
	}
	const shaderDrop = { matches: matchesShaderDrag, resolve: shaderDestination };
</script>

<section
	class="manager"
	bind:this={area}
	aria-label={props.title ?? 'Medias'}
	data-panel-id={props.panelId}>
	<ManagerListPanel
		managerNodeType="mapgyver.media.manager"
		addTargetNode={selectedFolder}
		searchPlaceholder="Search media…"
		emptyMessage="No media"
		addButtonTitle="Create media or folder"
		createDisabled={appState.session?.status !== 'connected' ||
			appState.session.loading.visible ||
			appState.session.hasActiveEditSession}
		isTreeNode={isMediaTreeNode}
		nodeSourceDraggable={(node) =>
			['mapgyver.media', 'mapgyver.media.reference'].includes(node.node_type)}
		canRenderNodeChildren={canRenderChildren}
		canCreateNodeChildren={(node) => node.node_type === 'mapgyver.media.folder'}
		rowSupplementComponent={MediaTreeActions} />
	<FileDropFeedback {area} resolve={fileDestination} custom={shaderDrop} />
</section>

<style>
	.manager {
		position: relative;
		height: 100%;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.manager :global(.manager-list-panel) {
		flex: 1;
		min-height: 0;
	}
</style>
