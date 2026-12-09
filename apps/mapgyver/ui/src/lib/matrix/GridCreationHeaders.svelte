<script lang="ts">
	import { IconButton } from 'golden_ui';
	import addIcon from 'golden_ui/style/icons/node/add.svg';
	import { gridSize, type projectGrid } from './viewport';
	let {
		projection,
		rows,
		columns,
		disabled,
		menu
	}: {
		projection: ReturnType<typeof projectGrid>;
		rows: number;
		columns: number;
		disabled: boolean;
		menu(event: MouseEvent, axis: 'Column' | 'Layer'): void;
	} = $props();
</script>

<div
	class="creation column"
	role="columnheader"
	style:left={`${projection.columnOrigin + columns * projection.column}rem`}
	style:top={`${projection.top + projection.groupHeight}rem`}
	style:width={`calc(${gridSize.creation}rem - 2 * var(--matrix-gap))`}
	style:height={`calc(${gridSize.header}rem - 2 * var(--matrix-gap))`}>
	<IconButton
		icon={addIcon}
		label="Add Column or Column Group"
		{disabled}
		onclick={(event) => menu(event, 'Column')} />
</div>
<div
	role="row"
	class="creation-row"
	style:top={`${projection.rowOrigin + projection.rowExtent}rem`}>
	<div
		class="creation layer"
		role="rowheader"
		style:left={`${projection.left}rem`}
		style:width={`calc(${gridSize.label}rem - 2 * var(--matrix-gap))`}
		style:height={`calc(${gridSize.creation}rem - 2 * var(--matrix-gap))`}>
		<IconButton
			icon={addIcon}
			label="Add Layer or Layer Group"
			{disabled}
			onclick={(event) => menu(event, 'Layer')} />
	</div>
</div>

<style>
	.creation-row {
		position: absolute;
		width: 100%;
	}
	.creation {
		position: absolute;
		display: flex;
		align-items: center;
		justify-content: center;
		box-sizing: border-box;
		margin: var(--matrix-gap);
		background: var(--matrix-card);
		border: 0.05rem solid var(--matrix-edge);
	}
	.column {
		z-index: 4;
	}
	.layer {
		z-index: 2;
	}
</style>
