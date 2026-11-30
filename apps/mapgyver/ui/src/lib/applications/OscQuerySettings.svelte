<script lang="ts">
	import type { Snippet } from 'svelte';
	import { appState, IconButton, type NodeInspectorChildFilter, type UiNodeDto } from 'golden_ui';
	import refreshIcon from 'golden_ui/style/icons/reset.svg';
	import OscQueryTree from './OscQueryTree.svelte';
	import { inspectOscQuery, oscQueryTree, type OscQuerySnapshot } from './oscquery';

	let {
		node,
		collapsed,
		defaultHeader,
		defaultContent,
		defaultChildren
	}: {
		node: UiNodeDto;
		collapsed: boolean;
		defaultHeader?: Snippet;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
	} = $props();

	const session = $derived(appState.session);
	const parent = (node: UiNodeDto | null | undefined) => {
		const id = node && session?.graph.state.parentById.get(node.node_id);
		return id == null ? null : (session?.getNodeData(id) ?? null);
	};
	const owner = $derived(parent(parent(node)));
	const field = (name: string) =>
		node.children
			.map((id) => session?.getNodeData(id))
			.find((child) => child?.decl_id === `parameters/oscquery/${name}`);
	const modeNode = $derived(field('oscquery_mode'));
	const serviceNode = $derived(field('oscquery_service'));
	const portNode = $derived(field('oscquery_port'));
	const mode = $derived(
		modeNode?.data.kind === 'parameter' && modeNode.data.param.value.kind === 'enum'
			? modeNode.data.param.value.value
			: ''
	);
	const selected = $derived(
		serviceNode?.data.kind === 'parameter' && serviceNode.data.param.value.kind === 'str'
			? serviceNode.data.param.value.value
			: ''
	);
	const port = $derived(
		portNode?.data.kind === 'parameter' && portNode.data.param.value.kind === 'int'
			? portNode.data.param.value.value
			: 0
	);
	let snapshot = $state.raw<OscQuerySnapshot | null>(null);
	let error = $state('');
	let refreshToken = $state(0);
	let receivedRefresh = 0;
	let lastSettings = '';
	let pages = $state([0]);
	const tree = $derived(oscQueryTree(snapshot?.parameters ?? []));

	$effect(() => {
		const current = session;
		const control = owner?.uuid;
		const generation = current?.snapshotGeneration;
		const start = pages.at(-1) ?? 0;
		const refresh = refreshToken !== receivedRefresh;
		const settings = [control, mode, selected, port].join('\0');
		snapshot = null;
		error = '';
		if (lastSettings !== settings) {
			lastSettings = settings;
			if (start !== 0) {
				pages = [0];
				return;
			}
		}
		if (
			!current ||
			!control ||
			current.status !== 'connected' ||
			current.loading.visible ||
			collapsed
		)
			return;
		let disposed = false;
		let timer: ReturnType<typeof setTimeout> | undefined;
		async function read(sendRefresh: boolean) {
			try {
				const result = await inspectOscQuery(current!, control!, start, sendRefresh);
				if (
					!disposed &&
					session === current &&
					current!.snapshotGeneration === generation &&
					owner?.uuid === control &&
					settings === [control, mode, selected, port].join('\0')
				) {
					snapshot = result;
					error = '';
				}
			} catch (cause) {
				if (!disposed) error = String(cause);
			} finally {
				if (!disposed) timer = setTimeout(() => void read(false), 1000);
			}
		}
		receivedRefresh = refreshToken;
		void read(refresh);
		return () => {
			disposed = true;
			clearTimeout(timer);
		};
	});

	async function selectServer(id: string) {
		const current = session;
		const parameter = serviceNode;
		if (
			!current ||
			!parameter ||
			parameter.data.kind !== 'parameter' ||
			parameter.data.param.read_only
		)
			return;
		try {
			await current.sendIntent({
				kind: 'setParam',
				node: parameter.node_id,
				value: { kind: 'str', value: id },
				behaviour: 'Append'
			});
			pages = [0];
		} catch (cause) {
			error = String(cause);
		}
	}
</script>

{@render defaultHeader?.()}
{#snippet content()}
	{@render defaultChildren?.(
		'',
		(child) =>
			child.decl_id.endsWith('/oscquery_mode') ||
			(mode === 'LocalPort' && child.decl_id.endsWith('/oscquery_port'))
	)}
	{#if mode === 'Service'}
		<label class="server">
			<span>Server</span>
			<select
				value={selected}
				disabled={serviceNode?.data.kind !== 'parameter' || serviceNode.data.param.read_only}
				onchange={(event) => void selectServer(event.currentTarget.value)}>
				<option value="">Select a server</option>
				{#if selected && !snapshot?.services.some((service) => service.id === selected)}
					<option value={selected}>{selected}</option>
				{/if}
				{#each snapshot?.services ?? [] as service (service.id)}
					<option value={service.id}>{service.label}</option>
				{/each}
			</select>
		</label>
	{/if}
	<div class="status">
		<span role="status">
			{error ||
				snapshot?.detail ||
				(snapshot?.status === 'Waiting' || !snapshot
					? 'Looking for OSCQuery server'
					: snapshot.status)}
		</span>
		<IconButton
			icon={refreshIcon}
			label="Refresh OSCQuery catalog"
			onclick={() => {
				pages = [0];
				refreshToken += 1;
			}} />
	</div>
	{#if snapshot?.status === 'Connected'}
		{#if snapshot.parameters.length}
			<OscQueryTree folder={tree} />
		{:else}
			<p>No parameters</p>
		{/if}
		{#if pages.length > 1 || snapshot.next != null}
			<div class="pages">
				<button disabled={pages.length < 2} onclick={() => (pages = pages.slice(0, -1))}
					>Previous</button>
				<button
					disabled={snapshot.next == null}
					onclick={() => {
						if (snapshot?.next != null) pages = [...pages, snapshot.next];
					}}>Next</button>
			</div>
		{/if}
	{/if}
{/snippet}
{@render defaultContent?.(content)}

<style>
	.status,
	.server,
	.pages {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
		padding: 0.25rem 0.35rem;
	}

	select {
		min-width: 0;
		width: 55%;
		font: inherit;
		color: inherit;
		background: var(--color-background, #24262a);
	}
</style>
