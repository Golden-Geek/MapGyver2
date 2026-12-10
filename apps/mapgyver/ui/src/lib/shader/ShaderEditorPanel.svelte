<script lang="ts">
	import { untrack } from 'svelte';
	import { appState, type PanelProps, type PanelState } from 'golden_ui';
	import { channelOwner, mediaChannels } from '../media/hierarchy';
	import { mediaIconKind } from '../icons/media-kind';
	import ChannelPreview from '../media/ChannelPreview.svelte';

	let props: PanelProps = $props();
	let title = $state(untrack(() => props.title));
	export const setPanelState = (next: PanelState) => {
		title = next.title;
	};
	const session = $derived(appState.session);
	const read = (id: number) => session?.getNodeData(id);
	const selected = $derived(session?.selectedNodeId != null ? read(session.selectedNodeId) : null);
	const selectedChannel = $derived(
		selected?.node_type === 'mapgyver.media.channel' ? selected : null
	);
	const owner = $derived(selectedChannel ? channelOwner(session, selectedChannel) : selected);
	const media = $derived(owner && mediaIconKind(owner, read) === 'Shader' ? owner : null);
	const channel = $derived(media ? (selectedChannel ?? mediaChannels(media, read)[0]) : null);
</script>

<section class="workbench-editor" aria-label={title} data-panel-id={props.panelId}>
	{#if media && channel}
		<ChannelPreview
			channel={{
				label: channel.meta.label,
				reference: { media: media.uuid, channel: channel.uuid }
			}}
			fill />
	{:else}
		<p class="editor-empty">Select a Shader Media or Channel.</p>
	{/if}
</section>
