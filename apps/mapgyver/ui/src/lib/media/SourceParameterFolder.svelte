<script lang="ts">
	import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
	import NodeInspector from 'golden_ui/components/panels/inspector/NodeInspector.svelte';

	let { session, node, folder }: { session: WorkbenchSession; node: UiNodeDto; folder: string } =
		$props();
	const read = (id: number) => session.getNodeData(id);
	const parameters = $derived(
		node.children
			.map(read)
			.find((child) => child?.decl_id === 'parameters')
			?.children.map(read)
			.find((child) => child?.decl_id === `parameters/${folder}`)
	);
</script>

{#if parameters}
	<div class="source-parameter-folder">
		<NodeInspector nodes={[parameters]} level={1} order="solo" density="compact" />
	</div>
{/if}

<style>
	.source-parameter-folder {
		max-height: 12rem;
		overflow: auto;
	}
</style>
