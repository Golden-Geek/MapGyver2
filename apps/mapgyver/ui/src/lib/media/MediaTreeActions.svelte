<script lang="ts">
	import { appState, IconButton, type UiNodeDto } from 'golden_ui';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
	import frameIcon from 'golden_ui/style/icons/viewport/frame.svg';
	import { openParticleEditor, sceneOf } from '../particle/scene';
	let { node }: { node: UiNodeDto } = $props();
	const session = $derived(appState.session);
</script>

{#if node.node_type === 'mapgyver.media.folder'}
	<NodeAddButton
		{node}
		disabled={appState.session?.status !== 'connected' ||
			appState.session.loading.visible ||
			appState.session.hasActiveEditSession} />
{:else if session && sceneOf(session, node)}
	<IconButton
		icon={frameIcon}
		label="Open Particle Editor"
		onclick={(event) => {
			event.stopPropagation();
			if (session) openParticleEditor(session, node);
		}} />
{/if}
