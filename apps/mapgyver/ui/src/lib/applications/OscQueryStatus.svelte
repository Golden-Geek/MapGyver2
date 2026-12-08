<script lang="ts">
	import { appState, type UiNodeDto } from 'golden_ui';
	import LifecycleBadge from './LifecycleBadge.svelte';

	let {
		owner,
		isControl = false,
		hideOffline = false
	}: {
		owner: string;
		isControl?: boolean;
		hideOffline?: boolean;
	} = $props();
	const session = $derived(appState.session);
	const graph = $derived(session?.graph.state);
	function child(parent: UiNodeDto | undefined, declaration: string) {
		if (!parent || !graph) return undefined;
		for (const id of graph.structuralChildrenById.get(parent.node_id) ?? []) {
			const node = graph.nodesById.get(id);
			if (node?.decl_id === declaration) return node;
		}
		return undefined;
	}
	function value(node: UiNodeDto | undefined) {
		return node?.data.kind === 'parameter' ? node.data.param.value : undefined;
	}
	const node = $derived(graph?.nodesById.getByUuid(owner));
	const control = $derived(isControl ? node : child(node, 'app_control'));
	const parameters = $derived(child(control, 'parameters'));
	const file = $derived(value(child(parameters, 'parameters/app_file')));
	const stateValue = $derived(value(child(parameters, 'parameters/state')));
	const state = $derived(stateValue?.kind === 'enum' ? stateValue.value : 'Offline');
	const feedback = $derived(
		value(child(child(parameters, 'parameters/oscquery'), 'parameters/oscquery/oscquery_connected'))
	);
	const connected = $derived(feedback?.kind === 'bool' && feedback.value);
	const warning = $derived(
		state === 'Running' && !connected
			? control?.meta.presentation?.warnings?.find(
					(warning) => warning.id === 'oscquery-connection'
				)
			: undefined
	);
	const label = $derived(
		connected ? 'OSCQuery connected' : warning ? 'OSCQuery unavailable' : 'OSCQuery not connected'
	);
</script>

{#if session?.status === 'connected' && !session.loading.visible && file?.kind === 'file' && file.value}
	{#if state === 'Launching' || state === 'Quitting'}
		<LifecycleBadge state={state === 'Launching' ? 'launching' : 'quitting'} />
	{:else if !hideOffline || connected || warning}
		<span
			class="oscquery-status"
			class:connected
			class:unavailable={!connected && !!warning}
			role="img"
			aria-label={label}
			title={!connected && warning ? warning.message : label}>
			<svg
				viewBox="0 0 16 16"
				aria-hidden="true"
				fill="none"
				stroke="currentColor"
				stroke-width="1.5"
				stroke-linecap="round"
				stroke-linejoin="round">
				<circle cx="8" cy="8" r="6" />
				{#if connected}<path d="m5 8 2 2 4-4" />
				{:else if warning}<path d="M8 5v3.5m0 2.5h.01" />
				{:else}<path d="M6 8h4" />{/if}
			</svg>
		</span>
	{/if}
{/if}

<style>
	.oscquery-status {
		display: inline-flex;
		flex: none;
		align-items: center;
		color: var(--gc-color-node-inactive);
	}
	.connected {
		color: var(--gc-color-node-enabled);
	}
	.unavailable {
		color: var(--gc-color-warning);
	}
	svg {
		inline-size: 0.95rem;
		block-size: 0.95rem;
	}
</style>
