<script lang="ts">
	import { IconButton } from 'golden_ui';
	import settingsIcon from 'golden_ui/style/icons/settings.svg';
	import { useRecorder } from './state.svelte';

	const recorder = useRecorder();
	const label = $derived(
		recorder.canStop && recorder.snapshot?.status.targetFrames
			? 'Cancel export'
			: recorder.phase === 'arming'
				? 'Cancel arming'
				: recorder.phase === 'recording'
					? 'Stop recording'
					: recorder.phase === 'finalizing'
						? 'Saving take…'
						: 'Record'
	);

	const starting = $derived(!recorder.canStop && recorder.phase !== 'finalizing');
	const disabled = $derived(
		recorder.pending ||
			recorder.phase === 'finalizing' ||
			(starting && recorder.startBlock !== null)
	);
</script>

{#if recorder.snapshot}
	<div class="recorder-controls" role="group" aria-label="Recorder controls">
		<button
			type="button"
			class="record-control"
			class:live={recorder.canStop}
			class:failed={recorder.error || recorder.phase === 'failed'}
			aria-label={label}
			{disabled}
			title={starting ? (recorder.startBlock ?? recorder.error ?? label) : label}
			onclick={() => void recorder.edit(recorder.canStop ? 'stop' : 'start')}>
			<svg viewBox="0 0 20 20" aria-hidden="true">
				{#if recorder.canStop}
					<rect x="5.5" y="5.5" width="9" height="9" rx="1.5" fill="currentColor" />
				{:else if recorder.phase === 'finalizing'}
					<path
						d="M10 3.5a6.5 6.5 0 1 1-6.5 6.5"
						fill="none"
						stroke="currentColor"
						stroke-linecap="round"
						stroke-width="1.5" />
				{:else}
					<circle cx="10" cy="10" r="6.25" fill="none" stroke="currentColor" stroke-width="1.3" />
					<circle cx="10" cy="10" r="3.5" fill="currentColor" />
				{/if}
			</svg>
		</button>
		<span class="divider" aria-hidden="true"></span>
		<span class="settings-control">
			<IconButton
				icon={settingsIcon}
				label="Open Recorder and settings"
				onclick={recorder.openPanelAndSettings} />
		</span>
	</div>
{/if}

<style>
	.recorder-controls {
		display: inline-flex;
		align-items: center;
		gap: 0.1rem;
		padding: 0.08rem 0.12rem;
		border: 1px solid color-mix(in srgb, currentColor 14%, transparent);
		border-radius: 0.42rem;
		background: color-mix(in srgb, currentColor 5%, transparent);
	}
	.divider {
		inline-size: 1px;
		block-size: 0.95rem;
		background: color-mix(in srgb, currentColor 17%, transparent);
	}
	.settings-control {
		position: relative;
		display: inline-flex;
	}
	.settings-control::after {
		content: '';
		position: absolute;
		inset-inline-end: 0.13rem;
		inset-block-end: 0.12rem;
		inline-size: 0.43rem;
		block-size: 0.43rem;
		border-radius: 50%;
		background: #f57986;
		box-shadow: 0 0 0 1px var(--gc-color-panel, #202020);
		pointer-events: none;
	}
	.record-control {
		display: grid;
		place-items: center;
		inline-size: 1.65rem;
		block-size: 1.65rem;
		padding: 0;
		border: 0;
		border-radius: 0.25rem;
		background: transparent;
		color: #f57986;
		cursor: pointer;
	}
	.record-control.live,
	.record-control.failed,
	.record-control:hover:not(:disabled) {
		background: color-mix(in srgb, currentColor 18%, transparent);
	}
	.record-control:disabled {
		opacity: 0.45;
		cursor: default;
	}
	.record-control:focus-visible {
		outline: 0.1rem solid var(--gc-focus-color, #a3bfff);
		outline-offset: -0.05rem;
	}
	.record-control svg {
		inline-size: 1.25rem;
		block-size: 1.25rem;
	}
</style>
