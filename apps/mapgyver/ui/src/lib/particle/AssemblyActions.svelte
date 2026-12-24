<script lang="ts">
	import { ConfirmationDialog, registerCommandHandler, type WorkbenchSession } from 'golden_ui';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
	import type { Assembly, Attachment } from './attachment-graph';

	let {
		session,
		media,
		assembly,
		selected,
		disabled,
		animated,
		refresh
	}: {
		session: WorkbenchSession;
		media: string;
		assembly: Assembly;
		selected: Attachment;
		disabled: boolean;
		animated: boolean;
		refresh?: () => Promise<void> | undefined;
	} = $props();

	type Item = { id: string; label: string; path: string };
	type Review = {
		rows: Item[];
		tracks: (Item & { target?: Item; property?: string; clip?: Item })[];
		links: {
			field: Item;
			target: Item;
			action: 'clear' | 'detach' | 'reparent' | 'blocked';
			next: Item | null;
		}[];
		blocked: boolean;
	};
	type Mode = 'subtree' | 'retain';
	const hasChildren = $derived(assembly.graph.some((row) => row.parent === selected.id));
	const label = $derived(session.getNodeData(selected.node)?.meta.label ?? 'object');
	let busy = $state(false);
	let error = $state('');
	let open = $state(false);
	let pending = $state.raw<{ request: ReturnType<typeof request>; review: Review } | null>(null);
	let mode = $state<Mode>('subtree');
	const review = $derived(pending?.review);
	let commands: HTMLDivElement;
	$effect(() => {
		const bind = (command: 'edit.duplicate' | 'edit.deleteSelection', run: () => Promise<void>) =>
			registerCommandHandler(
				command,
				() => {
					const focused = document.activeElement;
					if (
						!commands?.closest('.viewport-controls')?.contains(focused) ||
						focused?.closest('input, textarea, select, [contenteditable="true"]') ||
						session.selectedNodesIds.length !== 1 ||
						session.selectedNodeId !== selected.node
					)
						return false;
					if (!busy && !disabled && !open) void run();
					return true;
				},
				{ priority: 100 }
			);
		const copy = bind('edit.duplicate', duplicate);
		const remove = bind('edit.deleteSelection', () => inspect('subtree'));
		return () => {
			copy();
			remove();
		};
	});

	function request(mode: Mode | 'duplicate') {
		return { media, guard: assembly.guard, at: assembly.at, row: selected.id, mode };
	}
	function invoke(
		operation: string,
		payload: Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload']
	) {
		return session.invokeAppOperation({
			kind: 'invokeAppOperation',
			namespace: MEDIA_NAMESPACE,
			operation,
			payload
		});
	}
	async function duplicate() {
		if (busy || disabled) return;
		error = '';
		busy = true;
		try {
			const copy = (await invoke('editSpatialStructure', request('duplicate'))) as { row: string };
			await refresh?.();
			const row = session.graph.state.nodesById.getByUuid(copy.row);
			if (row) session.selectNode(row.node_id, 'REPLACE');
		} catch (e) {
			error = String(e);
		} finally {
			busy = false;
		}
	}
	async function inspect(choice: Mode) {
		if (busy || disabled) return;
		mode = choice;
		open = true;
		error = '';
		pending = null;
		busy = true;
		try {
			const snapshot = request(choice);
			const review = (await invoke('inspectSpatialRemoval', snapshot)) as Review;
			pending = { request: snapshot, review };
		} catch (e) {
			error = String(e);
		} finally {
			busy = false;
		}
	}
	async function remove() {
		if (!pending || pending.review.blocked || busy || disabled) return;
		busy = true;
		error = '';
		try {
			await invoke('editSpatialStructure', { ...pending.request, review: pending.review });
			close();
			await refresh?.();
		} catch (e) {
			error = String(e);
			pending = null;
		} finally {
			busy = false;
		}
	}
	function close() {
		open = false;
		pending = null;
		error = '';
	}
</script>

