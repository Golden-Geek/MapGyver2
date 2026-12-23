<script lang="ts">
	import { appState, type NodeId, type NodeInspectorComponentProps } from 'golden_ui';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
	import { untrack } from 'svelte';

	let { node, defaultHeader, defaultContent, defaultChildren }: NodeInspectorComponentProps =
		$props();
	type Track = { label: string; selectors: NodeId[]; hidden: NodeId[] };
	let track = $state<Track | null>(null);
	let selectors = $state<NodeId[]>([]);
	const title = $derived(/^Row(?: \d+)?$/.test(node.meta.label) ? track?.label : undefined);

	$effect(() => {
		const session = appState.session;
		const row = node.node_id;
		const uuid = node.uuid;
		const generation = session?.snapshotGeneration;
		for (const id of selectors) session?.getNodeData(id)?.data;
		if (session?.status !== 'connected') return;
		let current = true;
		void session
			.invokeAppOperation(
				{
					kind: 'invokeAppOperation',
					namespace: MEDIA_NAMESPACE,
					operation: 'geometryTrack',
					payload: { row }
				},
				undefined,
				{ activity: 'background' }
			)
			.then((value) => {
				if (
					!current ||
					session.snapshotGeneration !== generation ||
					session.getNodeData(row)?.uuid !== uuid
				)
					return;
				const next = value as Track | null;
				track = next;
				if (untrack(() => selectors.join(',')) !== (next?.selectors ?? []).join(',')) {
					selectors = next?.selectors ?? [];
				}
			})
			.catch(() => {
				if (current) track = null;
			});
		return () => {
			current = false;
		};
	});
</script>

{@render defaultHeader?.(undefined, undefined, title)}
{#snippet fields()}
	{@render defaultChildren?.('', (child) => !track?.hidden.includes(child.node_id))}
{/snippet}
{@render defaultContent?.(fields)}
