<script lang="ts">
	import { type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import AnimationCurveNodeEditor from 'golden_ui/components/common/AnimationCurveNodeEditor.svelte';
	import closeIcon from 'golden_ui/style/icons/panels/close.svg';
	import { readCurveKeys } from 'golden_ui/components/common/curve/model.ts';
	import {
		compile_curve,
		sample_compiled_curve
	} from 'golden_ui/components/common/curve/evaluation.ts';

	let {
		curve,
		editing,
		session,
		onclose
	}: {
		curve: UiNodeDto;
		editing: boolean;
		session: WorkbenchSession;
		onclose: () => void;
	} = $props();

	// The stored curve is a linear gain offset, not a decibel value.
	const guides = [0, -6, -Infinity, -3, -12].map((db) => ({
		value: 10 ** (db / 20) - 1,
		label: db === -Infinity ? '−∞ dB' : db === 0 ? '0 dB' : `−${-db} dB`
	}));
	let editor = $state<HTMLDivElement>();
	function close() {
		editor?.closest('.block')?.querySelector('[data-block-label]')?.closest('button')?.focus();
		onclose();
	}

	const flat = new Map<never, never>();
	const path = $derived.by(() => {
		if (editing) return '';
		const compiled = compile_curve(readCurveKeys(session.graph.state.nodesById, curve, flat, flat));
		return Array.from({ length: 129 }, (_, i) => {
			const x = i / 128;
			const value = sample_compiled_curve(compiled, x) ?? 0;
			return `${i ? 'L' : 'M'}${100 * x} ${100 * Math.max(0, Math.min(1, -value))}`;
		}).join(' ');
	});
</script>

{#if editing}
	<div
		class="envelope editing"
		bind:this={editor}
		role="group"
		aria-label="Gain envelope editor"
		data-sequence-envelope-editor
		onkeydowncapture={(event) => {
			if (event.key !== 'Escape') return;
			event.preventDefault();
			event.stopPropagation();
			close();
		}}>
		<AnimationCurveNodeEditor
			curveNode={curve}
			horizontalView={{ start: 0, end: 1 }}
			horizontalGuides={guides}
			fill
			showGrid={false}
			showNumbers={false}
			showBounds={false} />
		<button
			class="close"
			type="button"
			aria-label="Close envelope editor"
			title="Close envelope editor (Esc)"
			onclick={close}>
			<img src={closeIcon} alt="" />
		</button>
	</div>
{:else}
	<svg
		class="envelope"
		data-sequence-envelope
		viewBox="0 0 100 100"
		preserveAspectRatio="none"
		aria-hidden="true">
		<path d={path} vector-effect="non-scaling-stroke" />
	</svg>
{/if}

<style>
	.envelope {
		position: absolute;
		inset: 21px 6px 4px;
	}
	svg.envelope {
		width: calc(100% - 12px);
		height: calc(100% - 25px);
		overflow: visible;
		pointer-events: none;
		fill: none;
		stroke: #90e7d4;
		stroke-width: 1.5px;
	}
	.editing {
		z-index: 1;
		min-width: 0;
		min-height: 0;
	}
	.close {
		position: absolute;
		inset-block-start: -19px;
		inset-inline-end: 7px;
		display: grid;
		place-items: center;
		width: 18px;
		height: 16px;
		padding: 0;
		border: 0;
		border-radius: 3px;
		background: #202a31;
		cursor: pointer;
	}
	.close:is(:hover, :focus-visible) {
		background: #475b66;
	}
	.close img {
		width: 10px;
		height: 10px;
	}
</style>
