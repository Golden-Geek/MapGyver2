<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ConfirmationDialog } from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import type { Codec } from './generated/Codec';
	import type { MediaExportSettings } from './generated/MediaExportSettings';
	import { useRecorder } from './state.svelte';

	const minSide = 16;
	const maxSide = 4096;
	const maxPixels = 2 * 3840 * 2160;

	let { source }: { source: { uuid: string; label: string } } = $props();
	const recorder = useRecorder();
	let settings = $state<MediaExportSettings>();
	let width = $state<number | undefined>();
	let height = $state<number | undefined>();
	let anamorphic = $state(false);
	let lastEdited: 0 | 1 = 0;
	let mode = $state<'automatic' | 'manual'>('manual');
	let seconds = $state<number | undefined>(10);
	let started = $state(false);
	let error = $state<string | null>(null);
	const status = $derived(recorder.snapshot?.status);
	const busy = $derived(started && (recorder.canStop || recorder.phase === 'finalizing'));
	const format = new Intl.NumberFormat(undefined, { maximumFractionDigits: 9 });
	const alignment = $derived(settings?.codec === 'Hap' ? 4 : 2);
	const validExtent = $derived(
		validSide(width) &&
			validSide(height) &&
			width % alignment === 0 &&
			height % alignment === 0 &&
			width * height <= maxPixels
	);
	const valid = $derived(
		settings &&
			(mode === 'automatic' ||
				(seconds !== undefined && Number.isFinite(seconds) && seconds > 0)) &&
			validExtent &&
			Number.isInteger(settings.fps) &&
			settings.fps >= 1 &&
			settings.fps <= 120 &&
			settings.directory.trim().length > 0
	);

	$effect(() => {
		const uuid = source.uuid;
		let cancelled = false;
		settings = undefined;
		error = null;
		async function inspect() {
			try {
				const deadline = performance.now() + 2000;
				let result = await recorder.inspectExport(uuid);
				while (!cancelled && result.sourceExtent === null && performance.now() < deadline) {
					await new Promise((resolve) => setTimeout(resolve, 100));
					if (cancelled) return;
					result = await recorder.inspectExport(uuid);
				}
				if (cancelled) return;
				[width, height] = result.extent;
				anamorphic = false;
				lastEdited = 0;
				mode = result.durationSeconds === null ? 'manual' : 'automatic';
				seconds = result.durationSeconds ?? 10;
				settings = result;
			} catch (reason) {
				if (!cancelled) error = reason instanceof Error ? reason.message : String(reason);
			}
		}
		void inspect();
		return () => {
			cancelled = true;
		};
	});

	function validSide(side: number | undefined): side is number {
		return side !== undefined && Number.isInteger(side) && side >= minSide && side <= maxSide;
	}

	function resize(axis: 0 | 1, value: number | undefined) {
		lastEdited = axis;
		if (axis === 0) width = value;
		else height = value;
		if (!settings || anamorphic || !validSide(value)) return;

		const sourceExtent = settings.sourceExtent ?? settings.extent;
		const other = axis === 0 ? 1 : 0;
		const linked = Math.round((value * sourceExtent[other]) / (sourceExtent[axis] * alignment));
		if (other === 0) width = linked * alignment;
		else height = linked * alignment;
	}

	function allowAnamorphic(value: boolean) {
		anamorphic = value;
		if (!value) resize(lastEdited, lastEdited === 0 ? width : height);
	}

	function setCodec(codec: Codec) {
		if (!settings) return;
		settings.codec = codec;
		const side = lastEdited === 0 ? width : height;
		if (!anamorphic && validSide(side)) {
			resize(lastEdited, Math.round(side / alignment) * alignment);
		}
	}

	async function start() {
		if (!settings || !valid || width === undefined || height === undefined) return;
		const result = await recorder.startExport({
			source: source.uuid,
			range: mode === 'automatic' ? { mode } : { mode, seconds: seconds! },
			extent: [width, height],
			fps: settings.fps,
			directory: settings.directory,
			codec: settings.codec
		});
		started = typeof result === 'string';
	}

	async function showFile() {
		const id = recorder.snapshot?.recorder;
		if (!id) return;
		try {
			await invoke('plugin:mapgyver-recorder|open_recording', { recorder: id, reveal: true });
		} catch (reason) {
			error = reason instanceof Error ? reason.message : String(reason);
		}
	}

	const actions = $derived.by(() => {
		if (busy)
			return [
				{
					id: 'cancel',
					label: 'Cancel export',
					disabled: recorder.pending || recorder.phase === 'finalizing',
					action: async () => {
						await recorder.edit('stop');
					}
				}
			];
		const close = {
			id: 'close',
			label: started ? 'Close' : 'Cancel',
			action: recorder.closeExport,
			disabled: recorder.pending
		};
		if (started)
			return recorder.phase === 'saved' && hasDesktopHost()
				? [{ id: 'show', label: 'Show file', action: showFile }, close]
				: [close];
		return [
			{
				id: 'export',
				label: 'Export',
				tone: 'primary' as const,
				disabled: !valid || !recorder.canExport,
				action: start
			},
			close
		];
	});
