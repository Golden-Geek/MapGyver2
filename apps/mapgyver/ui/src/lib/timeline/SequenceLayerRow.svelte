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
	import { audioLayer, isFileLayer } from './block-layers';
	let {
		node,
		combined,
		slots = 1,
		title,
		ontoggle,
		group,
		folded,
		mini,
		locked,
		parentLocked,
		selected,
		dropZone,
		onmini,
		onlock,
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
		combined: boolean;
		slots?: number;
		title?: string;
		ontoggle: () => void;
		group: boolean;
		folded: boolean;
		mini: boolean;
		locked: boolean;
		parentLocked: boolean;
		selected: boolean;
		dropZone?: 'before' | 'after' | 'inside';
		onmini: () => void;
		onlock: () => void;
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
		height ??
			(group
				? 30
				: node.node_type === 'golden.timeline.curve'
					? 100
					: node.node_type === audioLayer
						? 76
						: 52)
	);
	let editing = $state(false);
	let draft = $state('');
	let input = $state<HTMLInputElement>();
	async function rename() {
		if (combined || locked || !node.meta.user_permissions.can_edit_name) return;
		draft = node.meta.label;
		editing = true;
		await tick();
		input?.focus();
		input?.select();
	}
	function commit() {
		if (!editing) return;
		editing = false;
		if (!locked && draft.trim() && draft.trim() !== node.meta.label)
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
	let card: HTMLDivElement;
	function isLayerSurface(target: EventTarget | null) {
		if (!(target instanceof Element)) return false;
		const control = target.closest(
			'button, input, select, textarea, a, canvas, [contenteditable], [role="separator"], .block'
		);
		// Golden's marker insertion surface is blank lane space for single clicks and drags.
		return !control || control.matches('button.name, .markers > button.surface');
	}
	function armDrag(event: PointerEvent) {
		(event.currentTarget as HTMLDivElement).draggable =
			!combined && !locked && event.button === 0 && isLayerSurface(event.target);
	}
	function beginDrag(event: DragEvent) {
		if (event.target !== event.currentTarget) return;
		if (combined || locked) {
			event.preventDefault();
			return;
		}
		// Keep the drag preview compact even when dragging from far down the lane.
		event.dataTransfer?.setDragImage(card, 16, 12);
		ondragstart(event);
	}
	const items = $derived(
		(node.creatable_user_items ?? []).filter((i) => i.node_type !== 'golden.timeline.trigger')
	);
</script>

<div
	class="row"
	role="presentation"
	data-sequence-layer-row={node.uuid}
	data-timeline-locked={locked}
	draggable="false"
	onpointerdowncapture={armDrag}
	onclick={(event) => {
		if (isLayerSurface(event.target)) onselect();
	}}
	ondragstart={beginDrag}
	{ondragend}
	{ondragover}
	{ondragleave}
	{ondrop}
	class:group-heading={group}
	class:mini
	class:resizing={resize !== null}
	style:--row-color={getContainerColorForNode(node)}
	style:height={(mini ? 28 : Math.max(expanded, slots * 30)) + 'px'}>
	<div bind:this={card} class="label" class:selected data-sequence-layer-card data-drop={dropZone}>
		<div class="titlebar">
			{#if group}
				<button
					class="fold"
					aria-expanded={!folded && !mini}
					aria-label="Collapse or expand group"
					onclick={onfold}>{folded || mini ? '\u25b8' : '\u25be'}</button>
			{/if}
			<img class="type-icon" src={getIconURLForNode(node)} alt="" draggable="false" />
			{#if node.meta.can_be_disabled}
				<span class="enable" inert={locked}>
					{#if combined}
						<button
							class="combined-toggle"
							type="button"
							role="switch"
							aria-label="Toggle grouped layers"
							aria-checked={node.meta.enabled}
							title="Toggle grouped layers"
							onclick={ontoggle}></button>
					{:else}
						<EnableButton {node} />
					{/if}
				</span>
			{/if}
			{#if editing && !locked}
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
					aria-current={selected ? 'true' : undefined}
					title={title ?? node.meta.label}
					oncontextmenu={(event) => {
						event.preventDefault();
						event.stopPropagation();
						onselect();
						if (!combined && !locked)
							openNodeContextMenu(node.node_id, event.clientX, event.clientY);
					}}
					ondblclick={rename}
					onkeydown={(e) => {
						if (e.key === 'F2') {
							e.preventDefault();
							void rename();
						}
					}}>{title ?? node.meta.label}</button>
			{/if}
			<span class="space"></span>
			{#if !combined && items.length && (group || (!mini && !isFileLayer(node.node_type)))}
				<NodeAddButton {node} {items} disabled={locked} onCreateItem={(i) => onadd(i.node_type)} />
			{/if}
			<button
				class="lock"
				type="button"
				title={parentLocked
					? 'Locked by parent group'
					: locked
						? 'Unlock timeline'
						: 'Lock timeline'}
				aria-label="Lock timeline"
				aria-pressed={locked}
				disabled={parentLocked}
				onclick={onlock}>
				<svg viewBox="0 0 16 16" aria-hidden="true">
					<rect x="3.5" y="7" width="9" height="7" rx="1.5" />
					<path
						d={locked ? 'M5.5 7V4.5a2.5 2.5 0 0 1 5 0V7' : 'M5.5 7V4.5a2.5 2.5 0 0 1 4.7-1.2'} />
				</svg>
			</button>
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
			{#if !combined && node.meta.user_permissions.can_remove_and_duplicate}
				<IconButton
					icon={removeIcon}
					label={'Remove ' + node.meta.label}
					disabled={locked || appState.session?.hasActiveEditSession}
					onclick={() => requestRemoveNodesById([node.node_id])} />
			{/if}
		</div>
	</div>
	<div
		class="track"
		class:locked
		data-drop={dropZone}
		data-local-context-menu={locked ? '' : undefined}>
		<div class="lane-content" inert={locked}>{@render children()}</div>
	</div>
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
		transition: height 160ms ease;
	}
	.row::after {
		content: '';
		position: absolute;
		inset: auto 0 0 var(--label-width);
		height: 1px;
		background: var(--timeline-divider);
		pointer-events: none;
	}
	.row.resizing {
		transition: none;
	}
	.label {
		--layer-card-fill: color-mix(in srgb, var(--row-color) 7%, transparent);
		min-width: 0;
		margin: 1px var(--row-end-inset) 6px var(--row-inset);
		padding-inline-start: 5px;
		border-radius: 7px;
		position: relative;
		overflow: hidden;
		background-color: var(--layer-card-fill);
		box-shadow:
			0 2px 5px #0004,
			0 1px 2px #0003;
		cursor: pointer;
		transition: background-color 110ms ease-out;
	}
	.group-heading .label {
		--layer-card-fill: transparent;
		margin-block: 0;
		box-shadow: none;
	}
	.label:hover {
		background-color: color-mix(in srgb, white 5%, var(--layer-card-fill));
	}
	.label.selected {
		background-color: color-mix(in srgb, var(--gc-color-selection) 12%, var(--layer-card-fill));
		outline: 1px solid var(--gc-color-selection);
		outline-offset: -2px;
	}
	.label.selected:hover {
		background-color: color-mix(in srgb, var(--gc-color-selection) 17%, var(--layer-card-fill));
	}
	.label[data-drop]::after,
	.track[data-drop]::after {
		content: '';
		position: absolute;
		left: 2px;
		right: 2px;
		height: 2px;
		border-radius: 4px;
		background: #72c6e4;
		pointer-events: none;
		z-index: 4;
	}
	.label[data-drop='before']::after,
	.track[data-drop='before']::after {
		top: 0;
	}
	.label[data-drop='after']::after,
	.track[data-drop='after']::after {
		bottom: 0;
	}
	.label[data-drop='inside']::after,
	.track[data-drop='inside']::after {
		inset: 1px;
		height: auto;
		border: 1px solid #72c6e4;
		background: #72c6e422;
	}
	.titlebar {
		display: flex;
		align-items: center;
		gap: 3px;
		height: min(27px, 100%);
		padding-inline-end: 3px;
	}
	.titlebar button {
		color: inherit;
		border: 0;
		background: transparent;
		cursor: pointer;
		font: inherit;
	}
	.titlebar :is(.compact, .lock) {
		flex: none;
		display: grid;
		place-items: center;
		width: 18px;
		height: 18px;
		padding: 2px;
		border-radius: 5px;
		background: #ffffff19;
	}
	.titlebar :is(.compact, .lock):hover,
	.titlebar .compact[aria-pressed='true'] {
		background: #ffffff30;
	}
	.compact svg {
		width: 100%;
		height: 100%;
		fill: currentColor;
	}
	.titlebar .lock {
		opacity: 0.65;
	}
	.titlebar .lock[aria-pressed='true'] {
		opacity: 1;
		color: var(--accent-color, #e4ab59);
	}
	.titlebar .lock:disabled {
		cursor: default;
	}
	.lock svg {
		width: 100%;
		height: 100%;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.4;
		stroke-linecap: round;
	}
	.titlebar .combined-toggle {
		background: #0007;
		width: 0.55rem;
		height: 0.55rem;
		padding: 0;
		border: 1px solid #ffffff60;
		border-radius: 50%;
	}
	.titlebar .combined-toggle[aria-checked='true'] {
		background: var(--gc-color-node-enabled);
	}
	.enable {
		display: flex;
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
		background: color-mix(in srgb, var(--row-color) 8%, transparent);
		border-radius: 0 6px 6px 0;
		min-height: 0;
	}
	.lane-content {
		position: absolute;
		inset: 0;
	}
	.track.locked :global(.block .handle),
	.track.locked :global(.markers > .surface) {
		display: none;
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
	.resize::after {
		content: '';
		position: absolute;
		inset: auto 3px 0 calc(var(--row-inset) + 3px);
		height: 3px;
		border-radius: 3px;
		background: #b6c4ce8c;
		box-shadow: 0 1px 5px #0005;
		opacity: 0;
		transform: scaleY(0.33);
		transition:
			opacity 115ms ease-out,
			transform 115ms ease-out;
		pointer-events: none;
	}
	.resize:hover::after,
	.resize:focus-visible::after,
	.row.resizing .resize::after {
		opacity: 1;
		transform: scaleY(1);
	}
	.resize:focus-visible::after {
		background: var(--accent-color, #e4ab59);
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.label,
		.resize::after {
			transition-duration: 0s;
		}
	}
</style>
