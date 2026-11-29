<script lang="ts">
	import { untrack } from 'svelte';
	import { appState, type PanelProps, type PanelState, type UiNodeDto } from 'golden_ui';
	import ParameterInspector from 'golden_ui/components/panels/inspector/ParameterInspector.svelte';
	import { mediaIconKind } from '../icons/media-kind';
	import ChannelPreview from './ChannelPreview.svelte';
	import WebInteractionSurface from './WebInteractionSurface.svelte';
	import WebPageControls from './WebPageControls.svelte';

	let props: PanelProps = $props();
	let title = $state(untrack(() => props.title));
	export const setPanelState = (next: PanelState) => {
		title = next.title;
	};
	const session = $derived(appState.session);
	const read = (id: number) => session?.getNodeData(id);
	const selected = $derived(session?.selectedNodeId != null ? read(session.selectedNodeId) : null);
	const selectedChannel = $derived(
		selected?.node_type === 'mapgyver.media.channel.v2' ? selected : null
	);
	const parent = $derived(
		selectedChannel ? session?.graph.state.parentById.get(selectedChannel.node_id) : null
	);
	const owner = $derived(parent != null ? read(parent) : selected);
	const media = $derived(owner && mediaIconKind(owner, read) === 'Web' ? owner : null);
	const channels = $derived(
		(media?.children ?? []).flatMap((id) => {
			const node = read(id);
			return node?.node_type === 'mapgyver.media.channel.v2' ? [node] : [];
		})
	);
	const channel = $derived(media ? (selectedChannel ?? channels[0]) : null);
	const parameter = (node: UiNodeDto | null, name: string) =>
		node?.children
			.map(read)
			.find((child) => child?.decl_id === 'parameters')
			?.children.map(read)
			.find((child) => child?.decl_id === `parameters/${name}` && child.data.kind === 'parameter');
	const input = $derived(parameter(channel, 'web_input'));
	const fileMode = $derived(
		input?.data.kind === 'parameter' &&
			input.data.param.value.kind === 'enum' &&
			input.data.param.value.value === 'Local HTML'
	);
	const source = $derived(parameter(channel, fileMode ? 'web_file' : 'web_url'));
	const reload = $derived(parameter(channel, 'web_reload'));
	const resolution = $derived(parameter(media, 'resolution'));
	const extent = $derived.by(() => {
		const value = resolution?.data.kind === 'parameter' ? resolution.data.param.value : null;
		if (resolution?.meta.enabled && value?.kind === 'vec2') {
			const [width, height] = value.value;
			return { width, height };
		}
		return { width: 1920, height: 1080 };
	});
</script>

<section class="workbench-editor" aria-label={title} data-panel-id={props.panelId}>
	{#if session && media && channel}
		<div class="web-settings">
			{#if channels.length > 1}
				<select
					aria-label="Web channel"
					value={channel.node_id}
					onchange={(event) => session.selectNode(Number(event.currentTarget.value))}>
					{#each channels as item (item.uuid)}
						<option value={item.node_id}>{item.meta.label}</option>
					{/each}
				</select>
			{/if}
			{#each [input, source, reload, resolution].filter((node) => node != null) as node (node.uuid)}
				{#if node}<ParameterInspector {node} level={0} order="solo" density="compact" />{/if}
			{/each}
		</div>
		{#key `${session.snapshotGeneration}:${media.uuid}:${channel.uuid}`}
			{@const reference = { media: media.uuid, channel: channel.uuid }}
			<WebPageControls {session} {reference} node={channel} />
			<div class="editor-canvas">
				<ChannelPreview channel={{ label: channel.meta.label, reference }} {extent} fill>
					{#snippet interaction()}
						{#if session.status === 'connected' && !session.loading.visible}
							<WebInteractionSurface {session} {reference} />
						{/if}
					{/snippet}
				</ChannelPreview>
			</div>
		{/key}
	{:else}
		<p class="editor-empty">Select a Web Media or Channel.</p>
	{/if}
</section>

<style>
	.web-settings {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 0.4rem;
		padding: 0.25rem 0.4rem;
	}
</style>
