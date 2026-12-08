<script lang="ts">
	let { state }: { state: 'launching' | 'quitting' } = $props();
	const label = $derived(state === 'launching' ? 'Launching' : 'Quitting');
</script>

<span
	class="lifecycle"
	data-app-lifecycle={state}
	role="status"
	aria-label={`App ${label.toLowerCase()}`}
	title={`App ${label.toLowerCase()}`}>
	<svg
		viewBox="0 0 16 16"
		aria-hidden="true"
		fill="none"
		stroke="currentColor"
		stroke-width="1.5"
		stroke-linecap="round"
		stroke-linejoin="round">
		{#if state === 'launching'}
			<path d="M8 3v10M4.5 6.5 8 3l3.5 3.5" />
		{:else}
			<path d="M8 3v10M4.5 9.5 8 13l3.5-3.5" />
		{/if}
	</svg>
</span>

<style>
	.lifecycle {
		display: inline-flex;
		align-items: center;
		flex: none;
		padding-inline: 0.22rem;
		border-radius: 0.2rem;
		background: var(--gc-color-panel);
		color: var(--gc-color-warning);
	}
	[data-app-lifecycle='launching'] {
		color: var(--gc-color-focus);
	}
	svg {
		width: 0.85rem;
		height: 0.85rem;
	}
</style>
