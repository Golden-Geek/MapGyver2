<script lang="ts">
	import { flatten, picture, point, render, sheet, type Mark, type Reference } from './references';
	let {
		entries = $bindable(),
		busy = $bindable(),
		width,
		height,
		duration
	}: {
		entries: Reference[];
		busy: boolean;
		width: number;
		height: number;
		duration: number;
	} = $props();
	let index = $state(0);
	let entry = $derived(entries[index]);
	let tool = $state<Mark['kind']>('pen');
	let label = $state('');
	let color = $state('#2563eb');
	let canvas = $state<HTMLCanvasElement>(null!);
	let file: HTMLInputElement;
	let error = $state('');
	let drag: { id: number; mark: Mark } | undefined;
	let disposed = false;
	$effect(() => () => {
		disposed = true;
	});
	$effect(() => {
		if (entry && canvas) render(canvas, entry.base, entry.marks);
	});
	function replace(update: Partial<Reference>) {
		entries = entries.map((item, i) => (index === i ? { ...item, ...update } : item));
	}
	function change(marks: Mark[], redo: Mark[] = []) {
		try {
			replace({ marks, redo, jpeg: flatten(entry.base, marks) });
			error = '';
		} catch (e) {
			error = String(e);
			render(canvas, entry.base, entry.marks);
		}
	}
	function remove() {
		entries = entries.filter((_, i) => i !== index);
		index = Math.max(0, index - 1);
		error = '';
	}
	async function add(files?: File[]) {
		if (busy) return;
		error = '';
		if (entries.length + (files?.length ?? 1) > 8) {
			error = 'Choose up to eight pictures and sketches per request.';
			return;
		}
		busy = true;
		try {
			const additions: Reference[] = [];
			if (!files) additions.push(sheet(width, height));
			else
				for (const item of files) {
					additions.push(await picture(item));
					if (disposed) return;
				}
			index = entries.length;
			entries = [...entries, ...additions];
		} catch (e) {
			error = e instanceof Error ? e.message : 'Could not open this picture.';
		} finally {
			if (!disposed) busy = false;
		}
	}
	function location(e: PointerEvent) {
		return point(e.clientX, e.clientY, canvas.getBoundingClientRect());
	}
	function start(e: PointerEvent) {
		if (drag || busy || !e.isPrimary || e.button !== 0) return;
		canvas.setPointerCapture(e.pointerId);
		drag = {
			id: e.pointerId,
			mark: { points: [location(e)], kind: tool, color, label: tool === 'pen' ? '' : label.trim() }
		};
	}
	function move(e: PointerEvent) {
		if (!drag || drag.id !== e.pointerId) return;
		const { mark } = drag;
		if (mark.kind === 'pen') mark.points.push(location(e));
		else mark.points[1] = location(e);
		render(canvas, entry.base, [...entry.marks, mark]);
	}
	function finish(e: PointerEvent) {
		if (!drag || drag.id !== e.pointerId) return;
		const { mark } = drag;
		move(e);
		drag = undefined;
		const [x, y] = mark.points[0],
			[u, v] = mark.points.at(-1)!;
		if (mark.kind !== 'pen' && Math.hypot((u - x) * canvas.width, (v - y) * canvas.height) < 4) {
			render(canvas, entry.base, entry.marks);
			return;
		}
		change([...entry.marks, mark]);
		if (mark.kind !== 'pen') label = '';
	}
	function cancel(e: PointerEvent) {
		if (drag?.id !== e.pointerId) return;
		drag = undefined;
		render(canvas, entry.base, entry.marks);
	}
</script>

