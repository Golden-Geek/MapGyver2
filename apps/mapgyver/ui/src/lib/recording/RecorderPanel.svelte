<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import {
		appState,
		FileDropFeedback,
		IconButton,
		OutlinerItem,
		readNodeDragPayload,
		resolveDragNode,
		type PanelProps,
		type PanelState,
		type UiNodeDto
	} from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import folderIcon from 'golden_ui/style/icons/node/folder.svg';
	import playIcon from 'golden_ui/style/icons/play.svg';
	import settingsIcon from 'golden_ui/style/icons/settings.svg';
	import exportIcon from 'golden_ui/style/icons/preset/save.svg';
	import { useDocumentSelection } from '../selection.svelte';
	import recorderIcon from '../icons/nodes/recorder.svg';
	import addSourceIcon from './add-source.svg';
	import addTrackIcon from './add-track.svg';
	import { isMediaExportSource, useRecorder } from './state.svelte';

	let props: PanelProps = $props();
	export const setPanelState = (_next: PanelState) => {};
	const recorder = useRecorder();
	const selection = useDocumentSelection();
	const session = $derived(appState.session);
	const root = $derived(recorder.root);
	const trackIds = $derived(recorder.tracks.map((track) => track.node_id));
	const selected = $derived(
		session?.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId)
	);
	const isSource = (node: UiNodeDto) =>
		isMediaExportSource(node) || node.node_type === 'mapgyver.screen';
	const source = $derived(selected && isSource(selected) ? selected : null);
	const status = $derived(recorder.snapshot?.status);
	const live = $derived(recorder.canStop || recorder.phase === 'finalizing');
	let opening = $state(false);
	let fileError = $state<string | null>(null);
	const fileActionsDisabled = $derived(!recorder.snapshot?.hasLastVideo || opening);
	$effect(() => {
		if (!recorder.snapshot?.hasLastVideo || recorder.phase === 'arming') fileError = null;
	});
	const createDisabled = $derived(
		!root ||
			recorder.pending ||
			live ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession
	);
	let dropArea = $state<HTMLElement>();

	function draggedSource(event: DragEvent) {
		if (!session || createDisabled) return null;
		const payload = readNodeDragPayload(event);
		if (payload?.kind !== 'node') return null;
		const node = resolveDragNode(session.graph.state, payload, session);
		return node && isSource(node) ? node : null;
	}
	const statusText = $derived.by(() => {
		if (!recorder.snapshot) return 'Waiting for Recorder…';
		if (!recorder.snapshot.supported) return 'Recording unavailable';
		switch (recorder.phase) {
			case 'arming':
				return 'Preparing take…';
			case 'recording':
				return 'Recording';
			case 'finalizing':
				return 'Saving take…';
			case 'saved':
				return 'Take saved';
			case 'failed':
				return 'Take failed';
			default:
				return recorder.startBlock ? 'Not ready' : 'Ready';
		}
	});

	async function add(sourceId: string | null) {
		if (createDisabled) return;
		const select = selection.capture();
		const identity = await recorder.edit('addTrack', sourceId);
		if (typeof identity === 'string') select(identity);
	}

	async function openRecording(reveal: boolean) {
		const snapshot = recorder.snapshot;
		const generation = session?.snapshotGeneration;
		if (!snapshot || fileActionsDisabled) return;
		opening = true;
		fileError = null;
		try {
			await invoke('plugin:mapgyver-recorder|open_recording', {
				recorder: snapshot.recorder,
				reveal
			});
		} catch (error) {
			if (session?.snapshotGeneration === generation)
				fileError = error instanceof Error ? error.message : String(error);
		} finally {
			opening = false;
		}
	}
</script>

