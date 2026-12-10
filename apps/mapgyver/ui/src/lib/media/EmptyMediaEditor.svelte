<script lang="ts">
	import { appState } from 'golden_ui';
	import { useDocumentSelection } from '../selection.svelte';
	import { invokeMediaEdit } from './operations';
	import type { MediaKind } from './generated/MediaKind';

	let {
		kind,
		message
	}: {
		kind: Extract<MediaKind, 'Matrix' | 'Sequence' | 'Composition' | 'ParticleSystem'>;
		message: string;
	} = $props();
	const label = $derived(kind === 'ParticleSystem' ? 'Particle System' : kind);
	const selection = useDocumentSelection();
	const session = $derived(appState.session);
	let pending = $state(false);
	let error = $state('');
	const disabled = $derived(
		pending ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.historyBusy ||
			session.hasActiveEditSession
	);

	async function create() {
		const current = session;
		if (!current || disabled) return;
		const selectCreated = selection.capture();
		pending = true;
		error = '';
		try {
			const result = await invokeMediaEdit(current, {
				kind: 'CreateMedia',
				media_kind: kind,
				label: null
			});
			if (result.kind !== 'Created') throw new Error('Unexpected media creation reply');
			selectCreated(result.reference.media);
		} catch (failure) {
			error = `Could not create ${label}: ${failure instanceof Error ? failure.message : String(failure)}`;
		} finally {
			pending = false;
		}
	}
</script>

<div class="editor-empty" aria-busy={pending}>
	<p>{message}</p>
	<button type="button" {disabled} onclick={create}>Add a new {label}</button>
	{#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
	.editor-empty {
		justify-items: center;
		gap: 0.6rem;
	}
	p {
		margin: 0;
	}
	button {
		padding: 0.35rem 0.7rem;
		border: 1px solid var(--gc-color-panel-outline);
		border-radius: 0.3rem;
		background: var(--gc-color-panel);
		color: var(--gc-color-text);
		font: inherit;
	}
	button:disabled {
		cursor: default;
		opacity: 0.55;
	}
	.error {
		color: var(--color-error, #e88);
	}
</style>