<div class="board">
	<div class="tools">
		<strong>Visual references</strong>
		<span>{entries.length} / 8</span>
		<input
			hidden
			multiple
			type="file"
			accept="image/png,image/jpeg,image/webp"
			bind:this={file}
			onchange={() => {
				const selected = Array.from(file.files ?? []);
				file.value = '';
				if (selected.length) void add(selected);
			}} />
		<button disabled={busy || entries.length === 8} onclick={() => file.click()}
			>Import pictures</button>
		<button disabled={busy || entries.length === 8} onclick={() => add()}>New sketch</button>
	</div>
	{#if error}<span role="alert">{error}</span>{/if}
	{#if busy}<span role="status">Decoding pictures locally…</span>{/if}
	{#if entry}
		<div class="strip">
			{#each entries as item, i}
				<button
					aria-pressed={i === index}
					disabled={busy}
					aria-label={'Reference ' + (i + 1)}
					onclick={() => {
						index = i;
						error = '';
					}}><img src={item.jpeg} alt="" />{i + 1}</button>
			{/each}
			<button disabled={busy} onclick={remove}>Remove</button>
		</div>
		<div class="tools">
			{#each ['pen', 'block', 'arrow'] as name}
				<button aria-pressed={tool === name} onclick={() => (tool = name as Mark['kind'])}
					>{name === 'pen' ? 'Freehand' : name === 'block' ? 'Block' : 'Arrow'}</button>
			{/each}
			<input aria-label="Ink color" type="color" bind:value={color} />
			{#if tool !== 'pen'}
				<input
					type="text"
					aria-label="Mark label"
					maxlength="64"
					bind:value={label}
					placeholder={'Next ' + tool + ' label'} />
			{/if}
			<button
				disabled={!entry.marks.length}
				onclick={() => change(entry.marks.slice(0, -1), [entry.marks.at(-1)!, ...entry.redo])}
				>Undo</button>
			<button
				disabled={!entry.redo.length}
				onclick={() => change([...entry.marks, entry.redo[0]], entry.redo.slice(1))}>Redo</button>
		</div>
		<div class="paper">
			<canvas
				bind:this={canvas}
				aria-label="Reference drawing surface"
				onpointerdown={start}
				onpointermove={move}
				onpointerup={finish}
				onlostpointercapture={cancel}
				onpointercancel={cancel}></canvas>
		</div>
		<div class="directions">
			<label
				>Caption<input
					type="text"
					placeholder="How should this reference guide the scene?"
					value={entry.caption}
					oninput={(e) => replace({ caption: e.currentTarget.value })} /></label>
			{#if duration > 0}
				<label
					>Time (s)<input
						type="number"
						step="any"
						min="0"
						max={duration}
						placeholder="Any"
						value={entry.at ?? ''}
						oninput={(e) =>
							replace({
								at: e.currentTarget.value === '' ? undefined : e.currentTarget.valueAsNumber
							})} /></label>
			{/if}
		</div>
		{#if entry.marks.some((mark) => mark.kind !== 'pen')}
			<label class="details"
				><input
					type="checkbox"
					checked={entry.includeMarks !== false}
					onchange={(e) => replace({ includeMarks: e.currentTarget.checked })} />Include block and
				arrow labels, colors and coordinates in caption</label>
		{/if}

		{#if entry.at != null && (!Number.isFinite(entry.at) || entry.at < 0 || entry.at > duration)}
			<span role="alert">Choose a time between 0 and {duration} seconds.</span>
		{/if}
	{:else}
		<div class="empty">
			<strong>Start from a picture or a blank frame</strong>
			<span
				>Import PNG, JPEG or WebP. Draw freehand, label blocks or add arrows, then give each
				reference a caption and optional time.</span>
		</div>
	{/if}
	<small
		>Only in this dialog. You can inspect the final images before sharing them with a vision model.</small>
</div>

<style>
	.board {
		display: grid;
		gap: 0.65rem;
		overflow: auto;
		max-height: 62vh;
		padding: 0.15rem;
		font-size: 0.84rem;
	}
	.tools,
	.strip,
	.directions {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		flex-wrap: wrap;
	}
	.strip {
		flex-wrap: nowrap;
		overflow-x: auto;
		padding: 0.1rem;
	}
	.strip img {
		width: 3.1rem;
		height: 1.75rem;
		object-fit: contain;
		vertical-align: middle;
		border-radius: 0.2rem;
		margin-right: 0.4rem;
	}
	.strip button {
		white-space: nowrap;
		padding: 0.2rem 0.45rem;
	}
	.strip button:last-child {
		margin-left: auto;
		padding: 0.35rem 0.65rem;
	}
	.tools span {
		margin-right: auto;
		opacity: 0.72;
	}
	button,
	input {
		color: inherit;
		font: inherit;
		border: 1px solid #ffffff30;
		background: #ffffff08;
		border-radius: 0.35rem;
		padding: 0.38rem 0.55rem;
		min-width: 0;
	}
	button {
		cursor: pointer;
		flex: none;
	}
	button:disabled {
		opacity: 0.42;
		cursor: default;
	}
	button:hover:enabled {
		background: #ffffff18;
	}
	button[aria-pressed='true'] {
		background: color-mix(in srgb, var(--gc-color-accent) 28%, transparent);
		border-color: var(--gc-color-accent);
	}
	input {
		background: #0003;
	}
	input[type='color'] {
		width: 2.2rem;
		height: 1.95rem;
		padding: 0.15rem;
		cursor: pointer;
	}
	input[type='text'] {
		flex: 1;
	}
	label {
		display: grid;
		gap: 0.25rem;
	}
	label:first-child {
		flex: 1;
	}
	.details {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		cursor: pointer;
	}
	input[type='number'] {
		width: 5rem;
	}
	.paper,
	.empty {
		display: grid;
		place-items: center;
		background: #0004;
		border-radius: 0.4rem;
	}
	canvas {
		display: block;
		touch-action: none;
		cursor: crosshair;
		max-width: 100%;
		max-height: 34vh;
	}
	.empty {
		padding: 3rem 12%;
		text-align: center;
		gap: 0.65rem;
		line-height: 1.5;
	}
	.empty span,
	small {
		opacity: 0.75;
	}
	[role='alert'] {
		color: #ffb08e;
	}
</style>
