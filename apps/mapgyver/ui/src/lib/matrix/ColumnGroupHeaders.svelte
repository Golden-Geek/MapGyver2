<script lang="ts">
	import { selectOnPress, viewportContour } from 'golden_ui';
	import GridLabel from './GridLabel.svelte';
	import ParameterTrigger from './ParameterTrigger.svelte';
	import OscQueryStatus from '../applications/OscQueryStatus.svelte';
	import MatrixTransport from './MatrixTransport.svelte';
	import playIcon from 'golden_ui/style/icons/play.svg';
	import { columnGroupInset, gridSize, groupHeaderRow } from './viewport';
	import type { ColumnGroupSnapshot } from '../media/generated/ColumnGroupSnapshot';
	import type { MatrixEdit } from '../media/generated/MatrixEdit';
	import type { MatrixRenderStatus } from '../preview/generated/MatrixRenderStatus';
	let {
		identity,
		media,
		groups,
		requested,
		observation,
		start,
		end,
		depth,
		height,
		width,
		top,
		left,
		origin,
		columnSize,
		isSelected,
		itemColor,
		isEnabled,
		disabled,
		transportDisabled,
		select,
		edit,
		drag
	}: {
		identity: string;
		media: string;
		groups: ColumnGroupSnapshot[];
		requested: string[];
		observation: MatrixRenderStatus | null;
		start: number;
		end: number;
		depth: number;
		height: number;
		width: number;
		top: number;
		left: number;
		origin: number;
		columnSize: number;
		isSelected(uuid: string): boolean;
		itemColor(uuid: string): string | null;
		isEnabled(uuid: string): boolean;
		disabled: boolean;
		transportDisabled: boolean;
		select(group: ColumnGroupSnapshot, event: PointerEvent | MouseEvent | KeyboardEvent): void;
		edit(value: MatrixEdit): Promise<unknown>;
		drag(event: DragEvent, group: string): void;
	} = $props();
	let scrollTop = $state(0);
	const bands = $derived(
		groups.flatMap((group) => {
			const first = Math.max(start, group.axis_start);
			const last = Math.min(end, group.axis_start + group.axis_count);
			if (last <= first) return [];
			return [
				{
					group,
					x: origin + first * columnSize - left - gridSize.label,
					width: (last - first) * columnSize,
					inset: columnGroupInset(group.depth)
				}
			];
		})
	);
</script>

