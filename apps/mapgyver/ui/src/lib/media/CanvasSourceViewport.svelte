<script lang="ts">
	import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
	import ChannelPreview from './ChannelPreview.svelte';
	import { mediaChannels } from './hierarchy';

	const { target, session, onaspect }: {
		target: UiNodeDto;
		session: WorkbenchSession;
		onaspect: (aspect: number) => void;
	} = $props();
	const parentId = $derived(session.graph.state.parentById.get(target.node_id));
	const parent = $derived(parentId == null ? undefined : session.getNodeData(parentId));
	const owner = $derived(parent?.decl_id === 'parameters' ? session.graph.state.parentById.get(parent.node_id) : undefined);
	const media = $derived(owner == null ? parent : session.getNodeData(owner));
	const channel = $derived(mediaChannels(media, (id) => session.getNodeData(id))[0]);
</script>

{#if media && channel}
	<ChannelPreview
		fill
		channel={{ label: channel.meta.label, reference: { media: media.uuid, channel: channel.uuid } }}
		label={media.meta.label}
		onextent={({ width, height }) => onaspect(width / height)} />
{/if}
