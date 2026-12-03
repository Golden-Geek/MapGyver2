<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import { appState, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
	import { useVideoStatus } from '../runtime/context.svelte';
	import { invokeScreenEdit } from './operations';
	import { SCREEN_NAMESPACE } from './generated/constants';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
	import { createRowState, ScreenRowReader } from './row-reader';
	import { createUserItemAndSelect } from 'golden_ui/store/ui-intents';
	import type { UiCreatableUserItem } from 'golden_ui';
	import { useDocumentSelection } from '../selection.svelte';
	import type { MaskShape } from './generated/MaskShape';
	let { node }: { node: UiNodeDto } = $props();
	const rowState = $state(createRowState());
	const video = useVideoStatus();
	const selection = useDocumentSelection();
	const shapes: MaskShape[] = ['Rectangle', 'Circle', 'Bezier'];
	const maskType = 'mapgyver.screen.mask';
	const screen = $derived(node.node_type === 'mapgyver.screen');
	const surface = $derived(node.node_type === 'mapgyver.surface');
	const items = $derived(
		(node.node_type === maskType ? [] : (node.creatable_user_items ?? [])).flatMap((item) =>
			item.node_type === maskType
				? shapes.map((shape) => ({
						...item,
						node_type: `${maskType}:${shape}`,
						label: `${shape} Mask`
					}))
				: [item]
		)
	);
	let createError = $state('');
	async function create(item: UiCreatableUserItem) {
		const session = appState.session;
		if (!session) return;
		createError = '';
		const shape = shapes.find((shape) => item.node_type === `${maskType}:${shape}`);
		if (!shape) {
			await createUserItemAndSelect(node.node_id, item, 'created');
			return;
		}
		const select = selection.capture();
		try {
			const result = await invokeScreenEdit(session, { kind: 'AddMask', screen: node.uuid, shape });
			if (result.kind === 'MaskCreated') select(result.mask);
		} catch (error) {
			createError = String(error);
		}
	}
	const reader = new ScreenRowReader<WorkbenchSession>(rowState, async (session, node) => {
		const result = await invokeScreenEdit(session, { kind: 'InspectRow', node });
		if (result.kind !== 'Row') throw new Error('Unexpected Screen row response');
		return result.snapshot;
	});
	$effect(() => {
		const session = appState.session;
		if (session) {
			void session.status;
			void session.loading.visible;
			void session.snapshotGeneration;
			if (!session.hasActiveEditSession) void session.currentHistoryStateId;
			void session.editSessionEpoch;
			void session.getCustomEventSequence(SCREEN_NAMESPACE);
			void session.getCustomEventSequence(MEDIA_NAMESPACE);
		}
		const uuid = node.uuid;
		if (screen || surface) untrack(() => reader.refresh(session, uuid));
	});
	onDestroy(() => reader.dispose());
	const row = $derived(rowState.snapshot);
	const runtime = $derived(video.status?.screens.find((screen) => screen.screen === node.uuid));
	const extent = $derived(runtime?.extent ?? row?.extent);
	const title = $derived(
		[
			row?.detail,
			extent ? `${extent.width} × ${extent.height}` : '',
			row?.enabled === false ? 'Disabled' : '',
			runtime ? `${runtime.state}; API-accepted output FPS, not display scanout` : '',
			runtime?.error,
			rowState.error
		]
			.filter(Boolean)
			.join('\n')
	);
</script>

{#if screen || surface}<span
		class="row-details"
		class:screen={node.node_type === 'mapgyver.screen'}
		aria-label={node.node_type === 'mapgyver.screen'
			? 'Screen output details'
			: 'Surface source details'}
		{title}>
		<span class="detail">{row?.detail ?? (rowState.error ? 'Unavailable' : '…')}</span>
		{#if extent}<span class="resolution">{extent.width} × {extent.height}</span>{/if}
		{#if node.node_type === 'mapgyver.screen'}<span class="fps"
				>{runtime?.accepted_fps == null ? '—' : runtime.accepted_fps.toFixed(1)} fps</span
			>{/if}
	</span>{/if}
{#if items.length}
	<NodeAddButton
		{node}
		{items}
		onCreateItem={create}
		disabled={appState.session?.status !== 'connected' ||
			appState.session.loading.visible ||
			appState.session.hasActiveEditSession} />
{/if}
{#if createError}<span role="alert" title={createError}>Could not add mask</span>{/if}

<style>
	.row-details {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		max-width: 24rem;
		font-size: 0.7rem;
		color: var(--gc-color-text-muted, var(--gc-color-text));
		font-variant-numeric: tabular-nums;
	}
	.detail {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.resolution,
	.fps {
		white-space: nowrap;
	}
	@container (max-width: 28rem) {
		.detail {
			max-width: 8rem;
		}
	}
	@container (max-width: 20rem) {
		.screen .detail,
		.screen .resolution {
			display: none;
		}
	}
</style>
