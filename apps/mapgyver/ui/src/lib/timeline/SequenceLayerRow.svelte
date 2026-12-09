<script lang="ts">
	import { tick, type Snippet } from 'svelte';
	import {
		appState,
		EnableButton,
		IconButton,
		NodeAddButton,
		openNodeContextMenu,
		requestRemoveNodesById,
		type UiNodeDto
	} from 'golden_ui';
	import { sendPatchMetaIntent } from 'golden_ui/store/ui-intents';
	import { getContainerColorForNode, getIconURLForNode } from 'golden_ui/store/node-types';
	import removeIcon from 'golden_ui/style/icons/panels/close.svg';
	let {
		node,
		depth,
		group,
		folded,
		mini,
		dropZone,
		onmini,
		ondragstart,
		ondragend,
		ondragover,
		ondragleave,
		ondrop,
		onfold,
		onselect,
		onadd,
		children
	}: {
		node: UiNodeDto;
		depth: number;
		group: boolean;
		folded: boolean;
		mini: boolean;
		dropZone?: 'before' | 'after' | 'inside';
		onmini: () => void;
		ondragstart: (event: DragEvent) => void;
		ondragend: () => void;
		ondragover: (event: DragEvent) => void;
		ondragleave: (event: DragEvent) => void;
		ondrop: (event: DragEvent) => void;
		onfold: () => void;
		onselect: () => void;
		onadd: (type: string) => void;
		children: Snippet;
	} = $props();
	let height = $state<number | null>(null);
	const expanded = $derived(
		height ?? (group ? 30 : node.node_type === 'golden.timeline.curve' ? 100 : 52)
	);
	let editing = $state(false);
	let draft = $state('');
	let input = $state<HTMLInputElement>();
	async function rename() {
		if (!node.meta.user_permissions.can_edit_name) return;
		draft = node.meta.label;
		editing = true;
		await tick();
		input?.focus();
		input?.select();
	}
	function commit() {
		if (!editing) return;
		editing = false;
		if (draft.trim() && draft.trim() !== node.meta.label)
			void sendPatchMetaIntent(node.node_id, { label: draft.trim() });
	}
	let resize = $state<{ id: number; y: number; original: number } | null>(null);
	const clamp = (h: number) => Math.round(Math.max(32, Math.min(800, h)));
	function start(e: PointerEvent) {
		if (e.button !== 0 || resize) return;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		resize = { id: e.pointerId, y: e.clientY, original: expanded };
		e.preventDefault();
	}
	function move(e: PointerEvent) {
		if (resize?.id === e.pointerId) height = clamp(resize.original + e.clientY - resize.y);
	}
	const items = $derived(
		(node.creatable_user_items ?? []).filter((i) => i.node_type !== 'golden.timeline.trigger')
	);
</script>

