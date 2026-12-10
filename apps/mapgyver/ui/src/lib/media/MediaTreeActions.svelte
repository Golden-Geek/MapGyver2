<script lang="ts">
	import { appState, IconButton, type UiNodeDto } from 'golden_ui';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
	import { mediaEditorFor, openEditorIcon, openMediaEditor } from './editors';
	let { node }: { node: UiNodeDto } = $props();
	const session = $derived(appState.session);
	const editor = $derived(session && mediaEditorFor(session, node));
</script>

{#if node.node_type === 'mapgyver.media.folder'}
	<NodeAddButton
		{node}
		disabled={appState.session?.status !== 'connected' ||
			appState.session.loading.visible ||
			appState.session.hasActiveEditSession} />
{:else if editor}
	<IconButton
		icon={openEditorIcon}
		label={editor.label}
		onclick={(event) => {
			event.stopPropagation();
			if (session) openMediaEditor(session, node);
		}} />
{/if}
