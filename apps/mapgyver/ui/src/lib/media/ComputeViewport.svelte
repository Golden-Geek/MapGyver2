<script lang="ts">
	import { ExtensionPanelControls, type ExtensionPanelViewProps } from 'golden_ui';
	import { hasDesktopHost, hasNativePresentation } from 'golden_ui/host/desktop';
	import { VideoPreview } from 'golden_video_ui';
	import { usePreview } from '../preview/context.svelte';
	import { mediaChannels } from './hierarchy';
	import { extensionEditorMedia, extensionViewport } from './extension-editors.svelte';

	const { session, target, visible, packagePanel }: ExtensionPanelViewProps = $props();
	const preview = usePreview();
	const nativeSurface = hasNativePresentation();
	const canPresent = nativeSurface || !hasDesktopHost();
	const media = $derived(target && extensionEditorMedia(session, target));
	const channel = $derived(media && mediaChannels(media, (id) => session.getNodeData(id))[0]);
	const source = $derived(
		media && channel
			? JSON.stringify({ kind: 'Channel', reference: { media: media.uuid, channel: channel.uuid } })
			: null
	);
	const viewport = $derived(target && extensionViewport(session, target));
	const collection = $derived(viewport?.collection);
	const records = $derived.by(() => {
		if (!collection) return;
		let node = target;
		let declaration = '';
		for (const segment of collection.split('/')) {
			declaration = declaration ? `${declaration}/${segment}` : segment;
			node =
				node?.children
					.map((id) => session.getNodeData(id))
					.find((child) => child?.decl_id === declaration) ?? undefined;
		}
		return node;
	});
	const selected = $derived(
		session.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId)
	);
	const removable = $derived(
		selected && records?.children.includes(selected.node_id) ? selected : null
	);
	const controls = $derived({
		inspector: viewport?.inspector,
		outliner: collection ? [collection] : []
	});
	let error = $state('');

	async function addRow() {
		if (!target || !collection) return;
		try {
			await session.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace: 'golden.extensions',
				operation: 'append-record',
				payload: { target: target.uuid, collection, record: {} }
			});
		} catch (cause) {
			error = String(cause);
		}
	}

	async function removeRow() {
		if (!removable || !media) return;
		try {
			await session.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'remove-compute-row',
				payload: { media: media.uuid, row: removable.uuid }
			});
		} catch (cause) {
			error = String(cause);
		}
	}
</script>

<div class="editor">
	<div class="content">
		<div class="stage">
			{#if source && canPresent}
				<div class="viewport" style:--aspect={viewport ? viewport.width / viewport.height : 1}>
					<VideoPreview
						session={preview.session}
						{source}
						{visible}
						browserFill
						lifetime={session.projectGeneration ?? 0}
						label={target?.meta.label ?? 'Live simulation'}>
						{#if packagePanel && viewport?.embed_panel === 'overlay'}
							<div class="package-overlay">{@render packagePanel()}</div>
						{/if}
					</VideoPreview>
				</div>
			{:else}
				<p>{source ? 'Native preview is unavailable.' : 'Select media to preview.'}</p>
			{/if}
		</div>
		{#if target}
			<div class="settings">
				{#if records}
					<div class="actions">
						<button
							type="button"
							disabled={records.children.length >= (viewport?.row_limit ?? 0)}
							onclick={addRow}>Add {viewport?.row_label}</button>
						<button type="button" disabled={!removable} onclick={removeRow}>Remove selected</button>
					</div>
				{/if}
				<ExtensionPanelControls {session} {target} {controls} />
				{#if packagePanel && viewport?.embed_panel === 'sidebar'}<div class="package-panel">
						{@render packagePanel()}
					</div>{/if}
			</div>
		{/if}
	</div>
	{#if error}<p role="status">{error}</p>{/if}
</div>

<style>
	.editor {
		display: flex;
		flex-direction: column;
		block-size: 100%;
	}
	.content {
		display: flex;
		flex: 1;
		min-block-size: 0;
	}
	.stage {
		display: grid;
		place-items: center;
		flex: 1;
		min-inline-size: 0;
		container-type: size;
	}
	.viewport {
		position: relative;
		inline-size: min(100%, calc(100cqb * var(--aspect)));
		aspect-ratio: var(--aspect);
	}
	.package-overlay {
		position: absolute;
		inset: 0;
		pointer-events: auto;
		display: flex;
	}
	.package-overlay :global(iframe) {
		block-size: 100%;
	}
	.settings {
		display: flex;
		flex-direction: column;
		max-width: 46%;
		min-width: 12rem;
	}
	.settings :global(aside) {
		flex: 1;
		inline-size: 100%;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem;
		padding: 0.3rem;
	}
	.package-panel {
		flex: 1;
		min-height: 0;
		display: flex;
	}
</style>
