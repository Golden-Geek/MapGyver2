<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ConfirmationDialog } from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import type { MediaExportSettings } from './generated/MediaExportSettings';
	import { useRecorder } from './state.svelte';

	let { source }: { source: { uuid: string; label: string } } = $props();
	const recorder = useRecorder();
	let settings = $state<MediaExportSettings>();
	let mode = $state<'automatic' | 'manual'>('manual');
	let seconds = $state<number | undefined>(10);
	let started = $state(false);
	let error = $state<string | null>(null);
	const status = $derived(recorder.snapshot?.status);
	const busy = $derived(started && (recorder.canStop || recorder.phase === 'finalizing'));
	const format = new Intl.NumberFormat(undefined, { maximumFractionDigits: 9 });
	const valid = $derived(
		settings &&
			(mode === 'automatic' ||
				(seconds !== undefined && Number.isFinite(seconds) && seconds > 0)) &&
			settings.extent.every((side) => Number.isInteger(side) && side >= 16 && side <= 4096) &&
			Number.isInteger(settings.fps) &&
			settings.fps >= 1 &&
			settings.fps <= 120 &&
			settings.directory.trim().length > 0
	);

	$effect(() => {
		const uuid = source.uuid;
		let cancelled = false;
		void recorder.inspectExport(uuid).then(
			(result) => {
				if (cancelled) return;
				settings = result;
				if (result.durationSeconds !== null) {
					mode = 'automatic';
					seconds = result.durationSeconds;
				}
			},
			(reason) => {
				if (!cancelled) error = reason instanceof Error ? reason.message : String(reason);
			}
		);
		return () => {
			cancelled = true;
		};
	});

	async function start() {
		if (!settings || !valid) return;
		const result = await recorder.startExport({
			source: source.uuid,
			range: mode === 'automatic' ? { mode } : { mode, seconds: seconds! },
			extent: settings.extent,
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
				<label
					>Width <input type="number" min="16" max="4096" bind:value={settings.extent[0]} /></label>
				<label
					>Height <input
						type="number"
						min="16"
						max="4096"
						bind:value={settings.extent[1]} /></label>
				<label
					>Frames per second <input
						type="number"
						min="1"
						max="120"
						bind:value={settings.fps} /></label>
			</div>
			<label>
				Video format
				<select bind:value={settings.codec}>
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
	input,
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
