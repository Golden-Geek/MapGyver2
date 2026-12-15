<script lang="ts">
	import ShaderFormatHint from '../shader/ShaderFormatHint.svelte';
	import { onDestroy, untrack, type Snippet } from 'svelte';
	import {
		appState,
		IconButton,
		requestRemoveNodesById,
		type UiNodeDto,
		type NodeInspectorChildFilter
	} from 'golden_ui';
	import { sendMoveNodeIntent } from 'golden_ui/store/ui-intents';
	import type { ChannelSnapshot } from './generated/ChannelSnapshot';
	import type { Extent2D } from './generated/Extent2D';
	import type { MediaEdit } from './generated/MediaEdit';
	import type { WebcamMode } from './generated/WebcamMode';
	import { invokeMediaEdit } from './operations';
	import { ASSET_NODE_TYPE, MEDIA_NAMESPACE } from './generated/constants';
	import reloadIcon from 'golden_ui/style/icons/reset.svg';
	import arrowIcon from 'golden_ui/style/icons/arrow.svg';
	import addIcon from 'golden_ui/style/icons/node/add.svg';
	import removeIcon from 'golden_ui/style/icons/panels/close.svg';
	import { mediaIconKind } from '../icons/media-kind';
	import stepPreviousIcon from '../icons/step-previous.svg';
	import stepNextIcon from '../icons/step-next.svg';
	import { channelOwner, channelParameter } from './hierarchy';
	import { fxManagerType, isBuiltinFx, isTextEffect, textEffectsType } from './tree';
	import MediaFormatChip from './MediaFormatChip.svelte';
	import VideoSourceStatus from './VideoSourceStatus.svelte';
	let {
		node,
		level,
		defaultHeader,
		defaultContent,
		defaultChildren,
		collapsed = false
	}: {
		node: UiNodeDto;
		level: number;
		defaultHeader?: Snippet<[Snippet?, Snippet?]>;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
		collapsed?: boolean;
	} = $props();
	const session = $derived(appState.session);
	const parentId = $derived(session?.graph.state.parentById.get(node.node_id));
	const fx = $derived(parentId == null ? null : session?.getNodeData(parentId));
	const isEffect = $derived(fx?.node_type === fxManagerType || fx?.node_type === textEffectsType);
	const isFxManager = $derived(node.node_type === fxManagerType);
	const isKeyColors = $derived(
		node.node_type === 'folder' &&
			node.decl_id === 'colors' &&
			fx?.node_type === 'mapgyver.media.fx.color_key'
	);
	const fxIndex = $derived(isEffect ? (fx?.children.indexOf(node.node_id) ?? -1) : -1);
	const isMatrix = $derived(mediaIconKind(node, (id) => session?.getNodeData(id)) === 'Matrix');
	const parametersOnly = (child: UiNodeDto) =>
		(child.decl_id === 'parameters' && !isEffect) ||
		(child.decl_id === 'preset_link' && node.node_type === 'mapgyver.matrix.column') ||
		(child.decl_id === 'app_control' && (node.node_type !== 'mapgyver.media' || isMatrix)) ||
		['mapgyver.composition.placement', 'mapgyver.ndi.audio_route', textEffectsType].includes(
			child.node_type
		);
	let snapshot = $state<ChannelSnapshot | null>(null),
		sourceExtent = $state.raw<Extent2D | null>(null),
		pending = $state(false),
		error = $state('');
	let owner = $state.raw<{ session: typeof session; generation: number } | null>(null);
	let read = 0,
		disposed = false;
	const currentSnapshot = $derived(
		session?.status === 'connected' &&
			!session.loading.visible &&
			owner?.session === session &&
			owner.generation === session.snapshotGeneration &&
			snapshot?.reference.channel === node.uuid
			? snapshot
			: null
	);
	const channel = $derived(collapsed ? null : currentSnapshot);
	const sourceKind = $derived.by(() => {
		if (!session || node.node_type !== 'mapgyver.media.channel') return null;
		const source = channelParameter(session, node, 'source_kind');
		return source?.kind === 'enum' ? source.value : null;
	});
	const isWebcam = $derived(sourceKind === 'Webcam');
	const showsSourceResolution = $derived(
		['Picture', 'Video', 'SharedTexture', 'Ndi', 'Omt', 'KinectV2'].some(
			(kind) => kind === sourceKind
		)
	);
	let webcamStatus = $state.raw<{ mode?: WebcamMode | null; message?: string | null }>({});
	const busy = $derived(
		pending ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession
	);
	async function moveEffect(direction: -1 | 1) {
		if (!fx || fxIndex < 0 || busy) return;
		const previous = fx.children[fxIndex + (direction === -1 ? -2 : 1)];
		await sendMoveNodeIntent(node.node_id, fx.node_id, previous);
	}
	async function addKeyColor() {
		const current = session;
		if (!current || !fx || busy) return;
		pending = true;
		error = '';
		try {
			await current.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace: MEDIA_NAMESPACE,
				operation: 'addKeyColor',
				payload: fx.uuid
			});
		} catch (cause) {
			error = String(cause);
		} finally {
			pending = false;
		}
	}
	async function refresh(reportError = true) {
		const current = session,
			id = ++read;
		if (
			!current ||
			current.status !== 'connected' ||
			current.loading.visible ||
			(collapsed && !showsSourceResolution) ||
			node.node_type !== 'mapgyver.media.channel'
		) {
			snapshot = null;
			owner = null;
			return;
		}
		if (current.hasActiveEditSession) return;
		const parent = channelOwner(current, node);
		if (parent?.node_type !== 'mapgyver.media') return;
		const reference = { media: parent.uuid, channel: node.uuid };
		const generation = current.snapshotGeneration;
		try {
			const result = await invokeMediaEdit(current, { kind: 'InspectChannel', reference });
			if (
				disposed ||
				id !== read ||
				session !== current ||
				current.snapshotGeneration !== generation ||
				node.uuid !== reference.channel ||
				current.loading.visible
			)
				return;
			if (result.kind === 'Channel') {
				snapshot = result.snapshot;
				sourceExtent = result.source_extent;
				owner = result.snapshot ? { session: current, generation } : null;
				if (reportError) error = '';
			}
		} catch (cause) {
			if (
				reportError &&
				!disposed &&
				id === read &&
				session === current &&
				current.snapshotGeneration === generation
			)
				error = String(cause);
		}
	}
	async function edit(intent: MediaEdit) {
		const current = session;
		if (!current || busy) return;
		const generation = current.snapshotGeneration,
			uuid = node.uuid;
		pending = true;
		error = '';
		try {
			const result = await invokeMediaEdit(current, intent);
			if (
				disposed ||
				session !== current ||
				generation !== current.snapshotGeneration ||
				node.uuid !== uuid
			)
				return;
			await refresh();
			return result;
		} catch (cause) {
			if (
				!disposed &&
				session === current &&
				generation === current.snapshotGeneration &&
				node.uuid === uuid
			)
				error = String(cause);
		} finally {
			pending = false;
		}
	}
	$effect(() => {
		if (node.node_type !== 'mapgyver.media.channel') return;
		const current = session;
		const externalResolution = showsSourceResolution;
		void node.uuid;
		if (!externalResolution) void collapsed;
		if (current) {
			void current.currentHistoryStateId;
			void current.snapshotGeneration;
			void current.status;
			void current.loading.visible;
			void current.hasActiveEditSession;
			void current.editSessionEpoch;
			void current.getCustomEventSequence(MEDIA_NAMESPACE);
		}
		sourceExtent = null;
		if (!externalResolution || current?.status !== 'connected' || current.loading.visible) {
			untrack(() => void refresh());
			return;
		}
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		const poll = async (initial: boolean) => {
			await untrack(() => refresh(initial));
			if (!stopped) timer = setTimeout(() => void poll(false), 1000);
		};
		void poll(true);
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
	$effect(() => {
		webcamStatus = {};
		const current = session;
		if (!isWebcam || current?.status !== 'connected' || current.loading.visible) return;
		const parent = channelOwner(current, node);
		if (!parent) return;
		const reference = { media: parent.uuid, channel: node.uuid };
		const generation = current.snapshotGeneration;
		// Invalidate the previous chip when the authored camera or capture mode changes.
		void channelParameter(current, node, 'webcam_device');
		void channelParameter(current, node, 'webcam_capture_mode');
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		const stale = () => stopped || generation !== current.snapshotGeneration;
		const readStatus = async () => {
			let interval = 2000;
			try {
				const result = await invokeMediaEdit(current, {
					kind: 'InspectWebcam',
					reference,
					refresh: false
				});
				if (stale() || result.kind !== 'WebcamCatalog') return;
				const catalog = result.catalog;
				webcamStatus = { mode: catalog.active_mode, message: catalog.message };
				if (!catalog.supported) return;
				if (catalog.loading) interval = 400;
			} catch (cause) {
				if (stale()) return;
				webcamStatus = { message: String(cause) };
			}
			timer = setTimeout(readStatus, interval);
		};
		void readStatus();
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
	onDestroy(() => {
		disposed = true;
		++read;
	});
</script>

{#snippet channelActions()}
	{#if isKeyColors}
		<IconButton icon={addIcon} label="Add key color" disabled={busy} onclick={addKeyColor} />
	{/if}
	{#if isEffect && fx}
		<IconButton
			icon={arrowIcon}
			class="fx-up"
			label="Move effect up"
			disabled={busy || fxIndex <= 0}
			onclick={() => moveEffect(-1)} />
		<IconButton
			icon={arrowIcon}
			class="fx-down"
			label="Move effect down"
			disabled={busy || fxIndex + 1 >= fx.children.length}
			onclick={() => moveEffect(1)} />
		<IconButton
			icon={removeIcon}
			label="Remove effect"
			tone="danger"
			disabled={busy}
			onclick={() => requestRemoveNodesById([node.node_id])} />
	{/if}
	{#if channel?.definition.source.kind === 'Ndi'}
		<a href="https://ndi.video/" target="_blank" rel="noopener noreferrer" aria-label="NDI website">
			NDI
		</a>
	{/if}
	{#if channel?.definition.source.kind === 'Video' && channel.definition.source.file}
		{@const reference = channel.reference}
		<IconButton
			icon={stepPreviousIcon}
			label="Previous Video frame"
			disabled={busy}
			onclick={() =>
				edit({
					kind: 'Video',
					media: reference.media,
					edit: { kind: 'Step', channel: reference.channel, direction: 'Previous' }
				})} />
		<IconButton
			icon={stepNextIcon}
			label="Next Video frame"
			disabled={busy}
			onclick={() =>
				edit({
					kind: 'Video',
					media: reference.media,
					edit: { kind: 'Step', channel: reference.channel, direction: 'Next' }
				})} />
	{/if}
	{#if channel?.definition.source.kind === 'Picture' && channel.definition.source.file}
		{@const reference = channel.reference}
		<IconButton
			icon={reloadIcon}
			label="Reload Picture"
			disabled={busy}
			onclick={() => edit({ kind: 'ReloadPicture', reference })} />
	{/if}
{/snippet}
{#snippet formatHint()}
	{#if session && node.node_type === 'mapgyver.media.channel'}
		{#if isWebcam}
			{#if webcamStatus.mode && !webcamStatus.message}
				{@const mode = webcamStatus.mode}
				{@const fps = Number((mode.fps_numerator / mode.fps_denominator).toFixed(2))}
				<MediaFormatChip
					label={`${mode.width} × ${mode.height} · ${fps} fps · ${mode.format}`}
					title="Active webcam capture format" />
			{/if}
		{:else if currentSnapshot && sourceExtent}
			<MediaFormatChip
				label={`${sourceExtent.width} × ${sourceExtent.height}`}
				title="Source resolution" />
		{:else}
			<ShaderFormatHint {session} {node} />
		{/if}
	{/if}
{/snippet}
{@render defaultHeader?.(channelActions, formatHint)}
{#snippet content()}
	{#if isKeyColors}
		{@render defaultChildren?.()}
		{#if error}<p class="properties" role="alert">{error}</p>{/if}
	{:else if isBuiltinFx(node) || isTextEffect(node)}
		{@render defaultChildren?.()}
	{:else}
		{@render defaultChildren?.(
			'',
			(child) =>
				child.node_type === 'golden.timeline.sequence' ||
				child.node_type === 'mapgyver.particle.scene'
		)}
		{#if node.node_type === 'mapgyver.matrix.cell'}
			{@render defaultChildren?.(
				'',
				(child) =>
					child.node_type === 'mapgyver.media' || child.node_type === 'mapgyver.media.reference'
			)}
		{/if}
		{@render defaultChildren?.('', (child) => child.decl_id === 'channels')}
		{@render defaultChildren?.('', parametersOnly)}
		{#if isFxManager}
			{@render defaultChildren?.(
				'',
				(child) => child.node_type === 'mapgyver.media' || isBuiltinFx(child)
			)}
		{/if}
		{#if !isEffect}
			{@render defaultChildren?.('', (child) => child.node_type === 'mapgyver.media.fx')}
		{/if}
		<div class="properties" class:channel-properties={node.node_type === 'mapgyver.media.channel'}>
			{#if channel?.definition.source.kind === 'Video'}
				<VideoSourceStatus reference={channel.reference} file={channel.definition.source.file} />
			{:else if isWebcam && webcamStatus.message}
				<p class="webcam-message" role="status">{webcamStatus.message}</p>
			{/if}
			{#if error}<p role="alert">{error}</p>{/if}
			{#if node.node_type === ASSET_NODE_TYPE}
				<IconButton
					icon={reloadIcon}
					label="Reload asset"
					disabled={busy}
					onclick={() => edit({ kind: 'ReloadAsset', asset: node.uuid })} />
			{/if}
		</div>
	{/if}
{/snippet}
{@render defaultContent?.(content)}

<style>
	.properties {
		padding: 0.5rem;
		display: grid;
		gap: 0.5rem;
		min-width: 0;
	}
	.properties:empty {
		display: none;
	}
	.channel-properties {
		padding: 0.15rem 0.3rem;
		gap: 0.25rem;
	}
	.webcam-message {
		margin: 0;
		font-size: 0.75rem;
	}
	:global(.fx-up img) {
		transform: rotate(-90deg);
	}
	:global(.fx-down img) {
		transform: rotate(90deg);
	}
</style>
