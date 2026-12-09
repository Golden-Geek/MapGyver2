<script lang="ts">
	import {
		appState,
		readPanelPersistedState,
		writePanelPersistedState,
		type PanelProps,
		type PanelState,
		type UiNodeDto
	} from 'golden_ui';
	import { onMount, untrack } from 'svelte';
	import EmptyMediaEditor from '../media/EmptyMediaEditor.svelte';
	import SequenceEditor from './SequenceEditor.svelte';
	let props: PanelProps = $props();
	type Binding = { document: string; sequence: string; locked: boolean };
	function readBinding(params: PanelState['params']): Binding | null {
		const { document, sequence, locked } = readPanelPersistedState<Binding>(params);
		return typeof document === 'string' && typeof sequence === 'string'
			? { document, sequence, locked: locked === true }
			: null;
	}
	let binding = $state(untrack(() => readBinding(props.params)));
	const panelTitle = (value: string) => (value === 'Timeline' ? 'Sequence Editor' : value);
	let title = $state(untrack(() => panelTitle(props.title)));
	onMount(() => {
		if (props.title === 'Timeline') props.panelApi.setTitle(title);
	});
	export const setPanelState = (next: PanelState) => {
		title = panelTitle(next.title);
		binding = readBinding(next.params);
	};
	const session = $derived(appState.session);
	const document = $derived.by(() => {
		const graph = session?.graph.state;
		return graph?.rootId == null ? null : (graph.nodesById.get(graph.rootId)?.uuid ?? null);
	});
	const locked = $derived(binding?.locked === true);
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
	const sequence = $derived.by(() => {
		if (!locked && selectedSequence) return selectedSequence;
		const retained =
			binding && binding.document === document
				? session?.graph.state.nodesById.getByUuid(binding.sequence)
				: null;
		return retained?.node_type === 'golden.timeline.sequence' ? retained : null;
	});
	function persist(next: Binding | null) {
		binding = next;
		writePanelPersistedState(
			props.panelApi,
			next ?? { document: null, sequence: null, locked: false }
		);
	}
	$effect(() => {
		if (
			!locked &&
			document &&
			selectedSequence &&
			(binding?.document !== document || binding.sequence !== selectedSequence.uuid)
		) {
			const next = { document, sequence: selectedSequence.uuid, locked: false };
			untrack(() => persist(next));
		}
	});
	$effect(() => {
		props.panelApi.setContentBinding({
			locked,
			canLock: !!sequence && !!document,
			toggle: () => {
				if (locked) persist(binding?.document === document ? { ...binding, locked: false } : null);
				else if (sequence && document) persist({ document, sequence: sequence.uuid, locked: true });
			}
		});
	});
</script>

<section
	class="workbench-editor"
	aria-label={title}
	data-panel-id={props.panelId}
	data-editor-sequence={sequence?.uuid ?? ''}
	data-content-locked={locked}>
	{#if sequence && session}
		{#key sequence.uuid}
			<SequenceEditor {sequence} {session} />
		{/key}
	{:else if locked}
		<p>The locked Sequence is unavailable. Unlock the panel to edit another Sequence.</p>
	{:else}
		<EmptyMediaEditor kind="Sequence" message="Select a Sequence Media to open its editor." />
	{/if}
</section>