</script>

<ConfirmationDialog
	open
	title={`Export Media · ${source.label}`}
	titleId="mapgyver-media-export-title"
	{actions}
	errorMessage={error ??
		recorder.error ??
		(started && recorder.phase === 'failed' ? status?.message : null)}>
	{#if started}
		<div class="progress" aria-live="polite">
			{#if recorder.phase === 'arming'}
				<p>Preparing export…</p>
			{:else if recorder.phase === 'recording'}
				<p>Rendered {status?.frames ?? 0} of {status?.targetFrames ?? 0} frames</p>
				<progress
					aria-label="Export progress"
					max={status?.targetFrames ?? 1}
					value={status?.frames ?? 0}></progress>
			{:else if recorder.phase === 'finalizing'}
				<p>Saving video…</p>
			{:else if recorder.phase === 'saved'}
				<p>Saved {status?.frames ?? 0} frames</p>
				<p class="path">{status?.folder}</p>
			{:else if recorder.phase === 'idle'}
				<p>{status?.message ?? 'Export cancelled'}</p>
			{/if}
		</div>
	{:else if settings}
		<div class="settings">
			<label>
				Duration
				<select bind:value={mode} data-dialog-focus aria-label="Duration">
					<option value="automatic" disabled={settings.durationSeconds === null}>
						{settings.durationSeconds === null
							? 'Automatic'
							: `Automatic (${format.format(settings.durationSeconds)} s)`}
					</option>
					<option value="manual">Manual</option>
				</select>
			</label>
			{#if mode === 'manual'}
				<label>
					Duration (seconds)
					<input type="number" min="0" step="any" bind:value={seconds} />
				</label>
			{/if}
			<div class="row">
				<label>
					Width
					<input
						type="number"
						min={minSide}
						max={maxSide}
						step={alignment}
						bind:value={() => width, (value) => resize(0, value)} />
				</label>
				<label>
					Height
					<input
						type="number"
						min={minSide}
						max={maxSide}
						step={alignment}
						bind:value={() => height, (value) => resize(1, value)} />
				</label>
				<label
					>Frames per second <input
						type="number"
						min="1"
						max="120"
						bind:value={settings.fps} /></label>
			</div>
			<label class="checkbox">
				<input type="checkbox" bind:checked={() => anamorphic, allowAnamorphic} />
				Allow anamorphic stretching
			</label>
			{#if !validExtent}
				<p class="note">
					{#if validSide(width) && validSide(height) && width * height > maxPixels}
						Reduce the export resolution to fit within the pixel limit.
					{:else}
						Use dimensions from {minSide} to {maxSide} pixels, each divisible by {alignment}.
					{/if}
				</p>
			{/if}
			<label>
				Video format
				<select bind:value={() => settings?.codec ?? 'H264', setCodec}>
					<option value="H264">H.264 (MP4)</option>
					<option value="H265">H.265 (MP4)</option>
					<option value="ProRes">ProRes (MOV)</option>
					<option value="Hap">Hap (MOV)</option>
				</select>
			</label>
			<label>Output folder <input type="text" bind:value={settings.directory} /></label>
			<p class="note">Video only. Relative folders start at the project folder.</p>
		</div>
	{:else if !error}
		<p>Reading media settings…</p>
	{/if}
</ConfirmationDialog>

<style>
	.settings,
	label,
	.progress {
		display: grid;
		gap: 0.4rem;
	}
	.settings {
		gap: 0.8rem;
	}
	.row {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 0.55rem;
	}
	.checkbox {
		display: flex;
		align-items: center;
	}
	input:not([type='checkbox']),
	select {
		box-sizing: border-box;
		width: 100%;
		min-width: 0;
		padding: 0.38rem 0.5rem;
		border: 1px solid var(--gc-border, #555);
		border-radius: 0.25rem;
		background: var(--gc-color-panel, #202020);
		color: inherit;
		font: inherit;
	}
	progress {
		width: 100%;
	}
	.note {
		font-size: 0.85em;
		opacity: 0.8;
	}
	.path {
		overflow-wrap: anywhere;
	}
</style>