{#if depth > 0}
	<div
		class="column-wraps"
		aria-hidden="true"
		style:top={`${top}rem`}
		style:left={`${left + gridSize.label}rem`}
		style:width={`${Math.max(0, width - gridSize.label)}rem`}
		style:height={`${height + gridSize.header}rem`}>
		{#each bands as band (band.group.id)}
			<div
				class="column-wrap"
				class:disabled-item={!isEnabled(band.group.id)}
				style:--group-color={itemColor(band.group.id)}
				style:top={`calc(${band.group.depth * groupHeaderRow}rem - ${scrollTop}px + 0.04rem)`}
				style:left={`${band.x + band.inset}rem`}
				style:width={`${band.width - band.inset * 2}rem`}>
			</div>
		{/each}
	</div>
	<div
		class="group-headers"
		aria-label="Column Groups"
		style:top={`${top}rem`}
		style:left={`${left}rem`}
		style:width={`${width}rem`}
		style:height={`${height}rem`}
		onscroll={(event) => (scrollTop = event.currentTarget.scrollTop)}>
		<div class="bands" style:height={`${depth * groupHeaderRow}rem`}>
			<div
				class="group-transport"
				data-matrix-drop="Root"
				role="toolbar"
				aria-label="Matrix Group navigation">
				{#each { length: depth } as _, level (level)}
					<MatrixTransport {media} row={level} disabled={transportDisabled} />
				{/each}
			</div>
			<div class="column-bands">
				{#each bands as { group, x, width: bandWidth, inset } (group.id)}
					<div
						class="band"
						use:selectOnPress={{ disabled, select: (event) => select(group, event) }}
						use:viewportContour={{
							selected: isSelected(group.id),
							enabled: isEnabled(group.id),
							identity
						}}
						class:disabled-item={!isEnabled(group.id)}
						aria-selected={isSelected(group.id)}
						style:--matrix-item-color={itemColor(group.id)}
						class:custom-color={itemColor(group.id) != null}
						role="columnheader"
						tabindex="0"
						data-column-group-id={group.id}
						data-group-requested={requested.includes(group.id)}
						data-group-installed={observation?.installed?.column_groups.includes(group.id) === true}
						data-group-submitted={observation?.submitted?.column_groups.includes(group.id) === true}
						data-matrix-drop="ColumnGroup"
						draggable={!disabled}
						ondragstart={(event) => drag(event, group.id)}
						style:top={`${group.depth * groupHeaderRow}rem`}
						style:left={`calc(${x + inset}rem + var(--matrix-gap))`}
						style:width={`calc(${bandWidth - inset * 2}rem - 2 * var(--matrix-gap))`}>
						<OscQueryStatus owner={group.application} />
						<GridLabel
							label={group.label}
							{disabled}
							select={(event) => select(group, event)}
							rename={async (label) =>
								Boolean(await edit({ kind: 'RenameColumnGroup', group: group.id, label }))} />
						<ParameterTrigger
							owner={group.id}
							field="play"
							label={`Play ${group.label}`}
							icon={playIcon}
							disabled={transportDisabled}
							tinted />
						<ParameterTrigger
							owner={group.id}
							field="stop"
							label={`Stop ${group.label}`}
							disabled={transportDisabled}
							tinted />
						{#if requested.includes(group.id)}<span
								class="marker requested"
								role="img"
								aria-label="Requested group"
								title="Requested group"></span
							>{/if}
						{#if observation?.submitted?.column_groups.includes(group.id)}<span
								class="marker submitted"
								role="img"
								aria-label="Renderer submitted group content"
								title="Renderer submitted group content"></span
							>{/if}
					</div>
				{/each}
			</div>
		</div>
	</div>
{/if}

<style>
	.band[data-group-requested='true'] {
		background: color-mix(in srgb, var(--gc-color-selection) 15%, var(--column-group-background));
	}
	.marker {
		width: 0.35rem;
		height: 0.35rem;
		flex: none;
		margin-inline-start: 0.3rem;
		border: 0.08rem solid var(--gc-color-focus);
		border-radius: 50%;
	}
	.submitted {
		background: var(--gc-color-node-enabled);
		border-color: var(--gc-color-node-enabled);
	}
	.group-headers {
		position: absolute;
		overflow-x: hidden;
		overflow-y: auto;
		z-index: 5;
	}
	.column-wraps {
		position: absolute;
		z-index: 3;
		overflow: clip;
		pointer-events: none;
	}
	.column-wrap {
		--wrap-color: var(--group-color, var(--gc-color-accent));
		position: absolute;
		inset-block-end: 0.04rem;
		box-sizing: border-box;
		border: 0.05rem solid color-mix(in srgb, var(--wrap-color) 24%, transparent);
		border-block-start: 0.11rem solid color-mix(in srgb, var(--wrap-color) 65%, transparent);
		border-radius: var(--matrix-wrap-radius);
		background: color-mix(in srgb, var(--wrap-color) 9%, var(--matrix-bed));
		box-shadow: var(--matrix-shadow);
	}
	.bands {
		position: relative;
		min-width: 0;
	}
	.group-transport {
		inline-size: var(--label);
		box-sizing: border-box;
		background: var(--matrix-bed);
	}
	.column-bands {
		position: absolute;
		inset: 0 0 0 var(--label);
		overflow: clip;
	}
	.band {
		--column-group-background: color-mix(
			in srgb,
			var(--matrix-item-color, var(--gc-color-accent)) 17%,
			var(--matrix-card)
		);
		position: absolute;
		margin-block-start: var(--matrix-gap);
		height: calc(1.8rem - 2 * var(--matrix-gap));
		display: flex;
		align-items: center;
		padding-inline: 0.3rem;
		box-sizing: border-box;
		background: var(--column-group-background);
		border: 0.05rem solid var(--matrix-edge);
		overflow: hidden;
	}
	.band :global(button) {
		max-width: 100%;
	}
	.band :global(.oscquery-status) {
		margin-inline-end: 0.25rem;
	}
	.band :global(.gc-icon-button) {
		inline-size: 1.25rem;
	}
	.band :global(.matrix-tinted-trigger::before) {
		inline-size: 1rem;
		block-size: 1rem;
	}
</style>
