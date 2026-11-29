<script lang="ts">
	import type { WorkbenchSession } from 'golden_ui';
	import type { ChannelReference } from './generated/ChannelReference';
	import type { WebcamCatalog } from './generated/WebcamCatalog';
	import type { WebcamControlInfo } from './generated/WebcamControlInfo';
	import type { WebcamMode } from './generated/WebcamMode';
	import type { WebcamSettings } from './generated/WebcamSettings';
	import { invokeMediaEdit } from './operations';

	let {
		session,
		reference,
		settings,
		busy,
		configure
	}: {
		session: WorkbenchSession;
		reference: ChannelReference;
		settings: WebcamSettings;
		busy: boolean;
		configure: (settings: WebcamSettings) => Promise<unknown>;
	} = $props();

	let catalog = $state.raw<WebcamCatalog>();
	let catalogDevice = $state<string | null>();
	let error = $state('');
	let refresh = $state(0);
	const current = $derived(catalogDevice === settings.device ? catalog : undefined);
	const modes = $derived(current?.modes ?? []);
	const controls = $derived(current?.controls ?? []);
	const modeId = (mode: WebcamMode | null) =>
		mode
			? [mode.width, mode.height, mode.fps_numerator, mode.fps_denominator, mode.format].join(':')
			: '';
	const modeLabel = (mode: WebcamMode) => {
		const fps = Number((mode.fps_numerator / mode.fps_denominator).toFixed(2));
		return `${mode.width} × ${mode.height} · ${fps} fps · ${mode.format}`;
	};

	$effect(() => {
		const device = settings.device;
		const currentSession = session;
		const target = reference;
		const request = refresh;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		async function read(force = false) {
			try {
				const result = await invokeMediaEdit(currentSession, {
					kind: 'InspectWebcam',
					reference: target,
					refresh: force
				});
				if (stopped) return;
				if (result.kind === 'WebcamCatalog') {
					catalogDevice = device;
					catalog = result.catalog;
					error = '';
				}
			} catch (cause) {
				if (!stopped) error = String(cause);
			}
			if (!stopped && catalog?.supported !== false)
				timer = setTimeout(read, catalog?.loading ? 400 : 2000);
		}
		void read(request > 0 && request !== handledRefresh);
		handledRefresh = request;
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
	let handledRefresh = 0;

	function setControl(info: WebcamControlInfo, kind: string, manual = info.value) {
		const controls = { ...settings.controls };
		if (kind === '') delete controls[info.control];
		if (kind === 'Auto') controls[info.control] = { kind: 'Auto' };
		if (kind === 'Manual') {
			const value = info.minimum + Math.round((manual - info.minimum) / info.step) * info.step;
			const maximum =
				info.minimum + Math.floor((info.maximum - info.minimum) / info.step) * info.step;
			controls[info.control] = {
				kind: 'Manual',
				value: Math.max(info.minimum, Math.min(maximum, value))
			};
		}
		void configure({ ...settings, controls });
	}
</script>

{#if catalog?.supported !== false}
	<div class="camera-row">
		<label>
			Camera
			<select
				value={settings.device ?? ''}
				disabled={busy || !catalog}
				onchange={(event) => {
					const device = event.currentTarget.value || null;
					void configure({ device, mode: null, controls: {} });
				}}>
				<option value="">No camera selected</option>
				{#if settings.device && !catalog?.devices.some((device) => device.id === settings.device)}
					<option value={settings.device}>Selected camera (unavailable)</option>
				{/if}
				{#each catalog?.devices ?? [] as device (device.id)}
					<option value={device.id}>{device.name}</option>
				{/each}
			</select>
		</label>
		<button type="button" disabled={busy || current?.loading} onclick={() => refresh++}>
			Refresh cameras
		</button>
	</div>
	{#if settings.device}
		<label>
			Capture Resolution
			<select
				value={modeId(settings.mode)}
				disabled={busy || (!modes.length && !settings.mode)}
				onchange={(event) => {
					const mode = modes.find((mode) => modeId(mode) === event.currentTarget.value) ?? null;
					void configure({ ...settings, mode });
				}}>
				<option value="">Automatic</option>
				{#if settings.mode && !modes.some((mode) => modeId(mode) === modeId(settings.mode))}
					<option value={modeId(settings.mode)}>{modeLabel(settings.mode)} (unavailable)</option>
				{/if}
				{#each modes as mode (modeId(mode))}
					<option value={modeId(mode)}>{modeLabel(mode)}</option>
				{/each}
			</select>
		</label>
		{#if current?.active_mode && !settings.mode}
			<p>Capturing {modeLabel(current.active_mode)}</p>
		{/if}
		{#each controls as info (info.control)}
			{@const configured = settings.controls[info.control]}
			<div class="control-row">
				<label>
					{info.label}
					<select
						value={configured?.kind ?? ''}
						disabled={busy}
						onchange={(event) => setControl(info, event.currentTarget.value)}>
						<option value="">Device setting</option>
						{#if info.supports_auto}<option value="Auto">Auto</option>{/if}
						{#if info.supports_manual}<option value="Manual">Manual</option>{/if}
					</select>
				</label>
				{#if configured?.kind === 'Manual' && info.supports_manual}
					<input
						aria-label={`${info.label} value`}
						type="number"
						min={info.minimum}
						max={info.maximum}
						step={info.step}
						value={configured.value}
						disabled={busy}
						onchange={(event) => {
							const value = event.currentTarget.valueAsNumber;
							if (Number.isFinite(value)) setControl(info, 'Manual', value);
							else event.currentTarget.value = String(configured.value);
						}} />
				{/if}
			</div>
		{/each}
	{/if}
{/if}
{#if error}
	<p role="alert">{error}</p>
{:else if current?.message}
	<p role="status">{current.message}</p>
{:else if !current || current.loading}
	<p role="status">Reading camera capabilities…</p>
{:else if !current.devices.length}
	<p role="status">No webcams found.</p>
{/if}

<style>
	label {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}
	.camera-row,
	.control-row {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: 0.3rem;
		align-items: end;
	}
	.control-row input {
		width: 6rem;
	}
	select,
	input,
	button {
		font: inherit;
		min-width: 0;
	}
	p {
		margin: 0;
	}
</style>