<section
	class="recorder-panel"
	bind:this={dropArea}
	aria-label={props.title ?? 'Recorder'}
	data-panel-id={props.panelId}>
	<header class="track-header">
		<h2>
			<button
				type="button"
				class="heading"
				class:settings-selected={!!root && selected?.uuid === root.uuid}
				aria-label="Video tracks, Recorder settings"
				title="Open Recorder settings"
				disabled={!root}
				onclick={recorder.openSettings}>
				<img class="heading-icon" src={recorderIcon} alt="" />
				<span class="heading-text">Video tracks</span>
				<span class="track-count" aria-hidden="true">{trackIds.length}</span>
			</button>
		</h2>
		<div class="track-actions" role="group" aria-label="Add video tracks">
			<IconButton
				icon={addTrackIcon}
				label="Add video track"
				disabled={createDisabled}
				onclick={() => void add(null)} />
			<IconButton
				icon={addSourceIcon}
				label="Add selected source as a track"
				title={source
					? `Add ${source.meta.label} as a track`
					: 'Select a Media, Channel or Screen to add it as a track'}
				disabled={createDisabled || !source}
				onclick={() => source && void add(source.uuid)} />
			<IconButton
				icon={exportIcon}
				label="Export selected media"
				disabled={!recorder.canExport ||
					!selected ||
					!isMediaExportSource(selected) ||
					!session?.isNodeEnabledInHierarchy(selected.node_id)}
				onclick={() => selected && recorder.openExport(selected)} />
		</div>
	</header>

	<div class="track-content">
		{#if trackIds.length}
			<ul aria-label="Video tracks" class="track-list">
				{#each trackIds as id (id)}
					<li data-node-context-child-creation="false">
						<OutlinerItem
							nodeId={id}
							siblingNodeIds={trackIds}
							mode="tree"
							canRenderNodeChildren={() => false} />
					</li>
				{/each}
			</ul>
		{/if}
		<button
			type="button"
			class="track-background"
			aria-label="Open Recorder settings"
			disabled={!root}
			onclick={recorder.openSettings}>
			{#if root && !trackIds.length}
				<span class="empty-title">No video tracks</span>
				<span>Drop media here to add a video track.</span>
			{/if}
			{#if root}
				<span class="settings-hint" class:empty={!trackIds.length}>
					<img src={settingsIcon} alt="" /> Recorder settings
				</span>
			{/if}
		</button>
	</div>

	<footer class="take-status" class:live>
		<div class="take-summary">
			<div
				class="status-line"
				title={recorder.phase === 'idle' ? (recorder.startBlock ?? undefined) : undefined}>
				<span
					class="status-dot"
					class:error={recorder.error || recorder.phase === 'failed'}
					aria-hidden="true"></span>
				<span>{statusText}</span>
				{#if recorder.phase === 'recording' || recorder.phase === 'saved'}
					<span class="frames">{status?.frames ?? 0} frames</span>
				{/if}
			</div>
			{#if hasDesktopHost()}
				<div class="file-actions" role="group" aria-label="Last recorded video">
					<IconButton
						icon={folderIcon}
						label="Show last recorded video in folder"
						disabled={fileActionsDisabled}
						onclick={() => void openRecording(true)} />
					<IconButton
						icon={playIcon}
						label="Open last recorded video"
						disabled={fileActionsDisabled}
						onclick={() => void openRecording(false)} />
				</div>
			{/if}
		</div>
		{#if status?.repeatedFrames}
			<p>{status.repeatedFrames} repeated video frames</p>
		{/if}
		{#if recorder.error || status?.message}
			<p class="message" role="alert">{recorder.error ?? status?.message}</p>
		{/if}
		{#if fileError}
			<p class="message" role="alert">{fileError}</p>
		{/if}
		{#if status?.folder && !live}
			<p class="path" title={status.folder}>{status.folder}</p>
		{/if}
	</footer>
	<FileDropFeedback
		area={dropArea}
		custom={{
			matches: (event) => !!draggedSource(event),
			resolve: (_element, event) => {
				const source = draggedSource(event);
				if (!dropArea || !source) return null;
				return {
					bounds: dropArea,
					label: `Add ${source.meta.label} as a track`,
					action: 'add',
					drop: () => add(source.uuid)
				};
			}
		}} />
</section>

<style>
	.recorder-panel {
		position: relative;
		display: flex;
		flex-direction: column;
		block-size: 100%;
		min-block-size: 0;
		font-size: 0.8rem;
		--recorder-divider: color-mix(in srgb, currentColor 12%, transparent);
		--recorder-muted: color-mix(in srgb, var(--gc-color-text) 68%, transparent);
	}
	.track-header {
		display: flex;
		align-items: center;
		gap: 0.2rem;
		padding: 0.22rem 0.35rem;
		border-block-end: 1px solid var(--recorder-divider);
		background: color-mix(in srgb, currentColor 4%, transparent);
	}
	h2 {
		flex: 1;
		min-inline-size: 0;
		margin: 0;
		font: inherit;
	}
	.heading,
	.track-background {
		color: inherit;
		background: transparent;
		border: 0;
		font: inherit;
		text-align: start;
		cursor: pointer;
	}
	.heading {
		display: flex;
		align-items: center;
		gap: 0.38rem;
		inline-size: 100%;
		min-block-size: 1.65rem;
		padding: 0.1rem 0.28rem;
		border-radius: 0.25rem;
		font-weight: 650;
	}
	.heading:hover:not(:disabled) {
		background: var(--gc-control-hover-background, #ffffff18);
	}
	.heading.settings-selected {
		background: color-mix(in srgb, var(--gc-color-selection) 20%, transparent);
	}
	.heading-text,
	.path {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.heading-icon,
	.settings-hint img {
		inline-size: 0.9rem;
		block-size: 0.9rem;
		flex: none;
	}
	.track-count {
		padding-inline: 0.3rem;
		border-radius: 1rem;
		background: var(--recorder-divider);
		color: var(--recorder-muted);
		font-size: 0.68rem;
		font-variant-numeric: tabular-nums;
	}
	.track-actions {
		display: flex;
		gap: 0.1rem;
	}
	.track-content {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-block-size: 0;
		overflow: auto;
	}
	.track-list {
		flex: none;
		list-style: none;
		margin: 0;
		padding: 0.25rem 0.4rem 0;
	}
	.track-list :global(.outliner-item-label) {
		flex: 1;
		min-block-size: 1.5rem;
	}
	.track-list :global(.outliner-item-label:focus-visible),
	.heading:focus-visible,
	.track-background:focus-visible {
		outline: 0.1rem solid var(--gc-focus-color, #a3bfff);
		outline-offset: -0.1rem;
	}
	.track-background {
		display: flex;
		flex: 1 0 auto;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.3rem;
		min-block-size: 1.75rem;
		padding: 0.5rem 0.72rem;
		color: var(--recorder-muted);
	}
	.heading:disabled,
	.track-background:disabled {
		cursor: default;
	}
	.empty-title {
		color: var(--gc-color-text);
		font-weight: 600;
	}
	.settings-hint {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		margin-block-start: 0.18rem;
		font-size: 0.72rem;
		visibility: hidden;
	}
	.settings-hint.empty,
	.track-background:hover .settings-hint,
	.track-background:focus-visible .settings-hint {
		visibility: visible;
	}
	.take-status {
		display: grid;
		gap: 0.15rem;
		padding: 0.3rem 0.55rem;
		border-block-start: 1px solid var(--recorder-divider);
		color: var(--recorder-muted);
		font-size: 0.7rem;
	}
	.status-line {
		display: flex;
		flex: 1;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.35rem;
	}
	.take-summary {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.4rem;
	}
	.file-actions {
		display: flex;
		flex: none;
		gap: 0.1rem;
	}
	.status-dot {
		inline-size: 0.38rem;
		block-size: 0.38rem;
		border-radius: 50%;
		background: currentColor;
	}
	.live .status-dot,
	.status-dot.error {
		background: #f57986;
	}
	.frames {
		margin-inline-start: auto;
		font-variant-numeric: tabular-nums;
	}
	.take-status p {
		min-inline-size: 0;
		margin: 0;
	}
	.message {
		color: #f899a0;
		overflow-wrap: anywhere;
	}
	.path {
		user-select: text;
	}
</style>
