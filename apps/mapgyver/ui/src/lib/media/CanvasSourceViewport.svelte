<script lang="ts">
	import type { UiNodeDto, WorkbenchSession } from 'golden_ui';
	import ChannelPreview from './ChannelPreview.svelte';
	import { mediaChannels } from './hierarchy';

	const { target, session, onaspect }: {
		target: UiNodeDto;
		session: WorkbenchSession;
		onaspect: (aspect: number) => void;
	} = $props();
	const parent = $derived(session.graph.state.parentById.get(target.node_id));
	const media = $derived(parent == null ? undefined : session.getNodeData(parent));
	const channel = $derived(mediaChannels(media, (id) => session.getNodeData(id))[0]);
</script>

{#if media && channel}
	<ChannelPreview
		fill
		channel={{ label: channel.meta.label, reference: { media: media.uuid, channel: channel.uuid } }}
		label={media.meta.label}
		onextent={({ width, height }) => onaspect(width / height)} />
{/if}
