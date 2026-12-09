<script lang="ts">
	import { appState, type PanelProps, type PanelState, type UiNodeDto } from 'golden_ui';
	import { onMount, untrack } from 'svelte';
	import EmptyMediaEditor from '../media/EmptyMediaEditor.svelte';
	import SequenceEditor from './SequenceEditor.svelte';
	let props: PanelProps = $props();
	const panelTitle = (value: string) => (value === 'Timeline' ? 'Sequence Editor' : value);
	let title = $state(untrack(() => panelTitle(props.title)));
	onMount(() => {
		if (props.title === 'Timeline') props.panelApi.setTitle(title);
	});
	export const setPanelState = (next: PanelState) => {
		title = panelTitle(next.title);
	};
	const session = $derived(appState.session);
	let lastSequence = $state<string | null>(null);
	const selectedSequence = $derived.by(() => {
		if (!session || session.selectedNodeId == null) return null;
		let node: UiNodeDto | null = session.getNodeData(session.selectedNodeId);
		while (node) {
			if (node.node_type === 'golden.timeline.sequence') return node;
			if (node.node_type === 'mapgyver.media') {
				const child = node.children
					.map((id) => session?.getNodeData(id))
					.find((n) => n?.node_type === 'golden.timeline.sequence');
				if (child) return child;
			}
			const parent = session.graph.state.parentById.get(node.node_id);
			node = parent == null ? null : session.getNodeData(parent);
		}
		return null;
	});
	$effect(() => {
		if (selectedSequence) lastSequence = selectedSequence.uuid;
	});
	const sequence = $derived(
		selectedSequence ??
			(lastSequence && session ? session.graph.state.nodesById.getByUuid(lastSequence) : null)
	);
</script>

<section class="workbench-editor" aria-label={title} data-panel-id={props.panelId}>
	{#if sequence && session}
		{#key sequence.uuid}
			<SequenceEditor {sequence} {session} />
		{/key}
	{:else}
		<EmptyMediaEditor kind="Sequence" message="Select a Sequence Media to open its editor." />
	{/if}
</section>
