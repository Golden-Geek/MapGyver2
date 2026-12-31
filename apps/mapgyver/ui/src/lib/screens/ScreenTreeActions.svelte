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
	import { expandMaskItem, maskItemShape, maskType } from './mask-creation';
	let { node }: { node: UiNodeDto } = $props();
	const rowState = $state(createRowState());
	const video = useVideoStatus();
	const selection = useDocumentSelection();
	const screen = $derived(node.node_type === 'mapgyver.screen');
	const surface = $derived(node.node_type === 'mapgyver.surface');
	const items = $derived(
		(node.node_type === maskType ? [] : (node.creatable_user_items ?? [])).flatMap(expandMaskItem)
	);
	let createError = $state('');
	async function create(item: UiCreatableUserItem) {
		const session = appState.session;
		if (!session) return;
		createError = '';
		const shape = maskItemShape(item);
		if (!shape) {
			await createUserItemAndSelect(node.node_id, item, 'created');
			return;
		}
		const select = selection.capture();
		try {
			const parentId = session.graph.state.parentById.get(node.node_id);
			const parent =
				parentId === undefined ? undefined : session.graph.state.nodesById.get(parentId);
			const result =
				surface && parent
					? await invokeScreenEdit(session, {
							kind: 'AddSurfaceMask',
							reference: { screen: parent.uuid, surface: node.uuid },
							shape
						})
					: await invokeScreenEdit(session, { kind: 'AddMask', screen: node.uuid, shape });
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
	const detail = $derived(row?.detail ?? (rowState.error ? 'Unavailable' : '…'));
	const fps = $derived(runtime?.accepted_fps == null ? '—' : runtime.accepted_fps.toFixed(1));
	let availableWidth = $state(0);
	let fpsWidth = $state(0);
	let resolutionWidth = $state(0);
	let detailWidth = $state(0);
	const resolutionEnd = $derived(fpsWidth + (extent ? resolutionWidth : 0));
	const showFps = $derived(fpsWidth > 0 && availableWidth >= fpsWidth);
	const showResolution = $derived(showFps && availableWidth >= resolutionEnd);
	const showDetail = $derived(showResolution && availableWidth >= resolutionEnd + detailWidth);
	let visibleFields = $state(0);
	$effect(() => {
		const count = showDetail ? 3 : showResolution ? 2 : showFps ? 1 : 0;
		// Apply visibility after the resize observer finishes delivering measurements.
		const frame = requestAnimationFrame(() => (visibleFields = count));
		return () => cancelAnimationFrame(frame);
	});
	const title = $derived(
		[
			row?.detail,
			extent ? `${extent.width} × ${extent.height}` : '',
			runtime?.accepted_fps == null ? '' : `${runtime.accepted_fps.toFixed(1)} fps`,
			row?.enabled === false ? 'Disabled' : '',
			runtime ? `${runtime.state}; API-accepted output FPS, not display scanout` : '',
			runtime?.error,
			rowState.error
		]
			.filter(Boolean)
			.join('\n')
	);
</script>

{#if screen}
	<span
		class="screen-details"
		aria-label="Screen output details"
		{title}
		bind:clientWidth={availableWidth}>
		<span class="screen-info-chip">
			<span class="fps" class:hidden={visibleFields < 1} bind:offsetWidth={fpsWidth}
				>{fps} fps</span>
			{#if extent}
				<span class="resolution" class:hidden={visibleFields < 2} bind:offsetWidth={resolutionWidth}
					>{extent.width} × {extent.height}</span>
			{/if}
			<span class="target" class:hidden={visibleFields < 3} bind:offsetWidth={detailWidth}
				>{detail}</span>
		</span>
	</span>
{:else if surface}
	<span class="surface-detail" aria-label="Surface source details" {title}>{detail}</span>
{/if}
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
	.screen-details,
	.surface-detail {
		font-size: 0.7rem;
		color: var(--gc-color-text-muted, var(--gc-color-text));
		font-variant-numeric: tabular-nums;
	}
	.surface-detail {
		min-width: 0;
		max-width: 24rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.screen-details {
		/* The row label takes its natural width before these metrics receive any space. */
		contain: inline-size;
		flex: 1 1 0;
		display: flex;
		justify-content: flex-end;
		align-items: center;
		min-height: 1lh;
	}
	.screen-info-chip {
		display: flex;
		position: relative;
		border-radius: 0.3rem;
		background: color-mix(in srgb, currentColor 9%, transparent);
		white-space: nowrap;
	}
	.screen-info-chip > span {
		flex: none;
		padding: 0.1rem 0.25rem;
	}
	.screen-info-chip > .hidden {
		/* Hidden fields retain their intrinsic widths for the next resize. */
		position: absolute;
		inset-inline-end: 0;
		visibility: hidden;
	}
	@container (max-width: 28rem) {
		.surface-detail {
			max-width: 8rem;
		}
	}
</style>
