<script lang="ts">
	import { ManagerListPanel, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import { forceIcon } from '../icons/particle';
	import { fieldForceType, particleFolderType } from './scene';

	let { session, scene }: { session: WorkbenchSession; scene: UiNodeDto } = $props();
	const isTreeNode = (node: UiNodeDto | null): node is UiNodeDto =>
		!!node && node.node_type.startsWith('mapgyver.particle.');
	const isGroup = (node: UiNodeDto) =>
		node.node_type === 'mapgyver.particle.emitter_group' ||
		node.node_type === 'mapgyver.particle.force_group';
	const isFolder = (node: UiNodeDto) => node.node_type === particleFolderType;
	const selectedFolder = $derived.by(() => {
		let id = session.selectedNodeId;
		let folder: UiNodeDto | null = null;
		while (id != null && id !== scene.node_id) {
			const node = session.getNodeData(id);
			if (node && isFolder(node)) folder ??= node;
			id = session.graph.state.parentById.get(id) ?? null;
		}
		return id === scene.node_id ? folder : null;
	});
	const items = $derived(
		scene.creatable_user_items?.map((item) =>
			item.node_type === fieldForceType ? { ...item, icon: forceIcon(item.item_kind) } : item
		)
	);
</script>

<aside class="outliner" aria-label="Particle outliner">
	<ManagerListPanel
		managerNode={scene}
		addTargetNode={selectedFolder}
		addItems={items}
		searchPlaceholder="Search scene…"
		addButtonTitle="Add a particle scene object"
		createDisabled={session.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession}
		{isTreeNode}
		canRenderNodeChildren={(node) => isGroup(node) || isFolder(node)}
		canCreateNodeChildren={isFolder}
		nodeDraggable={(node) => node.meta.user_permissions.can_remove_and_duplicate} />
</aside>

<style>
	.outliner {
		width: clamp(10rem, 24%, 16rem);
		flex: none;
		min-height: 0;
		padding: 0.3rem;
		background: var(--gc-color-panel);
		border-right: 1px solid #8da6c326;
	}
	.outliner :global(.manager-list-search) {
		min-width: 0;
	}
</style>
