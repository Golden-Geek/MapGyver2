<script lang="ts">
	import { appState, IconButton, type NodeInspectorComponentProps } from 'golden_ui';
	import addIcon from 'golden_ui/style/icons/add.svg';
	import arrowIcon from 'golden_ui/style/icons/arrow.svg';
	import playIcon from 'golden_ui/style/icons/play.svg';
	import updateIcon from 'golden_ui/style/icons/reset.svg';
	import removeIcon from 'golden_ui/style/icons/panels/close.svg';
	import { invokeMediaEdit } from '../media/operations';
	import { mediaIconKind } from '../icons/media-kind';
	import type { MatrixPresetEdit } from '../media/generated/MatrixPresetEdit';

	let { node, defaultHeader, defaultContent, defaultChildren }: NodeInspectorComponentProps =
		$props();
	const collection = $derived(node.node_type === 'mapgyver.matrix.presets');
	const session = $derived(appState.session);
	const media = $derived.by(() => {
		if (!session) return null;
		const parent = (id: number) =>
			session?.getNodeData(session.graph.state.parentById.get(id) ?? -1);
		const container = collection ? node : parent(node.node_id);
		const parameters = container && parent(container.node_id);
		const owner = parameters && parent(parameters.node_id);
		return owner && mediaIconKind(owner, (id) => session?.getNodeData(id)) === 'Matrix'
			? owner.uuid
			: null;
	});

	const PAGE_SIZE = 32;
	let pending = $state(false);
	let feedback = $state.raw<{ node: string; generation: number; message: string } | null>(null);
	let page = $state(0);
	const pages = $derived(Math.max(1, Math.ceil(node.children.length / PAGE_SIZE)));
	const currentPage = $derived(Math.min(page, pages - 1));
	const visible = $derived(
		new Set(node.children.slice(currentPage * PAGE_SIZE, (currentPage + 1) * PAGE_SIZE))
	);
	const busy = $derived(
		!media ||
			pending ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.hasActiveEditSession
	);
	const list = $derived(collection ? 'configurations' : 'members');

	async function apply(edit: MatrixPresetEdit) {
		const current = session;
		if (!current || !media || busy) return;
		const id = node.uuid,
			generation = current.snapshotGeneration;
		const nextPage = edit.kind === 'Capture' ? Math.floor(node.children.length / PAGE_SIZE) : 0;
		const stillCurrent = () =>
			session === current && current.snapshotGeneration === generation && node.uuid === id;
		pending = true;
		feedback = null;
		try {
			await invokeMediaEdit(current, { kind: 'Matrix', media, edit: { kind: 'Preset', edit } });
			if (stillCurrent() && (edit.kind === 'Capture' || edit.kind === 'Update')) page = nextPage;
		} catch (cause) {
			if (stillCurrent()) feedback = { node: id, generation, message: String(cause) };
		} finally {
			pending = false;
		}
	}
</script>

{#snippet actions()}
	{#if collection}
		<IconButton
			icon={addIcon}
			label="Capture configuration"
			title="Capture configuration"
			disabled={busy}
			onclick={() => apply({ kind: 'Capture', label: null })} />
	{:else}
		<IconButton
			icon={playIcon}
			label="Recall configuration"
			title="Recall configuration"
			disabled={busy}
			onclick={() => apply({ kind: 'Recall', preset: node.uuid })} />
		<IconButton
			icon={updateIcon}
			label="Update from current Matrix"
			title="Update from current Matrix"
			disabled={busy}
			onclick={() => apply({ kind: 'Update', preset: node.uuid })} />
		<IconButton
			icon={removeIcon}
			label="Delete configuration"
			tone="danger"
			title="Delete configuration"
			disabled={busy}
			onclick={() => apply({ kind: 'Delete', preset: node.uuid })} />
	{/if}
{/snippet}

{@render defaultHeader?.(actions)}
{#if feedback && feedback.node === node.uuid && feedback.generation === session?.snapshotGeneration}
	<p class="feedback" role="alert">{feedback.message}</p>
{/if}
{#snippet content()}
	{#if pages > 1}
		<div class="paging">
			<IconButton
				icon={arrowIcon}
				class="previous"
				label={`Previous ${list}`}
				disabled={currentPage === 0}
				onclick={() => (page = currentPage - 1)} />
			<span>{currentPage + 1} / {pages}</span>
			<IconButton
				icon={arrowIcon}
				label={`Next ${list}`}
				disabled={currentPage + 1 === pages}
				onclick={() => (page = currentPage + 1)} />
		</div>
	{/if}
	{@render defaultChildren?.('', (child) => visible.has(child.node_id))}
{/snippet}
{@render defaultContent?.(content)}

<style>
	.paging {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		padding: 0.25rem 0.5rem;
	}
	.paging :global(.previous img) {
		transform: rotate(180deg);
	}
	.feedback {
		margin: 0.25rem 0.5rem;
	}
</style>
