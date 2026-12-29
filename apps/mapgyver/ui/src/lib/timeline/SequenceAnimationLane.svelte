<script lang="ts">
	import {
		resolveParameterEditor,
		requestRemoveNodesById,
		type UiNodeDto,
		type WorkbenchSession
	} from 'golden_ui';
	import AnimationCurveNodeEditor from 'golden_ui/components/common/AnimationCurveNodeEditor.svelte';
	import GradientNodeInspector from 'golden_ui/components/panels/inspector/nodes/GradientNodeInspector.svelte';
	import closeIcon from 'golden_ui/style/icons/panels/close.svg';
	import keyIcon from '../icons/animation-key.svg';
	import removeIcon from '../icons/animation-remove.svg';
	import { frameTime, type BlockTiming, type TimeView } from 'golden_timeline_ui';
	import SequenceLaneResize from './SequenceLaneResize.svelte';

	let {
		session,
		lane,
		block,
		timing,
		view,
		width,
		position,
		fps,
		locked,
		height,
		onresize,
		onclose,
		oninsert
	}: {
		session: WorkbenchSession;
		lane: UiNodeDto;
		block: UiNodeDto;
		timing: BlockTiming;
		view: TimeView;
		width: number;
		position: number;
		fps: number;
		locked: boolean;
		height?: number;
		onresize: (height: number) => void;
		onclose: () => void;
		oninsert: (phase: number) => void;
	} = $props();

	const nodes = $derived(session.graph.state.nodesById);
	const children = (node: UiNodeDto | undefined) =>
		(node?.children ?? []).map((id) => nodes.get(id)).filter((node): node is UiNodeDto => !!node);
	const curves = $derived(children(lane).filter((node) => node.node_type === 'animation_curve'));
	const gradient = $derived(children(lane).find((node) => node.node_type === 'gradient'));
	const keys = $derived(
		children(lane).filter((node) => node.node_type === 'mapgyver.sequence.animation_key')
	);
	const audio = $derived(block.node_type === 'mapgyver.sequence.audio_block');
	const guides = [0, -6, -Infinity, -3, -12].map((db) => ({
		value: 10 ** (db / 20) - 1,
		label: db === -Infinity ? '−∞ dB' : db === 0 ? '0 dB' : `−${-db} dB`
	}));
	let selected = $state<string>();
	const active = $derived(keys.find((key) => key.uuid === selected));
	const minimumHeight = $derived(curves.length ? 36 * curves.length : active ? 64 : 36);
	const laneHeight = $derived(
		Math.max(minimumHeight, height ?? (curves.length ? 70 * curves.length : minimumHeight))
	);
	const timeParam = $derived(children(active).find((param) => param.decl_id === 'position'));
	const valueParam = $derived(children(active).find((param) => param.decl_id === 'value'));
	const ValueEditor = $derived(resolveParameterEditor(valueParam, nodes)?.component);
	const TimeEditor = $derived(resolveParameterEditor(timeParam, nodes)?.component);

	const end = $derived(timing.start + timing.length);
	const visibleStart = $derived(Math.max(timing.start, view.start));
	const visibleEnd = $derived(Math.min(end, view.end));
	const px = (time: number) => ((time - view.start) / (view.end - view.start)) * width;
	const phase = (time: number) =>
		Math.max(0, Math.min(1, (frameTime(time, fps) - timing.start) / timing.length));
	const playheadInClip = $derived(position >= timing.start && position <= end);

	function keyPosition(key: UiNodeDto) {
		const param = children(key).find((child) => child.decl_id === 'position');
		if (!param || param.data.kind !== 'parameter') return 0;
		const value = session.editOperations.get(param.node_id, param.uuid) ?? param.data.param.value;
		return value.kind === 'float' ? value.value : 0;
	}
</script>

