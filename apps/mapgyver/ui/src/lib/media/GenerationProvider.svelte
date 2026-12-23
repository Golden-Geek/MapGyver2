<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { untrack } from 'svelte';
	import type { UiNodeDto } from 'golden_ui';
	import type { ChatGptStatus } from 'golden_ui/generated/extension_contracts/ChatGptStatus.ts';
	import type { LocalAiModel } from 'golden_ui/generated/extension_contracts/LocalAiModel.ts';
	import type { Generation } from './generation.svelte';

	let { job }: { job: Generation } = $props();
	const provider = $derived(job.source?.provider ?? '');
	const model = $derived(job.source?.model ?? '');
	const session = $derived(job.session);
	const graph = $derived(session.graph.state);
	function child(parent: UiNodeDto | null | undefined, id: string) {
		return parent?.children
			.map((node) => session.getNodeData(node))
			.find((node) => node?.decl_id === id);
	}
	function param(node: UiNodeDto | null | undefined) {
		return node?.data.kind === 'parameter' ? node.data.param : undefined;
	}
	const preferences = $derived(
		child(graph.rootId === null ? null : session.getNodeData(graph.rootId), 'preferences')
	);
	const ai = $derived(child(preferences, 'ai_providers'));
	const providerNode = $derived(child(ai, 'provider'));
	const providers = $derived(param(providerNode)?.constraints.enum_options ?? []);
	const connection = $derived(child(ai, provider));
	const modelNode = $derived(child(connection, 'model'));
	const local = $derived(provider === 'lm_studio');
	const chatgpt = $derived(provider === 'chatgpt');
	const port = $derived(param(child(connection, 'port'))?.value);
	const effortNode = $derived(child(connection, 'reasoning_effort'));
	const efforts = $derived(param(effortNode)?.constraints.enum_options ?? []);
	const effort = $derived(param(effortNode)?.value);
	const skipNode = $derived(child(connection, 'skip_reasoning'));
	const skip = $derived(param(skipNode)?.value);

	type Model = { id: string; label: string; canSkipReasoning?: boolean };
	let catalog = $state.raw<Model[]>([]);
	let pending = $state(false);
	let issue = $state('');
	let sequence = 0;
	const selected = $derived(catalog.find((entry) => entry.id === model));
	const disabled = $derived(job.savingAiPreference || session.hasActiveEditSession);

	async function refresh(providerId: string, localPort?: number) {
		const request = ++sequence;
		catalog = [];
		issue = '';
		pending = true;
		try {
			if (providerId === 'lm_studio') {
				const models = await invoke<LocalAiModel[]>('lm_studio_models', { port: localPort });
				if (request !== sequence) return;
				catalog = models.map((item) => ({
					id: item.key,
					label: item.name,
					canSkipReasoning: item.canSkipReasoning
				}));
				if (!catalog.length) issue = 'No language models found in LM Studio.';
			} else {
				const status = await invoke<ChatGptStatus>('chatgpt_account', {
					request: { action: 'models' }
				});
				if (request !== sequence) return;
				catalog = status.models.map((item) => ({ id: item.slug, label: item.name }));
				issue =
					status.warning ?? (status.active ? '' : 'Connect a ChatGPT account in AI Providers.');
			}
		} catch (error) {
			if (request === sequence) issue = String(error);
		} finally {
			if (request === sequence) pending = false;
		}
	}

	$effect(() => {
		const id = provider;
		const localPort = local && port?.kind === 'int' ? port.value : undefined;
		if (id === 'chatgpt' || localPort !== undefined) untrack(() => void refresh(id, localPort));
		return () => {
			sequence++;
			catalog = [];
			pending = false;
			issue = '';
		};
	});

	function chooseProvider(id: string) {
		const nextModel = param(child(child(ai, id), 'model'))?.value;
		if (providerNode && nextModel?.kind === 'str')
			void job.changeAiPreference(
				providerNode,
				{ kind: 'enum', value: id },
				{
					provider: id,
					model: nextModel.value.trim()
				}
			);
	}

	function chooseModel(id: string) {
		const value = id.trim();
		if (modelNode && value !== model)
			void job.changeAiPreference(modelNode, { kind: 'str', value }, { provider, model: value });
	}
