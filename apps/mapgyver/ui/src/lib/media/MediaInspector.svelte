<script lang="ts">
	import { onDestroy, untrack, type Snippet } from 'svelte';
	import {
		appState,
		IconButton,
		requestRemoveNodesById,
		type UiNodeDto,
		type NodeInspectorChildFilter
	} from 'golden_ui';
	import { sendDuplicateNodeIntent, sendMoveNodeIntent } from 'golden_ui/store/ui-intents';
	import { openNodePickerModal } from 'golden_ui/store/node-picker-modal.svelte';
	import type { ChannelSnapshot } from './generated/ChannelSnapshot';
	import type { MediaEdit } from './generated/MediaEdit';
	import { invokeMediaEdit } from './operations';
	import { ASSET_NODE_TYPE, MEDIA_NAMESPACE } from './generated/constants';
	import AssetLocatorForm from './AssetLocatorForm.svelte';
	import reloadIcon from 'golden_ui/style/icons/reset.svg';
	import arrowIcon from 'golden_ui/style/icons/arrow.svg';
	import removeIcon from 'golden_ui/style/icons/panels/close.svg';
	import shaderIcon from 'golden_ui/style/icons/node/script.svg';
	import copyIcon from 'golden_ui/style/icons/copy.svg';
	import { mediaIconKind } from '../icons/media-kind';
	import stepPreviousIcon from '../icons/step-previous.svg';
	import stepNextIcon from '../icons/step-next.svg';
	import { useDocumentSelection } from '../selection.svelte';
	import ChannelsSection from './ChannelsSection.svelte';
	import ReferenceChannelsSection from './ReferenceChannelsSection.svelte';
	import MediaScriptsSection from './MediaScriptsSection.svelte';
	import MediaCommandsSection from './MediaCommandsSection.svelte';
	import VideoSourceStatus from './VideoSourceStatus.svelte';
	import WebcamSettingsEditor from './WebcamSettingsEditor.svelte';
	import WebPageControls from './WebPageControls.svelte';
	import ShaderUniforms from '../shader/ShaderUniforms.svelte';
	let {
		node,
		defaultHeader,
		defaultContent,
		defaultChildren,
		collapsed = false
	}: {
		node: UiNodeDto;
		defaultHeader?: Snippet<[Snippet?]>;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
		collapsed?: boolean;
	} = $props();
	const selection = useDocumentSelection();
	const session = $derived(appState.session);
	const parentId = $derived(session?.graph.state.parentById.get(node.node_id));
	const fx = $derived(parentId == null ? null : session?.getNodeData(parentId));
	const isEffect = $derived(fx?.node_type === 'mapgyver.media.fx');
	const isFxManager = $derived(node.node_type === 'mapgyver.media.fx');
	const fxIndex = $derived(isEffect ? (fx?.children.indexOf(node.node_id) ?? -1) : -1);
	const parametersOnly = (child: UiNodeDto) =>
		(child.decl_id === 'parameters' && !isEffect) ||
		child.decl_id === 'app_control' ||
		['mapgyver.composition.placement.v3', 'mapgyver.ndi.audio_route'].includes(child.node_type);
	let snapshot = $state<ChannelSnapshot | null>(null),
		pending = $state(false),
		error = $state('');
	let owner = $state.raw<{ session: typeof session; generation: number } | null>(null);
	let read = 0,
		disposed = false;
	const channel = $derived(
		session?.status === 'connected' &&
			!session.loading.visible &&
			owner?.session === session &&
			owner.generation === session.snapshotGeneration &&
			snapshot?.reference.channel === node.uuid &&
			!collapsed
			? snapshot
			: null
	);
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
	async function copyShader(event: MouseEvent) {
		const current = session;
		if (!current || busy || !(event.currentTarget instanceof HTMLElement)) return;
		const id = node.node_id;
		const generation = current.snapshotGeneration;
		const parents = current.graph.state.parentById;
		const readNode = (id: number) => current.getNodeData(id);
		let root = readNode(id);
		while (root && root.node_type !== 'mapgyver.media.manager')
			root = readNode(parents.get(root.node_id) ?? -1);
		if (!root) return;
		const canCopy = (candidate: UiNodeDto) => {
			if (mediaIconKind(candidate, readNode) !== 'Shader') return false;
			const children = candidate.children.map(readNode);
			return (
				children.filter((child) => child?.node_type === 'mapgyver.media.channel.v2').length === 1 &&
				children.every(
					(child) =>
						child?.decl_id === 'parameters' ||
						child?.node_type === 'mapgyver.media.channel.v2' ||
						(child?.node_type === 'mapgyver.media.fx' && child.children.length === 0)
				)
			);
		};
		const result = await openNodePickerModal({
			rootNode: root,
			title: 'Copy Shader Media into FX',
			clearable: false,
			nodeFilter: canCopy,
			nodeVisibilityFilter: (candidate) =>
				candidate.node_type === 'mapgyver.media.folder' || canCopy(candidate),
			anchorElement: event.currentTarget
		});
		if (
			result.kind !== 'pick' ||
			session !== current ||
			generation !== current.snapshotGeneration ||
			busy ||
			current.getNodeData(id)?.uuid !== node.uuid
		)
			return;
		await sendDuplicateNodeIntent(
			result.node.node_id,
			id,
			current.getNodeData(id)?.children.at(-1)
		);
	}
	async function refresh() {
		const current = session,
			id = ++read;
		if (
			!current ||
			current.status !== 'connected' ||
			current.loading.visible ||
			collapsed ||
			node.node_type !== 'mapgyver.media.channel.v2'
		) {
			snapshot = null;
			owner = null;
			return;
		}
		if (current.hasActiveEditSession) return;
		const parentId = current.graph.state.parentById.get(node.node_id);
		const parent = parentId == null ? null : current.getNodeData(parentId);
		if (parent?.node_type !== 'mapgyver.media.v11') return;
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
				owner = result.snapshot ? { session: current, generation } : null;
				error = '';
			}
		} catch (cause) {
			if (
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
		const current = session;
		void node.uuid;
		void collapsed;
		if (current) {
			void current.currentHistoryStateId;
			void current.snapshotGeneration;
			void current.status;
			void current.loading.visible;
			void current.hasActiveEditSession;
			void current.editSessionEpoch;
			void current.getCustomEventSequence(MEDIA_NAMESPACE);
		}
		untrack(() => {
			void refresh();
		});
	});
	onDestroy(() => {
		disposed = true;
		++read;
	});
