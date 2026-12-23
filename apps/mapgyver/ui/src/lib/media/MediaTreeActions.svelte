<script lang="ts">
	import { appState, IconButton, type UiNodeDto } from 'golden_ui';
	import { untrack } from 'svelte';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import { extensionEditor } from './editors';
	import { hasGeneration, openGeneration } from './generation.svelte';
	import generateIcon from '../icons/generate.svg';
	import NodeAddButton from 'golden_ui/components/common/NodeAddButton.svelte';
	import { mediaEditorsFor, openEditorIcon, openMediaEditor } from './editors';
	import { useMediaActivity } from './activity.svelte';
	import { mediaFxManager } from './tree';
	import fxIcon from '../icons/fx/fx.svg';
	let { node }: { node: UiNodeDto } = $props();
	const session = $derived(appState.session);
	const editors = $derived(session ? mediaEditorsFor(session, node) : []);
	const packageGeneration = $derived(session && extensionEditor(session, node)?.view.generation);
	let canGenerate = $state(false);
	$effect(() => {
		const current = session;
		const media = node.uuid;
		// Rows can mount before a project switch releases the intent barrier.
		void current?.graphTransitionRevision;
		canGenerate = false;
		if (
			!hasDesktopHost() ||
			!current ||
			current.status !== 'connected' ||
			current.loading.visible ||
			!packageGeneration
		)
			return;
		let live = true;
		untrack(
			() =>
				void hasGeneration(current, media)
					.then((ok) => {
						if (live) canGenerate = ok;
					})
					.catch(() => {})
		);
		return () => {
			live = false;
		};
	});
	const isLive = useMediaActivity();
	const mediaRow = $derived(
		['mapgyver.media', 'mapgyver.media.reference'].includes(node.node_type)
	);
	const hasFx = $derived(
		mediaRow && !!mediaFxManager(node, (id) => session?.getNodeData(id))?.children.length
	);
</script>

<span class="media-tree-actions">
	<span class="live-slot">
		{#if mediaRow && isLive(node.uuid)}
			<span class="media-live" role="img" aria-label="Live" title="Live · Rendering">
				<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
					<circle cx="8" cy="8" r="2" />
					<path
						d="M4.6 4.6a4.8 4.8 0 0 0 0 6.8l1.2-1.2a3.1 3.1 0 0 1 0-4.4zm6.8 0-1.2 1.2a3.1 3.1 0 0 1 0 4.4l1.2 1.2a4.8 4.8 0 0 0 0-6.8zM2.8 2.8a7.35 7.35 0 0 0 0 10.4L4 12a5.65 5.65 0 0 1 0-8zm10.4 0L12 4a5.65 5.65 0 0 1 0 8l1.2 1.2a7.35 7.35 0 0 0 0-10.4z" />
				</svg>
			</span>
		{/if}
	</span>
	<span class="fx-slot">
		{#if hasFx}
			<img src={fxIcon} alt="Has FX" title="Has FX" />
		{/if}
	</span>
	<span class="action-slot">
		{#if node.node_type === 'mapgyver.media.folder'}
			<NodeAddButton
				{node}
				disabled={session?.status !== 'connected' ||
					session.loading.visible ||
					session.hasActiveEditSession} />
		{:else}
			{#if canGenerate}
				<IconButton
					class="media-tree-open-editor"
					icon={generateIcon}
					label="Generate with AI"
					disabled={session?.hasActiveEditSession ?? true}
					onclick={(event) => {
						event.stopPropagation();
						if (session) openGeneration(session, node);
					}} />
			{/if}
			{#each editors as editor (editor.panelId)}
				<IconButton
					class="media-tree-open-editor"
					icon={editors.length > 1 ? editor.icon : openEditorIcon}
					label={editor.label}
					onclick={(event) => {
						event.stopPropagation();
						if (session) openMediaEditor(session, node, editor.panelId);
					}} />
			{/each}
		{/if}
	</span>
</span>

<style>
	.media-tree-actions {
		display: inline-grid;
		grid-template-columns: 1.25rem 1.25rem minmax(1.65rem, max-content);
		align-items: center;
		justify-items: center;
		gap: 0.15rem;
	}

	.live-slot,
	.fx-slot,
	.action-slot,
	.media-live {
		display: inline-flex;
	}

	.fx-slot > img {
		inline-size: 1rem;
		block-size: 1rem;
	}

	.media-live {
		color: var(--gc-color-success);
	}

	.media-live > svg {
		inline-size: 0.95rem;
		block-size: 0.95rem;
	}

	:global(.media-tree-open-editor > img) {
		inline-size: 1.05rem;
		block-size: 1.05rem;
		opacity: 0.58;
		transition: opacity 120ms ease-out;
	}

	:global(.media-tree-open-editor:is(:hover, :focus-visible) > img) {
		opacity: 1;
	}

	@media (prefers-reduced-motion: reduce) {
		:global(.media-tree-open-editor > img) {
			transition: none;
		}
	}
</style>
