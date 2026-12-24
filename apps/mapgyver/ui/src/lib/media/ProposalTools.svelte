<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ConfirmationDialog, type ExtensionViewToolsProps } from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import { onDestroy } from 'svelte';

	type Tool = { id: string; label: string };
	type Binding = { media: string; tools: Tool[] };
	type Address = { handle: string; fields: string[] };
	type Snapshot = {
		items: { handle: string; label: string; root: string }[];
		fields: { at: Address; label: string; value: unknown }[];
	};
	type Review = {
		changes: { kind: string; at?: Address; handle?: string; label?: string }[];
		before: Snapshot;
		after: Snapshot;
	};

	const { view, session, invokeAction }: ExtensionViewToolsProps = $props();
	const plugin = 'plugin:mapgyver-media-preview|';
	const componentId = $props.id();
	const titleId = componentId + '-proposal';
	let binding = $state<Binding | null>(null);
	let review = $state<{ title: string; token: string; data: Review }>();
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

	const request = <T,>(media: string, request: unknown, extra = {}) =>
		invoke<T>(plugin + 'media_proposal', { media, request, ...extra });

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
			} | null;
			if (closed) return;
			const staged = await request<{ review: string }>(media, {
				kind: 'preview',
				session: started.session,
				changes: proposal?.changes
			});
			if (closed) return;
			const data = await request<Review>(media, { kind: 'inspect', review: staged.review });
			if (!closed) review = { title: tool.label, token: staged.review, data };
		} catch (cause) {
			discard();
			if (!closed) error = String(cause);
		} finally {
			busy = false;
		}
	}

	async function apply() {
		if (closed || !review || !pending || busy) return;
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

	function field(snapshot: Snapshot, at: Address) {
		return snapshot.fields.find(
			(f) =>
				f.at.handle === at.handle &&
				f.at.fields.length === at.fields.length &&
				f.at.fields.every((name, i) => name === at.fields[i])
		);
	}
	const label = (snapshot: Snapshot, handle?: string) =>
		snapshot.items.find((item) => item.handle === handle)?.label;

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
				{ id: 'apply', label: 'Apply changes', tone: 'primary', disabled: busy, action: apply },
				{ id: 'discard', label: 'Discard', defaultFocus: true, disabled: busy, action: discard }
			]}>
			<ul class="changes" aria-label="Proposed changes">
				{#each review.data.changes as change}
					{@const handle = change.at?.handle ?? change.handle}
					{@const before = change.at && field(review.data.before, change.at)}
					{@const after = change.at && field(review.data.after, change.at)}
					<li>
						<strong>{change.kind}</strong>
						{label(review.data.after, handle) ?? label(review.data.before, handle) ?? change.label}
						{after?.label ?? before?.label ?? ''}
						{#if before && after}
							<code>{JSON.stringify(before.value)} → {JSON.stringify(after.value)}</code>
						{/if}
					</li>
				{/each}
			</ul>
		</ConfirmationDialog>
	</div>
{/if}

<style>
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		padding: 0.4rem;
	}
	.tools p {
		flex-basis: 100%;
		margin: 0;
	}
	.changes {
		max-height: 45vh;
		overflow: auto;
		overflow-wrap: anywhere;
		padding-inline-start: 1.5rem;
	}
	.changes code {
		display: block;
	}
</style>
