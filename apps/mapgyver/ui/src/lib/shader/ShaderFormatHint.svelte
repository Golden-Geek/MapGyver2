<script lang="ts">
	import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
	import MediaFormatChip from '../media/MediaFormatChip.svelte';
	import { channelParameter } from '../media/hierarchy';

	let { session, node }: { session: WorkbenchSession; node: UiNodeDto } = $props();
	const format = $derived(channelParameter(session, node, 'shader_detected_format'));
</script>

{#if format?.kind === 'str' && format.value}
	<MediaFormatChip label={format.value} title="Automatically detected shader format" />
{/if}