<div
	class="animation-lane"
	role="group"
	aria-label={audio ? 'Gain envelope editor' : `${lane.meta.label} animation editor`}
	data-sequence-animation-lane={lane.uuid}
	data-sequence-envelope-editor={audio ? '' : undefined}
	style:height={`${laneHeight}px`}
	data-local-context-menu
	onkeydowncapture={(event) => {
		if (event.key !== 'Escape' || event.defaultPrevented) return;
		event.preventDefault();
		event.stopPropagation();
		onclose();
	}}>
	<div class="lane-label">
		<div class="lane-name" title={`${block.meta.label} · ${lane.meta.label}`}>
			<span>{block.meta.label}</span>
			<strong>{lane.meta.label}</strong>
		</div>
		{#if !gradient && !curves.length}
			<button
				class="icon"
				aria-label="Add key at playhead"
				title="Add key at playhead"
				disabled={locked || !playheadInClip}
				onclick={() => oninsert(phase(position))}>
				<img src={keyIcon} alt="" />
			</button>
		{/if}
		<button
			class="icon"
			aria-label={audio ? 'Hide gain envelope lane' : 'Hide animation lane'}
			title="Hide lane (Esc)"
			onclick={onclose}><img src={closeIcon} alt="" /></button>
	</div>
	<div class="track" inert={locked}>
		<div class="lane-content">
			{#if visibleEnd > visibleStart && width > 0}
				{#if curves.length}
					<div
						class="plots"
						style:left={px(visibleStart) + 'px'}
						style:width={px(visibleEnd) - px(visibleStart) + 'px'}>
						{#each curves as curve (curve.uuid)}
							<div class="plot">
								{#if curves.length > 1}<span class="axis">{curve.meta.label}</span>{/if}
								<AnimationCurveNodeEditor
									curveNode={curve}
									horizontalView={{
										start: (visibleStart - timing.start) / timing.length,
										end: (visibleEnd - timing.start) / timing.length
									}}
									horizontalGuides={audio ? guides : undefined}
									positionStep={1_000 / fps / timing.length}
									selectCreatedInWorkbench={false}
									fill
									showGrid={!audio}
									showNumbers={false}
									showBounds={false} />
							</div>
						{/each}
					</div>
				{:else if gradient}
					<div
						class="gradient-plot"
						style:left={px(timing.start) + 'px'}
						style:width={px(end) - px(timing.start) + 'px'}
						style:--popup-x={px((visibleStart + visibleEnd) / 2) - px(timing.start) + 'px'}>
						<GradientNodeInspector node={gradient} level={1} order="solo">
							{#snippet defaultContent(content)}{@render content?.()}{/snippet}
						</GradientNodeInspector>
					</div>
				{:else}
					<!-- svelte-ignore a11y_no_static_element_interactions -->
					<div
						class="step-plot"
						style:left={px(visibleStart) + 'px'}
						style:width={px(visibleEnd) - px(visibleStart) + 'px'}
						title="Double-click to add a key"
						ondblclick={(event) => {
							if (event.target !== event.currentTarget) return;
							const rect = event.currentTarget.getBoundingClientRect();
							oninsert(
								phase(
									visibleStart +
										((event.clientX - rect.left) / rect.width) * (visibleEnd - visibleStart)
								)
							);
						}}>
						{#each keys as key (key.uuid)}
							{@const time = timing.start + keyPosition(key) * timing.length}
							{#if time >= visibleStart && time <= visibleEnd}
								<button
									class="key"
									class:selected={key.uuid === selected}
									style:left={px(time) - px(visibleStart) + 'px'}
									type="button"
									aria-label={`Key at ${Math.round(keyPosition(key) * 100)} percent`}
									onclick={() => (selected = key.uuid)}><img src={keyIcon} alt="" /></button>
							{/if}
						{/each}
					</div>
				{/if}
				{#if playheadInClip}
					<div class="lane-playhead" style:left={px(position) + 'px'}></div>
				{/if}
			{/if}
		</div>
		{#if active}
			<div class="key-controls">
				{#if ValueEditor && valueParam}
					<ValueEditor
						node={valueParam}
						layoutMode="widget"
						readOnly={locked}
						accessibleLabel="Key value" />
				{/if}
				{#if TimeEditor && timeParam}
					<TimeEditor
						node={timeParam}
						layoutMode="widget"
						readOnly={locked}
						accessibleLabel="Key position (0–1)" />
				{/if}
				<button
					class="icon"
					type="button"
					aria-label="Remove key"
					title="Remove key"
					disabled={locked}
					onclick={() => requestRemoveNodesById([active.node_id])}
					><img src={removeIcon} alt="" /></button>
			</div>
		{/if}
	</div>
	<SequenceLaneResize
		label={`Resize ${audio ? 'gain envelope' : lane.meta.label} lane`}
		height={laneHeight}
		minimum={minimumHeight}
		{onresize} />
</div>

<style>
	.animation-lane {
		position: relative;
		display: grid;
		grid-template-columns: var(--label-width) minmax(0, 1fr);
		box-sizing: border-box;
		border-block-end: 1px solid var(--timeline-divider);
		background: color-mix(in srgb, var(--gc-color-selection) 6%, transparent);
	}
	.lane-label {
		display: flex;
		align-items: flex-start;
		gap: 3px;
		padding: 5px 5px 5px calc(var(--row-inset) + 10px);
	}
	.lane-name {
		flex: 1;
		min-width: 0;
	}
	.lane-name :is(span, strong) {
		display: block;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.lane-name span {
		opacity: 0.65;
		font-size: 0.65rem;
	}
	.lane-name strong {
		font-size: 0.75rem;
	}
	.icon,
	.key {
		background: transparent;
		padding: 2px;
		border: 0;
		border-radius: 4px;
		cursor: pointer;
	}
	.icon:hover,
	.key:is(:hover, .selected) {
		background: #ffffff28;
	}
	.icon:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.icon img,
	.key img {
		width: 14px;
		height: 14px;
		display: block;
	}
	.track {
		position: relative;
		display: grid;
		grid-template-rows: minmax(0, 1fr) auto;
		overflow: clip visible;
		min-width: 0;
	}
	.lane-content {
		position: relative;
		min-height: 0;
	}
	.plots {
		position: absolute;
		inset-block: 0;
		display: grid;
		grid-auto-rows: minmax(0, 1fr);
		min-width: 1px;
	}
	.plot {
		position: relative;
	}
	.plot + .plot {
		border-top: 1px solid var(--timeline-divider);
	}
	.axis {
		position: absolute;
		z-index: 1;
		left: 4px;
		top: 3px;
		opacity: 0.85;
		font-size: 0.65rem;
		pointer-events: none;
	}
	.gradient-plot,
	.step-plot {
		position: absolute;
	}
	.gradient-plot {
		top: 50%;
		transform: translateY(-50%);
	}
	.gradient-plot :global(.gradient-preview) {
		padding-inline: 0;
	}
	.gradient-plot :global(.gradient-track) {
		block-size: 24px;
	}
	.gradient-plot :global(.gradient-stop-editor) {
		display: none;
	}
	.gradient-plot :global(.gradient-color-popup) {
		left: var(--popup-x);
	}
	.step-plot {
		inset-block: 0;
		background: #ffffff0f;
	}
	.step-plot::before {
		content: '';
		position: absolute;
		top: 50%;
		width: 100%;
		border-top: 1px solid #ffffff50;
		pointer-events: none;
	}
	.key {
		position: absolute;
		top: 50%;
		transform: translate(-50%, -50%);
	}
	.key-controls {
		display: grid;
		grid-template-columns: minmax(4rem, 10rem) minmax(4rem, 8rem) auto;
		gap: 4px;
		width: fit-content;
		padding: 0 4px 4px;
	}
	.lane-playhead {
		position: absolute;
		inset-block: 0;
		width: var(--playhead-width, 1px);
		background: var(--gc-color-selection);
		opacity: 0.6;
		pointer-events: none;
	}
</style>
