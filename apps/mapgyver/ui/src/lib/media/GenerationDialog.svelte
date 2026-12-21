<script lang="ts">
	import { ConfirmationDialog } from 'golden_ui';
	import { generation } from './generation.svelte';
	const job = $derived(generation.current);
	const providers: Record<string, string> = {
		lm_studio: 'LM Studio · Local',
		chatgpt: 'ChatGPT',
		anthropic: 'Claude API',
		openai: 'OpenAI API'
	};
	$effect(() => {
		if (job && !job.current()) job.close();
	});
	const actions = $derived.by(() => {
		if (!job) return [];
		const active = job;
		const buttons = [];
		if (job.phase === 'ready')
			buttons.push({
				id: 'generate',
				label: 'Generate',
				tone: 'primary' as const,
				action: () => active.generate()
			});
		if (job.phase === 'review' && job.result) {
			if (!job.result.issues.length)
				buttons.push({
					id: 'apply',
					label: 'Apply changes',
					tone: 'primary' as const,
					action: () => active.apply()
				});
			if (job.canRepair) {
				buttons.push({ id: 'repair', label: 'Request repair', action: () => active.generate() });
			}
		}
		buttons.push({
			id: 'close',
			label: job.phase === 'failed' ? 'Close' : 'Cancel',
			disabled: job.phase === 'applying',
			action: () => active.close()
		});
		return buttons;
	});
	function blocks(count: number) {
		return count === 1 ? '1 block' : count + ' blocks';
	}
	function describe(input: Record<string, unknown>) {
		return Object.entries(input)
			.filter(([key, value]) => key !== 'cues' && value !== '')
			.map(([key, value]) => key.replaceAll('_', ' ') + '  ' + String(value))
			.join('  ·  ');
	}
</script>

{#if job}
	<ConfirmationDialog
		open
		title={'Generate · ' + job.title}
		titleId="media-generation-title"
		{actions}
		errorMessage={job.error || null}>
		{#if job.source}
			{@const source = job.source}
			<div class="provider">
				<strong>{providers[source.provider] ?? source.provider}</strong><span>{source.model}</span>
			</div>
			{#if job.phase === 'ready'}
				<p>
					Send these directions to the selected model. No images will be shared. Review the result
					before applying changes.
				</p>
				<div class="inputs">
					<div>{describe(source.input)}</div>
					{#if Array.isArray(source.input.cues)}
						{#each source.input.cues as cue}
							{@const { at, ...fields } = cue}
							<div class="cue">
								<strong>{Number(at).toFixed(2)} s</strong><span>{describe(fields)}</span>
							</div>
						{/each}
					{/if}
				</div>
			{:else if job.phase === 'generating'}
				<p role="status">
					Generating a proposal… Your scene will stay unchanged until you apply it.
				</p>
			{:else if job.phase === 'review' && job.result}
				{@const result = job.result}
				<p>{result.summary}</p>
				<div class="inputs">
					{#each result.layers ?? [] as layer, i}
						<div class="cue">
							<strong>{layer.label}</strong><span
								>{blocks(result.clips?.filter((c) => c.layer === i).length ?? 0)}</span>
						</div>
					{/each}
					{#each [...result.issues, ...result.warnings] as warning}<div class="issue">
							{warning}
						</div>{/each}
				</div>
				{#if !result.issues.length}
					<p>
						{result.layers
							? 'Replace the supplied settings and all clip layers. The original cues stay in place.'
							: 'Update the supplied media settings.'} Undo restores the previous version.
					</p>
				{/if}
				{#if actions.some((a) => a.id === 'repair')}<p>
						A repair sends the proposal and directions back to the same model.
					</p>{/if}
			{:else if job.phase === 'applying'}<p role="status">Applying changes…</p>
			{/if}
			{#if job.tokens.input || job.tokens.output}<small
					>{job.tokens.input} input tokens · {job.tokens.output} output tokens</small
				>{/if}
		{:else if job.phase === 'loading'}<p role="status">Reading media inputs…</p>{/if}
	</ConfirmationDialog>
{/if}

<style>
	.provider,
	.cue {
		display: flex;
		gap: 0.8rem;
		align-items: baseline;
		justify-content: space-between;
	}
	.provider {
		font-size: 0.84rem;
		color: var(--gc-color-text);
		overflow-wrap: anywhere;
	}
	strong {
		flex-shrink: 0;
		max-inline-size: 55%;
		overflow-wrap: anywhere;
	}
	.inputs {
		max-block-size: 32vh;
		overflow: auto;
		background: rgb(0 0 0 / 18%);
		border-radius: 0.35rem;
		overflow-wrap: anywhere;
		font-size: 0.81rem;
		line-height: 1.55;
	}
	.inputs:empty {
		display: none;
	}
	.inputs > div {
		padding: 0.45rem 0.65rem;
	}
	.inputs > div + div {
		border-top: 1px solid rgb(255 255 255 / 9%);
	}
	.issue {
		color: #ffcb88;
	}
	small {
		opacity: 0.7;
	}
</style>
