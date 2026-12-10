<script lang="ts">
	import type { UiNodeDto, WorkbenchSession } from 'golden_ui';

	let { session, node }: { session: WorkbenchSession; node: UiNodeDto } = $props();
	const read = (id: number) => session.getNodeData(id);
	const format = $derived(
		node.children
			.map(read)
			.find((child) => child?.decl_id === 'parameters')
			?.children.map(read)
			.find((child) => child?.decl_id === 'parameters/shader_detected_format')
	);
</script>

{#if format?.data.kind === 'parameter' && format.data.param.value.kind === 'str' && format.data.param.value.value}
	<span class="format-hint" title="Automatically detected shader format">
		{format.data.param.value.value}
	</span>
{/if}

<style>
	.format-hint {
		opacity: 0.75;
		font-size: 0.75rem;
		white-space: nowrap;
	}
</style>
