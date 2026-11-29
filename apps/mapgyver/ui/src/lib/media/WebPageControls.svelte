<script lang="ts">
	import { untrack } from 'svelte';
	import { IconButton, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import addIcon from 'golden_ui/style/icons/node/add.svg';
	import deleteIcon from 'golden_ui/style/icons/delete.svg';
	import type { ChannelReference } from './generated/ChannelReference';
	import type { MediaEdit } from './generated/MediaEdit';
	import type { WebControlRow } from './generated/WebControlRow';
	import { invokeMediaEdit } from './operations';

	let {
		session,
		reference,
		node,
		inInspector = false
	}: {
		session: WorkbenchSession;
		reference: ChannelReference;
		node: UiNodeDto;
		inInspector?: boolean;
	} = $props();
	const fields = $derived(
		node.children
			.map((id) => session.getNodeData(id))
			.find((child) => child?.decl_id === 'parameters')
			?.children.map((id) => session.getNodeData(id)) ?? []
	);
	function field(name: string) {
		const field = fields.find((child) => child?.decl_id === `parameters/${name}`);
		const value = field?.data.kind === 'parameter' ? field.data.param.value : null;
		return value?.kind === 'enum' || value?.kind === 'str' || value?.kind === 'file'
			? value.value
			: '';
	}
	const mode = $derived(field('web_input'));
	const source = $derived(field(mode === 'Local HTML' ? 'web_file' : 'web_url'));
	const exposed = $derived(
		fields.filter(
			(child): child is UiNodeDto =>
				child?.data.kind === 'parameter' && child.decl_id.startsWith('parameters/web_page/')
		)
	);
	const membership = $derived(exposed.map((child) => child.uuid).join(','));
	let open = $state(untrack(() => inInspector));
	let document = $state<string | null>(null);
	let rows = $state.raw<WebControlRow[]>([]);
	let inspected = $state('');
	let requested = $state('');
	const sourceKey = $derived(`${mode}:${source}`);
	const ready = $derived(inspected === sourceKey && document !== null);
	const available = $derived(ready ? rows.filter((row) => !row.added) : []);
	let pending = $state(false);
	const busy = $derived(
		pending ||
			session.hasActiveEditSession ||
			session.status !== 'connected' ||
			session.loading.visible
	);
	let error = $state('');

	$effect(() => {
		const current = reference;
		const connection = session;
		const currentSource = sourceKey;
		void membership;
		if (!open || !source || connection.status !== 'connected' || connection.loading.visible) return;
		let disposed = false;
		let timer: ReturnType<typeof setTimeout>;
		async function poll() {
			try {
				const result = await invokeMediaEdit(connection, {
					kind: 'InspectWebControls',
					reference: current
				});
				if (disposed || result.kind !== 'WebControls') return;
				document = result.document;
				rows = result.rows;
				inspected = currentSource;
			} catch {
				if (!disposed) {
					document = null;
					rows = [];
				}
			} finally {
				if (!disposed) timer = setTimeout(poll, 500);
			}
		}
		untrack(() => void poll());
		return () => {
			disposed = true;
			clearTimeout(timer);
		};
	});

	async function edit(intent: MediaEdit) {
		if (busy) return;
		pending = true;
		error = '';
		try {
			await invokeMediaEdit(session, intent);
			return true;
		} catch (cause) {
			error = cause instanceof Error ? cause.message : String(cause);
		} finally {
			pending = false;
		}
	}

	function add(id: string | null) {
		if (ready && document) void edit({ kind: 'AddWebControl', reference, document, id });
	}

	function remove(parameter: string | null) {
		void edit({ kind: 'RemoveSourceParameters', reference, parameter });
	}

	async function discover() {
		const current = sourceKey;
		if (await edit({ kind: 'DiscoverWebControls', reference })) requested = current;
	}
</script>

{#if source || exposed.length || error}
	<details class="page-parameters" class:inspector={inInspector} bind:open>
		<summary>Page Parameters</summary>
		<div class="controls">
			<div class="actions">
				{#if available.length}
					<button type="button" disabled={busy} onclick={() => add(null)}>Add All</button>
				{/if}
				{#if exposed.length}
					<button type="button" disabled={busy} onclick={() => remove(null)}>Clear All</button>
				{/if}
			</div>
			{#each available as row (row.id)}
				<div class="control">
					<span>{row.label}</span>
					<IconButton
						icon={addIcon}
						label={`Add ${row.label} to Inspector`}
						disabled={busy}
						onclick={() => add(row.id)} />
				</div>
			{/each}
			{#each exposed as parameter (parameter.uuid)}
				<div class="control">
					<span>{parameter.meta.label}</span>
					<IconButton
						icon={deleteIcon}
						label={`Remove ${parameter.meta.label}`}
						disabled={busy}
						onclick={() => remove(parameter.uuid)} />
				</div>
			{/each}
			{#if source && !ready}
				{#if requested === sourceKey}
					<span role="status">Waiting for the page to declare parameters…</span>
				{:else}
					<button class="discover" type="button" disabled={busy} onclick={discover}>
						Discover Page Parameters
					</button>
				{/if}
			{/if}
			{#if error}<span role="status">{error}</span>{/if}
		</div>
	</details>
{/if}

<style>
	details {
		padding: 0.25rem 0.4rem;
		font-size: 0.8rem;
	}
	summary {
		cursor: pointer;
	}
	.controls {
		display: grid;
		gap: 0.25rem;
		max-height: 9rem;
		padding-block: 0.25rem;
		overflow: auto;
	}
	.inspector .controls {
		max-height: none;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.35rem;
	}
	.actions:empty {
		display: none;
	}
	.discover {
		justify-self: start;
	}
	.control {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
		min-height: 1.5rem;
	}
</style>
