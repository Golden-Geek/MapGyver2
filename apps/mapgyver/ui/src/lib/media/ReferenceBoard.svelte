<script lang="ts">
	import { flatten, picture, point, render, sheet, type Mark, type Reference } from './references';
	import { eligible, inferTarget, resolveMark, depthAt } from './frame-guides';
	import type { Generation } from './generation.svelte';
	let {
		job,
		entries = $bindable(),
		busy = $bindable(),
		width,
		height,
		duration
	}: {
		job: Generation;
		entries: Reference[];
		busy: boolean;
		width: number;
		height: number;
		duration: number;
	} = $props();
	let index = $state(0);
	let captureTime = $state<number>();
	let key = $state(false);
	let notice = $state('');
	const cues = $derived(
		(job.source?.input.cues ?? []) as {
			at: number;
			scene?: string;
			motion?: string;
			camera?: string;
		}[]
	);
	const fps = $derived(Number(job.source?.input.fps ?? 1));
	function format(v: readonly number[]) {
		return v.map((n) => Number(n.toFixed(3))).join(', ');
	}
	let entry = $derived(entries[index]);
	const last = $derived(entry?.marks.at(-1));
	const edit = $derived(entry?.frame && last ? resolveMark(entry.frame, last) : null);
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
		if (entry && canvas) {
			render(canvas, entry.base, entry.marks);
			if (edit && entry.frame) {
				const ctx = canvas.getContext('2d')!;
				const [w, h] = entry.frame.view.viewport;
				ctx.save();
				ctx.scale(canvas.width / w, canvas.height / h);
				ctx.strokeStyle = '#52ffbf';
				ctx.lineWidth = 2;
				ctx.setLineDash([6, 4]);
				ctx.strokeRect(edit.box.left, edit.box.top, edit.box.width, edit.box.height);
				ctx.setLineDash([]);
				ctx.beginPath();
				ctx.arc(...edit.center, 4, 0, Math.PI * 2);
				ctx.stroke();
				ctx.restore();
			}
		}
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
	function retarget(slot: number, depth?: number) {
		if (!last || !entry.frame) return;
		if (slot >= 0 && last.kind === 'arrow' && depth === undefined)
			depth = depthAt(entry.frame, slot);
		replace({ marks: [...entry.marks.slice(0, -1), { ...last, slot, depth }] });
	}
	async function capture() {
		if (busy || entries.length >= 8) return;
		error = notice = '';
		busy = true;
		try {
			const next = await job.freeze(captureTime);
			if (disposed) return;
			index = entries.length;
			entries = [...entries, next];
			tool = 'arrow';
			key = false;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			if (!disposed) busy = false;
		}
	}
	async function apply() {
		if (!edit || busy || !entry.frame) return;
		error = notice = '';
		busy = true;
		try {
			const name = entry.frame.targets[edit.slot].name;
			const result = await job.applyFrame(entry.frame, edit, key);
			if (disposed) return;
			entries = entries.map((item, i) =>
				i === index ? { ...result, caption: item.caption, includeMarks: item.includeMarks } : item
			);
			notice =
				'Updated @' +
				name +
				' locally. Projection verified within half a pixel. Undo restores the previous edit.';
			key = false;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			if (!disposed) busy = false;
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
		notice = '';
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
		if (entry.frame && mark.kind !== 'pen') {
			mark.slot = inferTarget(entry.frame, mark);
			if (mark.kind === 'arrow' && mark.slot >= 0) mark.depth = depthAt(entry.frame, mark.slot);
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
	{#if job.source?.frameGuides}
		<div class="tools freeze">
			<select
				aria-label="Snapshot source"
				value={captureTime == null ? 'cursor' : String(captureTime)}
				onchange={(e) =>
					(captureTime =
						e.currentTarget.value === 'cursor' ? undefined : Number(e.currentTarget.value))}>
				<option value="cursor">Playhead</option>
				{#each cues as cue}
					<option value={String(cue.at)}
						>{cue.at}s · {(cue.scene || cue.motion || cue.camera || 'Cue').slice(0, 27)}</option>
				{/each}
				{#if captureTime != null && !cues.some((c) => c.at === captureTime)}
					<option value={String(captureTime)}>Custom frame</option>
				{/if}
			</select>
			<label
				>Frame <input
					type="number"
					min="0"
					max={Math.ceil(duration * fps) - 1}
					step="1"
					placeholder="Now"
					value={captureTime == null ? '' : Math.round(captureTime * fps)}
					oninput={(e) =>
						(captureTime =
							e.currentTarget.value === ''
								? undefined
								: e.currentTarget.valueAsNumber / fps)} /></label>
			<button
				disabled={busy ||
					entries.length >= 8 ||
					(captureTime != null &&
						(!Number.isFinite(captureTime) || captureTime < 0 || captureTime >= duration))}
				onclick={capture}>Freeze frame</button>
			{#if entry?.frame}<strong
					>Frame {Math.round((Number(entry.frame.at) * fps) / 1e9)} · {Number(
						(Number(entry.frame.at) / 1e9).toFixed(4)
					)} s</strong
				>{/if}
		</div>
	{/if}
	{#if notice}<span role="status">{notice}</span>{/if}
	{#if error}<span role="alert">{error}</span>{/if}
	{#if busy}<span role="status">Preparing image locally…</span>{/if}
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
					>{name === 'pen'
						? 'Freehand'
						: name === 'block'
							? entry.frame
								? 'Scale box'
								: 'Block'
							: entry.frame
								? 'Move arrow'
								: 'Arrow'}</button>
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
		{#if entry.frame}
			{@const frame = entry.frame}
			{#if frame.guard !== job.source?.guard}<small
					>This snapshot predates the last edit. Freeze another frame to apply a local transform.</small
				>{/if}
			{#if last && last.kind !== 'pen'}
				<div class="guide">
					<div class="tools">
						<label
							>Target
							<select
								aria-label="Mark target"
								value={last.slot ?? -1}
								onchange={(e) => retarget(Number(e.currentTarget.value))}>
								<option value={-1}>Choose an object</option>
								{#each frame.targets as target, i}
									{#if eligible(frame, i, last.kind === 'block')}<option value={i}
											>@{target.name}</option
										>{/if}
								{/each}
							</select>
						</label>
						{#if last.kind === 'arrow' && last.slot != null && last.slot >= 0}
							<label
								>Depth<input
									type="number"
									min="0.021"
									step="any"
									value={Number((last.depth ?? depthAt(frame, last.slot)).toFixed(5))}
									oninput={(e) => retarget(last!.slot!, e.currentTarget.valueAsNumber)} /></label>
						{/if}
						{#if frame.editable && job.phase === 'ready'}
							<label><input type="checkbox" bind:checked={key} />Key at frame</label>
							<button disabled={busy || !edit || frame.guard !== job.source?.guard} onclick={apply}
								>Apply locally</button>
						{/if}
					</div>
					{#if edit}
						<strong
							>{edit.factor ? 'Size ×' + Number(edit.factor.toFixed(3)) : 'Position'} · [{format(
								edit.before
							)}] → [{format(edit.value)}]</strong>
						<small
							>Dashed preview stays local. {job.phase === 'focus'
								? 'Return to the full prompt to apply locally.'
								: !frame.editable
									? 'Use the image as a visual direction.'
									: key
										? 'Add a correction key on an active track.'
										: 'Shift the base value and all track endpoints.'} Applying uses only the last mark
							and refreshes this picture.</small>
					{:else}<small
							>Choose a target and a valid depth or box. Only supported shapes allow local scaling.</small
						>{/if}
				</div>
			{:else}
				<small
					>Drag an arrow from an object to move it. Draw a box around a cube or sphere to fit its
					size proportionally around the current center.</small>
			{/if}
		{/if}
		<div class="directions">
			<label
				>Caption<input
					type="text"
					placeholder="How should this reference guide the scene?"
					value={entry.caption}
					oninput={(e) => replace({ caption: e.currentTarget.value })} /></label>
			{#if duration > 0 && !entry.frame}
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
		{#if entry.frame || entry.marks.some((mark) => mark.kind !== 'pen')}
			<label class="details"
				><input
					type="checkbox"
					checked={entry.includeMarks !== false}
					onchange={(e) => replace({ includeMarks: e.currentTarget.checked })} />{entry.frame
					? 'Include camera, targets and coordinates in caption'
					: 'Include block and arrow labels, colors and coordinates in caption'}</label>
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
		grid-auto-rows: max-content;
		gap: 0.5rem;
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
	.guide {
		display: grid;
		gap: 0.35rem;
		padding: 0.5rem;
		background: #ffffff09;
		border-radius: 0.35rem;
	}
	.guide strong {
		color: #65dfb8;
	}
	.tools label {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		flex: none;
	}
	.tools input[type='checkbox'] {
		width: 1rem;
		height: 1rem;
	}
	select {
		max-width: 13rem;
		color-scheme: dark;
	}
	button,
	select,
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
		max-height: 30vh;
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
