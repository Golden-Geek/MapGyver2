<script lang="ts">
	import { untrack } from 'svelte';
	import { appState, resolveParameterEditor, type PanelProps, type PanelState } from 'golden_ui';
	import { channelOwner, mediaChannels } from '../media/hierarchy';
	import { mediaIconKind } from '../icons/media-kind';
	import ChannelPreview from '../media/ChannelPreview.svelte';
	import ShaderPointerSurface from './ShaderPointerSurface.svelte';
	import { shaderPointerParameters } from './pointer-parameters';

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
	const parameters = $derived(
		channel?.children.map(read).find((node) => node?.decl_id === 'parameters')
	);
	const pointer = $derived(shaderPointerParameters(parameters, read));
	const smoothing = $derived(pointer.smoothing);
	const param = $derived(smoothing?.data.kind === 'parameter' ? smoothing.data.param : null);
	const duration = $derived(
		smoothing?.meta.enabled && param?.value.kind === 'float' ? param.value.value : 0
	);
	const Editor = $derived(
		resolveParameterEditor(smoothing, session?.graph.state.nodesById)?.component
	);
</script>

<section class="workbench-editor" aria-label={title} data-panel-id={props.panelId}>
	{#if media && channel}
		{#if session && pointer.position && smoothing && param && Editor}
			<div
				class="editor-toolbar smoothing-toolbar"
				role="group"
				aria-label="Pointer Smoothing"
				title={smoothing.meta.description}>
				<span>{smoothing.meta.label}</span>
				<div class="smoothing-control">
					<Editor
						node={smoothing}
						layoutMode="widget"
						accessibleLabel={smoothing.meta.label}
						presentation={{ compact: true, max_decimals: 0 }}
						readOnly={!pointer.position.meta.enabled ||
							session.status !== 'connected' ||
							session.loading.visible ||
							session.historyBusy ||
							param.control.mode !== 'manual'} />
				</div>
				<span class="smoothing-unit">ms</span>
			</div>
		{/if}
		<div class="editor-canvas">
			<ChannelPreview
				channel={{
					label: channel.meta.label,
					reference: { media: media.uuid, channel: channel.uuid }
				}}
				fill>
				{#snippet interaction()}
					{#if session && (pointer.position || pointer.buttons)}
						{#key `${session.projectGeneration}:${pointer.position?.uuid}:${pointer.origin?.uuid}:${pointer.buttons?.uuid}`}
							<ShaderPointerSurface
								position={pointer.position}
								origin={pointer.origin}
								buttons={pointer.buttons}
								{duration} />
						{/key}
					{/if}
				{/snippet}
			</ChannelPreview>
		</div>
	{:else}
		<p class="editor-empty">Select a Shader Media or Channel.</p>
	{/if}
</section>

<style>
	.smoothing-toolbar {
		gap: 0.4rem;
		padding-inline: 0.65rem;
	}
	.smoothing-toolbar > span:first-child {
		margin-right: 0.25rem;
	}
	.smoothing-control {
		inline-size: min(12rem, 50%);
		min-inline-size: 0;
		block-size: 1.35rem;
	}
	.smoothing-unit {
		color: var(--gc-muted-text-color, #a0a0a0);
		font-size: 0.75rem;
	}
</style>
