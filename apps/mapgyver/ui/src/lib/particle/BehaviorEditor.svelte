<script lang="ts">
	import { appState, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import EmbeddedShaderEditor from '../shader/EmbeddedShaderEditor.svelte';
	import { invokeMediaEdit } from '../media/operations';
	import type { MediaEdit } from '../media/generated/MediaEdit';
	import type { ParticleInputRole } from '../media/generated/ParticleInputRole';
	import type { ParticleInputType } from '../media/generated/ParticleInputType';
	import { children } from './scene';
	import { useDocumentSelection } from '../selection.svelte';

	let {
		definition,
		external = false,
		session,
		diagnostics,
		onclose
	}: {
		definition: UiNodeDto;
		external?: boolean;
		session: WorkbenchSession;
		diagnostics?: string | null;
		onclose(): void;
	} = $props();
	const fields = $derived(children(session, definition));
	const source = $derived(external ? definition : fields.find((node) => node.decl_id === 'source'));
	const hook = $derived(fields.find((node) => node.decl_id === 'hook'));
	const inputs = $derived(fields.filter((node) => node.decl_id.startsWith('glsl/')));
	const roles: Record<ParticleInputType, ParticleInputRole[]> = {
		Float: ['None', 'Radius'],
		Vec3: ['None', 'Center', 'Rotation', 'Extent'],
		Color: ['None']
	};
	let symbol = $state('');
	let kind = $state<ParticleInputType>('Float');
	let role = $state<ParticleInputRole>('None');
	let busy = $state(false);
	let error = $state('');
	const blocked = $derived(
		busy ||
			session.status !== 'connected' ||
			session.hasActiveEditSession ||
			session.loading.visible
	);
	const selection = useDocumentSelection();
	async function apply(edit: MediaEdit) {
		if (blocked) return;
		busy = true;
		error = '';
		const generation = session.projectGeneration;
		const selectCreated = selection.capture();
		try {
			const result = await invokeMediaEdit(session, edit);
			if (appState.session !== session || generation !== session.projectGeneration) return;
			if (result.kind === 'ParticleBehaviorInstantiated') {
				selectCreated(result.instance);
			} else if (edit.kind === 'DeclareParticleBehaviorInput') {
				symbol = '';
			}
		} catch (cause) {
			error = cause instanceof Error ? cause.message : String(cause);
		} finally {
			busy = false;
		}
	}
</script>

<section class="behavior" aria-label="Particle GLSL editor">
	<header>
		<strong>{definition.meta.label}</strong>
		{#if !external}<span
				>· {hook?.data.kind === 'parameter' && hook.data.param.value.kind === 'enum'
					? hook.data.param.value.value
					: 'Behavior'} hook</span>
			<button
				type="button"
				disabled={blocked}
				onclick={() =>
					void apply({ kind: 'InstantiateParticleBehavior', definition: definition.uuid })}
				>Add instance</button
			>{/if}
		<button type="button" onclick={onclose} aria-label="Close GLSL source">Close</button>
	</header>
	<div class="behavior-body" class:embedded={external}>
		<div class="source">
			{#if source}
				{#key source.uuid}<EmbeddedShaderEditor
						node={source}
						{session}
						sourceLabel="GLSL behavior source"
						applyLabel="Apply GLSL behavior" />{/key}
			{/if}
		</div>
		{#if !external}<aside aria-label="GLSL declared inputs">
				<h3>Inputs</h3>
				<p>Defaults and hook type live in the Inspector.</p>
				{#each inputs as input (input.uuid)}
					{@const name = input.decl_id.slice('glsl/'.length)}
					<div class="field">
						<code>inputs.{name}</code><button
							type="button"
							aria-label={`Remove input ${name}`}
							disabled={blocked}
							onclick={() =>
								void apply({
									kind: 'RemoveParticleBehaviorInput',
									definition: definition.uuid,
									symbol: name
								})}>×</button>
					</div>
				{/each}
				<form
					onsubmit={(e) => {
						e.preventDefault();
						void apply({
							kind: 'DeclareParticleBehaviorInput',
							definition: definition.uuid,
							symbol,
							input_type: kind,
							role
						});
					}}>
					<input
						aria-label="GLSL input symbol"
						placeholder="symbol"
						bind:value={symbol}
						maxlength="32" />
					<select
						aria-label="GLSL input type"
						bind:value={kind}
						onchange={() => {
							role = 'None';
						}}>
						<option>Float</option><option>Vec3</option><option>Color</option>
					</select>
					<select aria-label="GLSL spatial role" bind:value={role}>
						{#each roles[kind] as option (option)}<option>{option}</option>{/each}
					</select>
					<button type="submit" disabled={blocked || !symbol.trim() || inputs.length >= 4}
						>Declare input</button>
				</form>
			</aside>{/if}
	</div>
	{#if !external || error || diagnostics}<div
			class="diagnostic"
			role="status"
			data-particle-compile-status>
			{error || diagnostics || 'Waiting for native GLSL compiler…'}
		</div>{/if}
</section>

<style>
	.behavior-body.embedded {
		grid-template-columns: 1fr;
	}
	.behavior {
		flex: 0 0 min(48%, 25rem);
		display: flex;
		flex-direction: column;
		min-height: 0;
		background: var(--gc-color-panel);
		border-top: 1px solid #8da6c346;
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		padding: 0.3rem 0.6rem;
		font-size: 0.79rem;
	}
	header span {
		flex: 1;
		opacity: 0.8;
	}
	.behavior-body {
		display: grid;
		grid-template-columns: minmax(0, 1fr) clamp(9rem, 27%, 16rem);
		gap: 0.45rem;
		min-height: 0;
		flex: 1;
	}
	.source {
		height: 100%;
		min-height: 0;
		overflow: hidden;
	}
	aside {
		overflow: auto;
		font-size: 0.75rem;
		padding: 0.25rem 0.4rem;
		border-inline-start: 1px solid #8da6c346;
	}
	h3,
	p {
		margin: 0 0 0.4rem;
	}
	p {
		opacity: 0.8;
	}
	.field {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.25rem;
		padding: 0.15rem 0;
	}
	form {
		display: grid;
		gap: 0.25rem;
		margin-block: 0.4rem;
	}
	button,
	select,
	input {
		color: inherit;
		background: var(--gc-color-background);
		border: 1px solid #8da6c346;
		border-radius: 0.25rem;
		font: inherit;
		padding: 0.24rem 0.35rem;
		min-width: 0;
	}
	button {
		cursor: pointer;
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.diagnostic {
		flex: none;
		max-height: 5rem;
		overflow: auto;
		font: 0.73rem var(--font-mono, monospace);
		white-space: pre-wrap;
		padding: 0.33rem 0.6rem;
		color: var(--gc-muted-text-color, #b9c9de);
	}
</style>