<div class="commands" bind:this={commands}>
	<button
		disabled={disabled || busy}
		title="Copy the assembly and its motion tracks"
		onclick={duplicate}>Duplicate subtree</button>
	<button
		disabled={disabled || busy}
		title="Review affected rows, tracks and references"
		onclick={() => inspect('subtree')}>Delete…</button>
</div>
{#if error && !open}<p role="alert">{error}</p>{/if}
{#if open}
	<ConfirmationDialog
		open
		title={'Delete ' + label + '?'}
		titleId="assembly-delete-title"
		errorMessage={error || null}
		actions={[
			{
				id: 'delete',
				label: mode === 'retain' ? 'Delete and reparent' : 'Delete subtree',
				tone: 'danger',
				disabled: disabled || busy || !review || review.blocked,
				action: remove
			},
			{ id: 'cancel', label: 'Cancel', defaultFocus: true, action: close }
		]}>
		<div class="review">
			{#if hasChildren}
				<fieldset disabled={busy || disabled}>
					<legend>Attached children</legend>
					<label
						><input
							type="radio"
							name="removal"
							checked={mode === 'subtree'}
							onchange={() => inspect('subtree')} /> Delete the whole subtree</label>
					<label
						><input
							type="radio"
							name="removal"
							checked={mode === 'retain'}
							onchange={() => inspect('retain')} /> Keep children and reparent them</label>
				</fieldset>
			{/if}
			{#if review}
				{#if mode === 'retain'}
					<p>
						Children move to the nearest surviving parent with their current world pose.{animated
							? ' Their animated paths may change.'
							: ''}
					</p>
				{/if}
				<strong>Objects to remove ({review.rows.length})</strong>
				<ul>
					{#each review.rows as row}<li title={row.path}>{row.label}</li>{/each}
				</ul>
				<strong>Tracks to remove ({review.tracks.length})</strong>
				{#if review.tracks.length}
					<ul>
						{#each review.tracks as track}
							<li title={track.path}>
								{#if track.target}{track.target.label} · {track.property}
									<small>({track.clip?.label} / {track.label})</small>{:else}{track.label}{/if}
							</li>
						{/each}
					</ul>
				{/if}
				<strong>References affected ({review.links.length})</strong>
				{#if review.links.length}
					<ul>
						{#each review.links as link}
							<li title={link.field.path}>
								{#if link.action === 'blocked'}Resolve before deleting
								{:else if link.action === 'detach'}Detach camera endpoint
								{:else if link.action === 'clear'}Clear link
								{:else}Reparent to {link.next?.label ?? 'scene root'}{/if}
								<br /><small>{link.field.path} → {link.target.label}</small>
							</li>
						{/each}
					</ul>
				{/if}
				{#if review.blocked}<p role="alert">
						Resolve the listed dependencies outside this edit before deleting.
					</p>{/if}
			{:else if busy}
				<p>Checking references…</p>
			{/if}
		</div>
	</ConfirmationDialog>
{/if}

<style>
	.commands {
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem;
	}
	.commands button {
		flex: 1 0 auto;
		padding: 0.32rem;
		border: 1px solid #8da6c34d;
		border-radius: 0.25rem;
		background: var(--gc-color-panel);
		color: inherit;
		font-size: 0.75rem;
	}
	.commands button:not(:disabled):hover {
		border-color: var(--gc-color-selection);
	}
	.review {
		display: grid;
		gap: 0.55rem;
		max-height: 55vh;
		overflow: auto;
		overflow-wrap: anywhere;
		line-height: 1.4;
	}
	fieldset {
		display: grid;
		gap: 0.35rem;
		border: 1px solid #8da6c34d;
		border-radius: 0.3rem;
	}
	label {
		display: flex;
		gap: 0.4rem;
		align-items: center;
	}
	input {
		accent-color: var(--gc-color-selection);
	}
	ul {
		padding-left: 1.25rem;
		margin: 0;
	}
	li + li {
		margin-top: 0.45rem;
	}
	p[role='alert'] {
		color: var(--gc-color-error, #ffacac);
		font-size: 0.8rem;
	}
</style>