</script>

{#snippet channelActions()}
	{#if isFxManager}
		<IconButton
			icon={copyIcon}
			label="Copy Shader Media into FX"
			disabled={busy}
			onclick={copyShader} />
	{/if}
	{#if isEffect && fx}
		<IconButton
			icon={shaderIcon}
			label="Inspect effect"
			disabled={busy}
			onclick={() => session?.selectNode(node.node_id)} />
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
{@render defaultHeader?.(channelActions)}
{#snippet content()}
	{#if node.node_type === 'mapgyver.matrix.cell.v5'}
		{@render defaultChildren?.(
			'',
			(child) =>
				child.node_type === 'mapgyver.media.v11' ||
				child.node_type === 'mapgyver.media.reference.v4'
		)}
	{/if}
	{@render defaultChildren?.('', parametersOnly)}
	{#if isEffect}
		{@render defaultChildren?.('', (child) => child.node_type === 'mapgyver.media.channel.v2')}
	{:else if isFxManager}
		{@render defaultChildren?.('', (child) => child.node_type === 'mapgyver.media.v11')}
	{:else if node.node_type === 'mapgyver.media.v11'}
		{#key node.uuid}<ChannelsSection {node} {defaultChildren} />{/key}
	{:else if node.node_type === 'mapgyver.media.reference.v4' && !collapsed}
		{#key node.uuid}<ReferenceChannelsSection {node} />{/key}
	{/if}
	{#if !isEffect}
		{@render defaultChildren?.('', (child) => child.node_type === 'mapgyver.media.fx')}
	{/if}
	<div class="properties" class:channel-properties={node.node_type === 'mapgyver.media.channel.v2'}>
		{#if channel?.definition.source.kind === 'Video'}
			<VideoSourceStatus reference={channel.reference} file={channel.definition.source.file} />
		{:else if session && channel?.definition.source.kind === 'Webcam'}
			{#key `${session.snapshotGeneration}:${node.uuid}`}
				<WebcamSettingsEditor
					{session}
					reference={channel.reference}
					settings={channel.definition.source.settings}
					{busy}
					configure={(settings) =>
						edit({
							kind: 'ConfigureChannel',
							reference: channel.reference,
							source: { kind: 'Webcam', settings }
						})} />
			{/key}
		{:else if session && channel?.definition.source.kind === 'Shader'}
			{#key `${session.snapshotGeneration}:${node.uuid}`}
				<ShaderUniforms {session} reference={channel.reference} {node} inInspector />
			{/key}
		{:else if session && channel?.definition.source.kind === 'Web'}
			{#key `${session.snapshotGeneration}:${node.uuid}`}
				<WebPageControls {session} reference={channel.reference} {node} inInspector />
			{/key}
		{/if}
		{#if error}<p role="alert">{error}</p>{/if}
		{#if node.node_type === 'mapgyver.media.manager'}
			<MediaCommandsSection {node} {defaultChildren} disabled={busy} />
			<AssetLocatorForm
				disabled={busy}
				submitLabel="Import Picture"
				submit={(locator) => edit({ kind: 'ImportPicture', locator, target: null, label: null })} />
			<MediaScriptsSection
				{node}
				{defaultChildren}
				disabled={busy}
				oncreate={async () => {
					const select = selection.capture();
					const result = await edit({ kind: 'CreateScript', label: null });
					if (result?.kind === 'ScriptCreated') select(result.script);
				}} />
		{/if}
		{#if node.node_type === ASSET_NODE_TYPE}
			<IconButton
				icon={reloadIcon}
				label="Reload asset"
				disabled={busy}
				onclick={() => edit({ kind: 'ReloadAsset', asset: node.uuid })} />
		{/if}
	</div>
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
	:global(.fx-up img) {
		transform: rotate(-90deg);
	}
	:global(.fx-down img) {
		transform: rotate(90deg);
	}
</style>