<div
	class="row"
	class:mini
	class:resizing={resize !== null}
	style:--row-color={getContainerColorForNode(node)}
	style:height={(mini ? 28 : expanded) + 'px'}>
	<div
		class="label"
		role="presentation"
		data-drop={dropZone}
		style:padding-left={Math.min(depth * 10, 38) + 4 + 'px'}
		{ondragover}
		{ondragleave}
		{ondrop}>
		<div class="titlebar">
			{#if group}
				<button
					class="fold"
					aria-expanded={!folded && !mini}
					aria-label="Collapse or expand group"
					onclick={onfold}>{folded || mini ? '\u25b8' : '\u25be'}</button>
			{/if}
			<img class="type-icon" src={getIconURLForNode(node)} alt="" />
			{#if node.meta.can_be_disabled}<EnableButton {node} />{/if}
			{#if editing}
				<input
					aria-label="Layer name"
					bind:this={input}
					bind:value={draft}
					onblur={commit}
					onkeydown={(e) => {
						e.stopPropagation();
						if (e.key === 'Enter') commit();
						if (e.key === 'Escape') editing = false;
					}} />
			{:else}
				<button
					class="name"
					data-local-context-menu
					title={node.meta.label}
					draggable="true"
					{ondragstart}
					{ondragend}
					oncontextmenu={(event) => {
						event.preventDefault();
						event.stopPropagation();
						onselect();
						openNodeContextMenu(node.node_id, event.clientX, event.clientY);
					}}
					onclick={onselect}
					ondblclick={rename}
					onkeydown={(e) => {
						if (e.key === 'F2') {
							e.preventDefault();
							void rename();
						}
					}}>{node.meta.label}</button>
			{/if}
			<span class="space"></span>
			{#if group && items.length}
				<NodeAddButton {node} {items} onCreateItem={(i) => onadd(i.node_type)} />
			{/if}
			<button
				class="compact"
				title={mini ? 'Expand row' : 'Compact row'}
				aria-label={mini ? 'Expand row' : 'Compact row'}
				aria-pressed={mini}
				onclick={onmini}>
				<svg viewBox="0 0 16 16" aria-hidden="true"
					><rect x="3.5" y="7.25" width="9" height="1.5" rx=".75" />
					{#if mini}<rect x="7.25" y="3.5" width="1.5" height="9" rx=".75" />{/if}
				</svg>
			</button>
			{#if node.meta.user_permissions.can_remove_and_duplicate}
				<IconButton
					icon={removeIcon}
					label={'Remove ' + node.meta.label}
					disabled={appState.session?.hasActiveEditSession}
					onclick={() => requestRemoveNodesById([node.node_id])} />
			{/if}
		</div>
		{#if !group && !mini && items.length}<NodeAddButton
				{node}
				{items}
				onCreateItem={(i) => onadd(i.node_type)} />{/if}
	</div>
	<div class="track">{@render children()}</div>
	{#if !mini}
		<!-- A focusable separator adjusts the layer height with arrow keys. -->
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
		<div
			class="resize"
			role="separator"
			aria-orientation="horizontal"
			aria-label={'Resize ' + node.meta.label}
			aria-valuemin={32}
			aria-valuemax={800}
			aria-valuenow={expanded}
			tabindex="0"
			onpointerdown={start}
			onpointermove={move}
			onpointerup={(e) => {
				move(e);
				resize = null;
			}}
			onlostpointercapture={() => (resize = null)}
			onpointercancel={() => {
				if (resize) height = resize.original;
				resize = null;
			}}
			onkeydown={(e) => {
				if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
					e.preventDefault();
					height = clamp(expanded + (e.key === 'ArrowDown' ? 8 : -8));
				}
			}}>
		</div>
	{/if}
</div>

<style>
	.row {
		position: relative;
		display: grid;
		grid-template-columns: var(--label-width) minmax(0, 1fr);
		box-sizing: border-box;
		border-bottom: 1px solid #8884;
		transition: height 160ms ease;
	}
	.row.resizing {
		transition: none;
	}
	.label {
		min-width: 0;
		border-right: 1px solid #8884;
		border-radius: 6px;
		position: relative;
		overflow: hidden;
		background: color-mix(in srgb, var(--row-color) 9%, transparent);
	}
	.label[data-drop]::after {
		content: '';
		position: absolute;
		left: 2px;
		right: 2px;
		height: 2px;
		border-radius: 4px;
		background: #72c6e4;
		pointer-events: none;
	}
	.label[data-drop='before']::after {
		top: 0;
	}
	.label[data-drop='after']::after {
		bottom: 0;
	}
	.label[data-drop='inside']::after {
		inset: 1px;
		height: auto;
		border: 1px solid #72c6e4;
		background: #72c6e422;
	}
	.titlebar {
		display: flex;
		align-items: center;
		gap: 3px;
		height: 27px;
		padding-inline-end: 3px;
	}
	.titlebar button {
		color: inherit;
		border: 0;
		background: transparent;
		cursor: pointer;
		font: inherit;
	}
	.titlebar .compact {
		flex: none;
		display: grid;
		place-items: center;
		width: 18px;
		height: 18px;
		padding: 2px;
		border-radius: 5px;
		background: #ffffff19;
	}
	.titlebar .compact:hover,
	.titlebar .compact[aria-pressed='true'] {
		background: #ffffff30;
	}
	.compact svg {
		width: 100%;
		height: 100%;
		fill: currentColor;
	}
	.titlebar .fold {
		flex: none;
		padding: 0 2px;
		font-size: 15px;
	}
	.titlebar .name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
		padding: 0;
		text-align: left;
		font-size: 13px;
		font-weight: 600;
	}
	.titlebar input {
		min-width: 0;
		width: 6em;
		color: inherit;
		background: var(--panel-bg, #292b30);
	}
	.titlebar :global(.gc-icon-button) {
		width: 18px;
		height: 18px;
		padding: 2px;
	}
	.type-icon {
		width: 14px;
		height: 14px;
		object-fit: contain;
		flex: none;
	}
	.space {
		flex: 1;
	}
	.track {
		position: relative;
		overflow: hidden;
		background: color-mix(in srgb, var(--row-color) 11%, transparent);
		border-radius: 6px;
		min-height: 0;
	}
	.resize {
		position: absolute;
		z-index: 2;
		bottom: -1px;
		left: 0;
		right: 0;
		height: 5px;
		cursor: ns-resize;
		touch-action: none;
	}
	.resize:hover,
	.resize:focus-visible {
		background: #8886;
	}
	@media (prefers-reduced-motion: reduce) {
		.row {
			transition-duration: 0s;
		}
	}
</style>
