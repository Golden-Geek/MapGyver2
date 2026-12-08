<script lang="ts">
	import { appState, IconButton } from 'golden_ui';
	import previousGroupIcon from '../icons/step-group-previous.svg';
	import nextGroupIcon from '../icons/step-group-next.svg';
	import previousColumnIcon from '../icons/step-previous.svg';
	import nextColumnIcon from '../icons/step-next.svg';
	import ParameterTrigger from './ParameterTrigger.svelte';
	import { invokeMediaEdit } from '../media/operations';
	import { gridSize, groupHeaderRow } from './viewport';
	import type { MatrixNavigationDirection } from '../media/generated/MatrixNavigationDirection';

	let { media, disabled, row }: { media: string; disabled: boolean; row: 'columns' | number } =
		$props();

	const session = $derived(appState.session);
	const matrix = $derived(session?.graph.state.nodesById.getByUuid(media));
	const canNavigate = $derived(
		!disabled &&
			!!session &&
			!!matrix &&
			!session.historyBusy &&
			session.isNodeEnabledInHierarchy(matrix.node_id)
	);
	const groupControls = [
		{ direction: 'Previous', field: 'previous_column_group', icon: previousGroupIcon },
		{ direction: 'Next', field: 'next_column_group', icon: nextGroupIcon }
	] as const;
	async function navigate(depth: number, direction: MatrixNavigationDirection) {
		if (!canNavigate || !session) return;
		try {
			await invokeMediaEdit(session, {
				kind: 'Matrix',
				media,
				edit: { kind: 'NavigateColumnGroupAtDepth', depth, direction }
			});
		} catch (error) {
			console.error('Matrix group navigation failed', error);
		}
	}
</script>

<div
	class="transport-row"
	data-matrix-navigation-row={row}
	role="group"
	aria-label={row === 'columns'
		? 'Columns'
		: row === 0
			? 'Top-level Columns and Groups'
			: `Column Group level ${row + 1}`}
	style:height={`${row === 'columns' ? gridSize.header : groupHeaderRow}rem`}>
	{#if row === 'columns'}
		<ParameterTrigger
			owner={media}
			field="previous_column"
			label="Previous Column"
			icon={previousColumnIcon}
			{disabled}
			tinted />
		<ParameterTrigger
			owner={media}
			field="next_column"
			label="Next Column"
			icon={nextColumnIcon}
			{disabled}
			tinted />
	{:else}
		{#each groupControls as control (control.direction)}
			{#if row === 0}
				<ParameterTrigger
					owner={media}
					field={control.field}
					icon={control.icon}
					label={`${control.direction} Column Group`}
					title={`${control.direction} top-level Column or Group`}
					{disabled}
					tinted />
			{:else}
				{@const depth = row}
				<IconButton
					icon={control.icon}
					label={`${control.direction} Column Group at level ${depth + 1}`}
					class="matrix-depth-trigger"
					style={`--matrix-depth-glyph: url("${control.icon}")`}
					disabled={!canNavigate}
					onclick={() => void navigate(depth, control.direction)} />
			{/if}
		{/each}
	{/if}
</div>

<style>
	.transport-row {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 0.1rem;
		padding-inline-end: 0.25rem;
		box-sizing: border-box;
	}
	.transport-row[data-matrix-navigation-row='columns'] {
		/* The Column labels occupy the upper line. Align with their transport controls. */
		padding-block-start: 1.5rem;
	}
	.transport-row :global(.matrix-depth-trigger img) {
		display: none;
	}
	.transport-row :global(.matrix-depth-trigger::before) {
		content: '';
		inline-size: 1.2rem;
		block-size: 1.2rem;
		background-color: currentColor;
		mask: var(--matrix-depth-glyph) center / contain no-repeat;
	}
</style>
