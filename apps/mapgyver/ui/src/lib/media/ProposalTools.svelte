<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ConfirmationDialog, type ExtensionViewToolsProps } from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import { onDestroy } from 'svelte';
	import ProposalChanges from './ProposalChanges.svelte';
	import {
		proposalPlugin as plugin,
		requestProposal as request,
		type ProposalReview
	} from './proposal-review';

	type Tool = { id: string; label: string };
	type Binding = { media: string; tools: Tool[] };

	const { view, session, invokeAction }: ExtensionViewToolsProps = $props();
	const componentId = $props.id();
	const titleId = componentId + '-proposal';
	let binding = $state<Binding | null>(null);
	let review = $state<{ title: string; token: string; data: ProposalReview }>();
	let busy = $state(false);
	let error = $state('');
	let closed = false;
	let pending: { media: string; token: string } | undefined;

	$effect(() => {
		if (!hasDesktopHost()) return;
		let current = true;
		void invoke<Binding | null>(plugin + 'media_proposal_tools', { view }).then(
			(result) => {
				if (current) binding = result;
			},
			() => {
				if (current) binding = null;
			}
		);
		return () => {
			current = false;
		};
	});

	function discard() {
		const previous = pending;
		pending = undefined;
		review = undefined;
		if (previous)
			void request(previous.media, { kind: 'discard', session: previous.token }).catch(() => {});
	}

	async function prepare(tool: Tool) {
		if (!binding || busy || review) return;
		const { media } = binding;
		busy = true;
		error = '';
		try {
			const graph = session.graph.state;
			const selected = session.selectedNodesIds.flatMap((id) => {
				const uuid = graph.nodesById.get(id)?.uuid;
				return uuid ? [uuid] : [];
			});
			const started = await request<{ session: string; snapshot: unknown }>(
				media,
				{ kind: 'begin' },
				{
					selected,
					tool: { view, id: tool.id }
				}
			);
			pending = { media, token: started.session };
			if (closed) return discard();
			const proposal = (await invokeAction(tool.id, started.snapshot)) as {
				changes?: unknown;
				review?: unknown;
				timelineAppend?: unknown;
			} | null;
			if (closed) return;
			const staged = await request<{ review: string }>(media, {
				kind: 'preview',
				session: started.session,
				changes: proposal?.changes,
				review: proposal?.review,
				timelineAppend: proposal?.timelineAppend
			});
			if (closed) return;
			const data = await request<ProposalReview>(media, { kind: 'inspect', review: staged.review });
			if (!closed) review = { title: tool.label, token: staged.review, data };
		} catch (cause) {
			discard();
			if (!closed) error = String(cause);
		} finally {
			busy = false;
		}
	}

	async function apply() {
		if (closed || !review?.data.canApply || !pending || busy) return;
		busy = true;
		error = '';
		try {
			await request(pending.media, { kind: 'apply', review: review.token });
			pending = undefined;
			review = undefined;
		} catch (cause) {
			discard();
			if (!closed) error = String(cause);
		} finally {
			busy = false;
		}
	}

	function mountReview(node: HTMLDivElement) {
		document.body.appendChild(node);
		return () => node.remove();
	}

	onDestroy(() => {
		closed = true;
		discard();
	});
</script>

{#if binding}
	<div class="tools" aria-label="Proposal tools">
		{#each binding.tools as tool (tool.id)}
			<button type="button" disabled={busy || !!review} onclick={() => prepare(tool)}>
				{tool.label}
			</button>
		{/each}
		{#if error}<p role="alert">{error}</p>{/if}
	</div>
{/if}

{#if review}
	<div {@attach mountReview}>
		<ConfirmationDialog
			open
			title={review.title}
			{titleId}
			actions={[
				{
					id: 'apply',
					label: 'Apply changes',
					tone: 'primary',
					disabled: busy || !review.data.canApply,
					action: apply
				},
				{ id: 'discard', label: 'Discard', defaultFocus: true, disabled: busy, action: discard }
			]}>
			<ProposalChanges review={review.data} />
		</ConfirmationDialog>
	</div>
{/if}

<style>
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		max-block-size: min(18rem, 40dvh);
		overflow-y: auto;
		padding: 0.4rem;
	}
	.tools p {
		flex-basis: 100%;
		margin: 0;
	}
</style>
