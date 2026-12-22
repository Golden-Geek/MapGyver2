<script lang="ts">
	import { resolveParameterEditor, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	let {
		controls,
		session,
		conflicts,
		detail,
		toggle,
		selection,
		enabled,
		ontoggle
	}: {
		controls: UiNodeDto[];
		session: WorkbenchSession;
		conflicts: Set<string>;
		detail: boolean;
		toggle: () => void;
		selection: number;
		enabled: boolean;
		ontoggle: () => void;
	} = $props();
</script>

<div class="layout" role="group" aria-label="Clip grouping">
	{#each controls as node (node.uuid)}
		{@const Editor = resolveParameterEditor(node, session.graph.state.nodesById)?.component}
		{@const param = node.data.kind === 'parameter' ? node.data.param : null}
		{#if Editor && param}
			<div class="field" data-clip-layout={node.decl_id}>
				<span>{node.meta.label}</span>
				<div class="control">
					<Editor
						{node}
						layoutMode="widget"
						accessibleLabel={node.meta.label}
						readOnly={detail ||
							session.status !== 'connected' ||
							session.historyBusy ||
							param.read_only ||
							param.control.mode !== 'manual'} />
				</div>
			</div>
		{/if}
	{/each}
	<button
		type="button"
		aria-pressed={detail}
		onclick={toggle}
		title="Inspect the original layers and clips without changing the saved grouping">
		{detail ? 'Return to grouping' : 'Show source clips'}
	</button>
	{#if selection > 1}
		<button type="button" onclick={ontoggle}
			>{enabled ? 'Disable' : 'Enable'} {selection} clips</button>
	{/if}
	{#if conflicts.size}
		<div role="status">
			{[...conflicts].slice(0, 2).join(' ')}{conflicts.size > 2
				? ' (+' + (conflicts.size - 2) + ')'
				: ''}
		</div>
	{/if}
</div>

<style>
	.layout,
	.field {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.layout {
		padding: 5px 7px;
		flex-wrap: wrap;
		gap: 6px 12px;
		border-bottom: 1px solid var(--timeline-divider);
		background: #ffffff06;
	}
	.field span {
		opacity: 0.82;
	}
	.control {
		width: 9rem;
		min-width: 0;
		height: 22px;
		display: grid;
		grid-template-columns: minmax(0, 1fr);
	}
	button {
		border: 1px solid #ffffff24;
		background: #ffffff0b;
		color: inherit;
		font: inherit;
		border-radius: 4px;
		padding: 3px 7px;
		cursor: pointer;
	}
	button:hover,
	button[aria-pressed='true'] {
		background: #ffffff21;
	}
	[role='status'] {
		color: #f5c27c;
		overflow-wrap: anywhere;
		max-width: 100%;
	}
</style>