</script>

<fieldset {disabled} class:with-effort={!!(effortNode || skipNode)} aria-label="AI settings">
	<label>
		Provider
		<select value={provider} onchange={(event) => chooseProvider(event.currentTarget.value)}>
			{#each providers as option (option.variant_id)}
				{#if option.value.kind === 'enum'}
					<option value={option.value.value}>{option.label}</option>
				{/if}
			{/each}
		</select>
	</label>
	<label>
		Model
		{#if local || chatgpt}
			<select
				value={model}
				title={model}
				disabled={pending || !catalog.length}
				onchange={(event) => chooseModel(event.currentTarget.value)}>
				{#if !selected}<option value={model} disabled>{model || 'Choose a model'}</option>{/if}
				{#each catalog as entry (entry.id)}
					<option value={entry.id} title={entry.id}>{entry.label}</option>
				{/each}
			</select>
		{:else}
			<input
				type="text"
				value={model}
				placeholder="Model ID"
				spellcheck="false"
				onchange={(event) => chooseModel(event.currentTarget.value)}
				onkeydown={(event) => {
					if (event.key === 'Enter') event.currentTarget.blur();
				}} />
		{/if}
	</label>
	{#if effortNode && effort?.kind === 'enum'}
		<label>
			Effort
			<select
				value={effort.value}
				onchange={(event) => {
					void job.changeAiPreference(
						effortNode,
						{ kind: 'enum', value: event.currentTarget.value },
						{ provider, model }
					);
				}}>
				{#each efforts as option (option.variant_id)}
					{#if option.value.kind === 'enum'}
						<option value={option.value.value}>{option.label}</option>
					{/if}
				{/each}
			</select>
		</label>
	{:else if skipNode && skip?.kind === 'bool'}
		<label>
			Effort
			<select
				value={skip.value ? 'skip' : 'default'}
				disabled={!model || selected?.canSkipReasoning === false}
				title={selected?.canSkipReasoning === false
					? 'This model does not support skipping reasoning.'
					: undefined}
				onchange={(event) => {
					void job.changeAiPreference(
						skipNode,
						{ kind: 'bool', value: event.currentTarget.value === 'skip' },
						{ provider, model }
					);
				}}>
				<option value="default">Model default</option>
				<option value="skip">Skip reasoning</option>
			</select>
		</label>
	{/if}
	{#if local || chatgpt}
		<div class="catalog">
			{#if issue || pending}<small role="status">{pending ? 'Loading models…' : issue}</small>{/if}
			<button
				type="button"
				disabled={pending}
				onclick={() =>
					void refresh(provider, local && port?.kind === 'int' ? port.value : undefined)}
				>Refresh models</button>
		</div>
	{/if}
</fieldset>

<style>
	fieldset {
		display: grid;
		grid-template-columns: minmax(7rem, 1fr) minmax(0, 2fr);
		gap: 0.4rem 0.6rem;
		border: 0;
		padding: 0;
		margin: 0;
		min-inline-size: 0;
	}
	fieldset.with-effort {
		grid-template-columns: minmax(7rem, 1fr) minmax(0, 2fr) minmax(7rem, 1fr);
	}
	label {
		display: grid;
		gap: 0.2rem;
		font-size: 0.82rem;
		min-inline-size: 0;
	}
	select,
	input {
		min-inline-size: 0;
		padding: 0.35rem;
		color: inherit;
		font: inherit;
		text-overflow: ellipsis;
	}
	.catalog {
		grid-column: 1 / -1;
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
	}
	button {
		margin-inline-start: auto;
		padding: 0.25rem 0.45rem;
		font-size: 0.75rem;
	}
	@media (max-width: 460px) {
		fieldset,
		fieldset.with-effort {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
