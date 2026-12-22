<script lang="ts">
	import { ConfirmationDialog } from 'golden_ui';
	import { outgoingCaption } from './references';
	import ReferenceBoard from './ReferenceBoard.svelte';
	import { displayRow, focusTree } from './focus';
	import { generation, ratios, type Ratio } from './generation.svelte';
	const job = $derived(generation.current);
	let expanded = $state(false);
	let elapsed = $state(0);
	const busy = $derived(job && ['generating', 'validating', 'rendering'].includes(job.phase));
	$effect(() => {
		if (!busy || !job) return;
		const start = job.started;
		const update = () => {
			elapsed = Math.max(0, Math.floor((performance.now() - start) / 1000));
		};
		update();
		const timer = setInterval(update, 500);
		return () => clearInterval(timer);
	});
	function duration(seconds: number) {
		return Math.floor(seconds / 60) + ':' + String(Math.floor(seconds % 60)).padStart(2, '0');
	}
	const providers: Record<string, string> = {
		lm_studio: 'LM Studio · Local',
		chatgpt: 'ChatGPT',
		anthropic: 'Claude API',
		openai: 'OpenAI API'
	};
	$effect(() => {
		if (job && !job.current()) job.close();
		if (!job?.sheet) expanded = false;
	});
	const actions = $derived.by(() => {
		if (!job) return [];
		if (expanded)
			return [
				{
					id: 'back',
					label: 'Back to review',
					action: () => {
						expanded = false;
					}
				}
			];
		const active = job;
		const buttons = [];
		if (job.referencePage === 'edit')
			return [
				{
					id: 'done',
					label: 'Done',
					tone: 'primary' as const,
					disabled: !job.validReferences,
					action: () => {
						active.referencePage = undefined;
					}
				},
				{ id: 'cancel', label: 'Cancel generation', action: () => active.close() }
			];
		if (job.referencePage === 'share')
			return [
				{
					id: 'send',
					label:
						'Send with ' +
						job.references.length +
						(job.references.length === 1 ? ' image' : ' images'),
					tone: 'primary' as const,
					disabled: !job.validReferences,
					action: () => active.request()
				},
				{
					id: 'edit',
					label: 'Edit references',
					action: () => {
						active.referencePage = 'edit';
					}
				},
				{
					id: 'back',
					label: 'Back',
					action: () => {
						active.referencePage = undefined;
					}
				}
			];
		if (job.phase === 'ready' && job.dirty)
			buttons.push({
				id: 'save',
				label: 'Save settings',
				tone: 'primary' as const,
				disabled: !job.validSize,
				action: () => active.saveSettings()
			});
		else if (job.phase === 'ready')
			buttons.push({
				id: 'generate',
				label: job.references.length ? 'Review & send' : 'Generate',
				disabled: !job.source?.model,
				tone: 'primary' as const,
				action: () => active.request()
			});
		if (job.phase === 'ready' && !job.dirty && job.source?.model && job.source.focusService)
			buttons.push({ id: 'focus', label: 'Revise scene', action: () => active.focus() });
		if (job.phase === 'focus') {
			buttons.push({
				id: 'suggest',
				label: job.references.length ? 'Review & send' : 'Suggest changes',
				tone: 'primary' as const,
				disabled: !job.canEdit,
				action: () => active.request()
			});
			buttons.push({
				id: 'back',
				label: 'Back',
				action: () => {
					active.error = '';
					active.phase = 'ready';
				}
			});
		}
		if (job.phase === 'focused') {
			buttons.push({
				id: 'apply',
				label: 'Apply changes',
				tone: 'primary' as const,
				action: () => active.applySelection()
			});
			buttons.push({
				id: 'back',
				label: 'Revise request',
				action: () => {
					active.diff = undefined;
					active.phase = 'focus';
				}
			});
		}
		if (job.phase === 'review' && job.result) {
			if (!job.result.issues.length)
				buttons.push({
					id: 'apply',
					label: 'Apply changes',
					tone: 'primary' as const,
					action: () => active.apply()
				});
			if (job.canReview) {
				buttons.push({ id: 'visual', label: 'Review frames', action: () => active.generate(true) });
			}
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
		{#if expanded && job.sheet}
			<img class="expanded" alt="Enlarged draft frames in timeline order" src={job.sheet} />
		{:else if job.source}
			{@const source = job.source}
			<div class="provider">
				<strong>{providers[source.provider] ?? source.provider}</strong><span
					>{source.model || 'Local frame edits only · Choose a model in Preferences for AI'}</span>
			</div>
			{#if job.referencePage === 'edit'}
				<ReferenceBoard
					bind:entries={job.references}
					bind:busy={job.reading}
					width={job.width || 16}
					height={job.height || 9}
					duration={job.duration}
					{job} />
			{:else if job.referencePage === 'share'}
				<div class="brief references">
					<strong>Review images for {source.model}</strong>
					<small
						>Send these JPEGs and captions once with {job.phase === 'focus'
							? job.scope.wholeScene
								? 'your request and scene values'
								: 'your request and selected values'
							: 'your scene directions'}. Automatic corrections use text only.</small>
					{#if job.phase === 'focus'}<p>
							{job.prompt} · {job.scope.wholeScene
								? 'Whole scene'
								: job.scope.targets.map(displayRow).join(', ')}
						</p>{/if}
					{#each job.references as item, i}
						<figure>
							<figcaption>
								<strong>#{i + 1}{item.at != null ? ' · ' + item.at + ' s' : ''}</strong>
								{outgoingCaption(item)}
							</figcaption>
							<img alt={'Outgoing reference ' + (i + 1)} src={item.jpeg} />
						</figure>
					{/each}
				</div>
			{:else if job.phase === 'ready'}
				<div class="brief">
					{#if source.input.frameSize}
						<div class="format">
							<label
								>Frame Ratio
								<select
									value={job.ratio}
									onchange={(e) => job.setRatio(e.currentTarget.value as Ratio)}>
									{#each [...Object.keys(ratios), 'Custom'] as ratio}<option>{ratio}</option>{/each}
								</select>
							</label>
							{#if job.ratio === 'Custom'}
								<label
									>Width <input type="number" min="1" max="16384" bind:value={job.width} /></label>
								<label
									>Height <input
										type="number"
										min="1"
										max="16384"
										bind:value={job.height} /></label>
							{/if}
							{#if job.validSize}<strong>{job.width} × {job.height} px</strong>{:else}<span
									class="issue">Use whole pixels from 1 to 16384.</span
								>{/if}
							{#if typeof source.input.duration === 'number'}<span
									>{source.input.duration} s · {source.input.fps} fps</span
								>{/if}
						</div>
					{/if}
					{#if job.scene}
						{@const scene = job.scene}
						<div class="scene-context">
							<label
								><input type="checkbox" bind:checked={job.shareScene} /> Use current scene</label>
							<small
								>Share visible object settings and IDs for generation and corrections. Only names
								are shared for disabled and removed objects. Applying replaces the scene and
								timeline.</small>
							<details open={job.shareScene}>
								<summary
									>{scene.rows.length} visible · {scene.added.length} added · {scene.disabled
										.length} disabled · {scene.removed.length} removed</summary>
								{#each [['Added', scene.added], ['Disabled', scene.disabled], ['Removed', scene.removed], ['Visible', scene.rows.map((r) => r.name)]] as [label, names]}
									{#if Array.isArray(names) && names.length}
										<div><strong>{label}</strong> {names.map((n) => '@' + n).join('  ')}</div>
									{/if}
								{/each}
							</details>
						</div>
					{/if}
					{#each source.textFields as field}
						<label
							>{field.label}
							<textarea rows="2" bind:value={job.fields[field.key]}></textarea>
						</label>
					{/each}
					<div class="inputs">
						<div>
							{describe(
								Object.fromEntries(
									Object.entries(source.input).filter(
										([key]) =>
											!source.textFields.some((f) => f.key === key) &&
											!(source.input.frameSize && ['frameSize', 'duration', 'fps'].includes(key))
									)
								)
							)}
						</div>
						{#if Array.isArray(source.input.cues)}
							{#each source.input.cues as cue}
								{@const { at, ...fields } = cue}
								<div class="cue">
									<strong>{Number(at).toFixed(2)} s</strong><span>{describe(fields)}</span>
								</div>
							{/each}
						{/if}
					</div>
				</div>
				<div class="corrections">
					<label
						>Auto-correct
						<select bind:value={job.autoRepairs}>
							<option value={0}>Off</option>
							{#each [1, 2, 3, 4, 5] as n}<option value={n}
									>Up to {n} {n === 1 ? 'pass' : 'passes'}</option
								>{/each}
						</select>
					</label>
					<small
						>{job.autoRepairs
							? 'Send the proposal and diagnostics for text-only corrections within the media review limit.'
							: 'Check locally and let me request corrections.'}</small>
				</div>
				<small
					>{job.dirty
						? 'Save these settings to the media before generating. You can undo this edit.'
						: job.references.length
							? 'Review the attached images and captions before sending.'
							: 'Generate sends these directions without images. Review the draft before applying changes.'}</small>
			{:else if job.phase === 'focus'}
				{@const scope = job.scope}
				{@const tree = focusTree(job.rows, job.filter, job.collapsedFolders)}
				{@const picked = new Set([...job.picked, ...scope.references])}
				<div class="brief selection">
					<label
						>Requested changes
						<textarea
							rows="3"
							bind:value={job.prompt}
							placeholder="Describe what should change in the scene."></textarea>
					</label>
					<small
						>Clear the selection to revise the whole scene. Select targets or use @name,
						@group:name, or @track:name.property to narrow the edit.</small>
					<div class="filter">
						<input
							type="search"
							aria-label="Filter targets"
							placeholder="Filter objects and tracks"
							bind:value={job.filter} />
						<strong>{scope.wholeScene ? 'Whole scene' : scope.targets.length + ' selected'}</strong>
						{#if job.picked.length}
							<button
								type="button"
								class="clear-targets"
								onclick={() => job?.setPicked(job.picked, false)}>Clear selection</button>
						{/if}
					</div>
					<div class="targets">
						{#each tree as entry (entry.id)}
							{@const selected = entry.members.filter((id) => picked.has(id)).length}
							<div class="target-row" style:padding-inline-start={0.6 + entry.depth * 1.2 + 'rem'}>
								{#if entry.expanded !== undefined}
									<button
										class="folder-toggle"
										type="button"
										aria-expanded={entry.expanded}
										aria-label={(entry.expanded ? 'Collapse ' : 'Expand ') + entry.label}
										disabled={!!job.filter.trim()}
										onclick={() => job?.toggleFolder(entry.id)}
										>{entry.expanded ? '▾' : '▸'}</button>
								{/if}
								<label>
									<input
										type="checkbox"
										checked={selected === entry.members.length}
										indeterminate={selected > 0 && selected < entry.members.length}
										disabled={entry.members.every((id) => scope.references.has(id))}
										onchange={(e) => job?.setPicked(entry.members, e.currentTarget.checked)} />
									<span class:folder={entry.expanded !== undefined}>{entry.label}</span>
								</label>
							</div>
						{/each}
					</div>
					{#each scope.errors as error}<span class="issue">{error}</span>{/each}
					{#if scope.targets.length}
						<details open={!scope.wholeScene}>
							<summary>Values shared with {source.model}</summary>
							<div class="inputs">
								{#each scope.targets as target}
									<div>
										<strong>{displayRow(target)}</strong><br />{Object.entries(target.values)
											.map(([field, v]) => field + ' ' + JSON.stringify(Object.values(v)[0]))
											.join(' · ')}
									</div>
								{/each}
							</div>
						</details>
					{/if}
				</div>
				<small
					>{job.references.length
						? 'Review the images before sending.'
						: scope.wholeScene
							? 'The model receives the scene object values. Add motion tracks to edit their keys.'
							: 'The model receives the values for the selected targets.'}</small>
			{:else if job.phase === 'focused' && job.diff}
				<div class="brief selection">
					<strong>Review changes</strong>
					<div class="inputs">
						{#each job.diff.changes as change}
							{@const target = job.rows.find((row) => row.id === job.diff?.scope[change.slot])!}
							<div>
								<strong>{displayRow(target)} · {change.field}</strong>
								<div class="difference">
									{JSON.stringify(Object.values(change.before)[0])} → {JSON.stringify(
										Object.values(change.value)[0]
									)}
								</div>
							</div>
						{/each}
					</div>
					<small>Only these values change. Undo restores them together.</small>
				</div>
			{:else if busy}
				{@const progress = job.progress}
				<div class="busy">
					<div class="provider">
						<strong role="status"
							>{job.phase === 'generating'
								? job.task
								: job.phase === 'validating'
									? 'Checking proposal'
									: 'Rendering locally'}</strong>
						<span>{duration(elapsed)} elapsed</span>
					</div>
					{#if job.phase === 'rendering' && progress}
						<progress aria-label="Draft frames rendered" max={progress.total} value={progress.done}
						></progress>
						<img src={progress.image} alt={'Draft frame ' + progress.frame} />
						<small
							>{progress.done} of {progress.total} frames rendered · Frame {progress.frame}</small>
					{:else}
						<progress aria-label="Generation in progress"></progress>
						{#if job.phase === 'generating' && job.estimate >= 1}
							<small
								>{elapsed < job.estimate
									? 'About ' +
										duration(Math.ceil(job.estimate - elapsed)) +
										' remaining based on recent requests'
									: 'Taking longer than recent requests'}</small>
						{/if}
						{#if job.sheet}
							<img alt="Previous draft" src={job.sheet} />
							<small>Previous draft · Waiting for revision</small>
						{:else if job.task === 'Editing selection'}
							<small>Waiting for the selected changes. Review each value before applying.</small>
						{:else}
							<small
								>Frames appear after validation. Your scene stays unchanged until you apply the
								proposal.</small>
						{/if}
					{/if}
				</div>
			{:else if job.phase === 'review' && job.result}
				{@const result = job.result}
				<div class="review" class:withFrames={!!job.sheet}>
					{#if job.sheet}
						<button
							class="sheet"
							type="button"
							aria-label="Enlarge frames"
							onclick={() => {
								expanded = true;
							}}>
							<img alt="Draft frames in timeline order" src={job.sheet} />
							<span>Enlarge frames</span>
						</button>
					{/if}
					<div class="details">
						<strong>{result.summary}</strong>
						{#if job.correction}<small>{job.correction}</small>{/if}
						{#if job.sheet}
							{#if job.reviewed}<small>{job.reviewed}</small>{/if}
							{#if result.allowImageReview === false}
								<small
									>Image sharing is off for this media. You can inspect these frames locally.</small>
							{:else if job.canReview}<small
									>Review frames sends this image, the proposal and directions to {source.model} for feedback
									and corrections.</small
								>{/if}
						{/if}
						{#if job.canReview && job.remaining > 1}
							<label class="repeat">
								<input type="checkbox" bind:checked={job.reviewRevisions} />
								Allow Review frames to also send up to {job.remaining - 1} revised {job.remaining ===
								2
									? 'sheet'
									: 'sheets'} from this draft to {source.model} automatically.
							</label>
						{/if}
						<div class="inputs">
							{#each [...result.issues, ...result.warnings] as warning}<div class="issue">
									{warning}
								</div>{/each}
							{#each result.layers ?? [] as layer, i}
								<div class="cue">
									<strong>{layer.label}</strong><span
										>{blocks(result.clips?.filter((c) => c.layer === i).length ?? 0)}</span>
								</div>
							{/each}
						</div>
						{#if !result.issues.length}
							<p>
								{result.layers
									? 'Replace the supplied settings and all clip layers. The original cues stay in place.'
									: 'Update the supplied media settings.'} Undo restores the previous version.
							</p>
						{/if}
						{#if actions.some((a) => a.id === 'repair')}<p>
								Request repair sends the proposal, diagnostics and directions without images.
							</p>{/if}
					</div>
				</div>
			{:else if job.phase === 'applying'}<p role="status">Applying changes…</p>
			{/if}
			{#if source.referenceImages && !job.referencePage && (job.phase === 'ready' || job.phase === 'focus')}
				<div class="attachments">
					<button
						type="button"
						disabled={job.phase === 'ready' && job.dirty}
						onclick={() => {
							if (job) {
								job.error = '';
								job.referencePage = 'edit';
							}
						}}
						>{job.references.length
							? 'References (' + job.references.length + ')'
							: 'Add references'}</button>
					{#each job.references as item}<img alt="" src={item.jpeg} />{/each}
					{#if job.references.length}<button
							type="button"
							onclick={() => {
								if (job) job.references = [];
							}}>Remove all</button
						>{:else}<span
							>{source.frameGuides
								? 'Freeze a frame, sketch or import pictures'
								: 'Pictures or sketches · optional'}</span
						>{/if}
				</div>
			{/if}
			{#if job.tokens.input || job.tokens.output}<small
					>{job.tokens.input} input tokens · {job.tokens.output} output tokens</small
				>{/if}
		{:else if job.phase === 'loading'}<p role="status">Reading media inputs…</p>{/if}
	</ConfirmationDialog>
{/if}

<style>
	:global(.gc-confirmation-dialog:has(.board)),
	:global(.gc-confirmation-dialog):has(.references) {
		inline-size: min(54rem, calc(100vw - 2.5rem));
	}
	.references figure {
		margin: 0;
		display: grid;
		gap: 0.45rem;
		background: #0002;
		border-radius: 0.4rem;
		padding: 0.65rem;
	}
	.references figcaption,
	.references p {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.references img {
		max-width: 100%;
		max-height: 42vh;
		justify-self: center;
		cursor: zoom-in;
	}
	.references img:active {
		max-height: none;
		cursor: zoom-out;
	}
	.attachments {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex-wrap: wrap;
		font-size: 0.81rem;
	}
	.attachments span {
		opacity: 0.72;
	}
	.attachments img {
		width: 2.5rem;
		height: 1.75rem;
		object-fit: contain;
		border-radius: 0.2rem;
	}
	.attachments button {
		color: inherit;
		font: inherit;
		border: 1px solid #ffffff30;
		background: #ffffff08;
		border-radius: 0.35rem;
		padding: 0.38rem 0.55rem;
		cursor: pointer;
	}
	.attachments button:disabled {
		opacity: 0.45;
		cursor: default;
	}
	.attachments button:hover:enabled {
		background: #ffffff18;
	}

	.selection {
		grid-template-rows: auto;
	}
	.selection .filter,
	.selection .target-row,
	.selection .target-row label {
		display: flex;
		align-items: center;
		gap: 0.65rem;
	}
	.selection .filter input {
		flex: 1;
	}
	.selection .targets {
		overflow: auto;
		max-height: 22vh;
		min-height: 5rem;
		background: rgb(0 0 0 / 15%);
		border-radius: 0.4rem;
	}
	.selection .target-row {
		padding: 0.4rem 0.6rem;
	}
	.selection .target-row label {
		flex: 1;
		cursor: pointer;
		overflow-wrap: anywhere;
	}
	.selection .target-row:has(:checked) {
		background: rgb(94 147 211 / 25%);
	}
	.selection .folder-toggle,
	.selection .clear-targets {
		padding: 0;
		border: 0;
		background: transparent;
		color: inherit;
		cursor: pointer;
	}
	.selection .clear-targets {
		text-decoration: underline;
	}
	.selection .target-row .folder {
		font-weight: 600;
	}
	.selection .targets input {
		inline-size: auto;
		accent-color: var(--gc-color-selection);
	}
	.selection summary {
		cursor: pointer;
		margin-bottom: 0.4rem;
	}
	.selection .inputs {
		max-block-size: 20vh;
	}
	.difference {
		font-variant-numeric: tabular-nums;
	}
	.corrections,
	.corrections label,
	.repeat {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		font-size: 0.83rem;
	}
	.corrections label {
		white-space: nowrap;
	}
	.corrections select {
		font: inherit;
		color-scheme: dark;
		border-radius: 0.32rem;
		padding: 0.35rem;
	}
	.repeat {
		align-items: start;
		line-height: 1.35;
	}
	:global(.gc-confirmation-dialog):has(.brief) {
		inline-size: min(42rem, calc(100vw - 2.5rem));
	}
	.scene-context {
		display: grid;
		gap: 0.3rem;
		padding: 0.65rem;
		background: #ffffff08;
		border: 1px solid #ffffff20;
		border-radius: 0.4rem;
	}
	.scene-context label {
		display: flex;
		flex-direction: row;
		align-items: center;
		gap: 0.45rem;
		font-weight: 600;
	}
	.scene-context input {
		flex: 0 0 1rem;
		inline-size: 1rem;
		block-size: 1rem;
		accent-color: var(--gc-color-selection);
	}
	.scene-context details {
		max-block-size: 14vh;
		overflow: auto;
	}
	.scene-context summary {
		cursor: pointer;
	}
	.scene-context details div {
		overflow-wrap: anywhere;
		padding-top: 0.28rem;
		line-height: 1.4;
	}
	.scene-context strong {
		margin-right: 0.4rem;
	}
	.brief {
		display: grid;
		gap: 0.75rem;
		max-block-size: 58vh;
		overflow: auto;
		padding: 0.2rem;
		font-size: 0.84rem;
	}
	.format {
		display: flex;
		align-items: end;
		flex-wrap: wrap;
		gap: 0.65rem;
	}
	.format strong,
	.format span {
		padding-block: 0.4rem;
	}
	.format span:last-child {
		margin-inline-start: auto;
	}
	.brief > label,
	.format label {
		display: grid;
		gap: 0.3rem;
		font-weight: 500;
	}
	.brief :is(input:not([type='checkbox']), textarea, select) {
		color: inherit;
		font: inherit;
		font-weight: 400;
		background: rgb(0 0 0 / 22%);
		border: 1px solid rgb(255 255 255 / 16%);
		border-radius: 0.32rem;
		padding: 0.4rem 0.5rem;
	}
	.brief textarea {
		resize: vertical;
		line-height: 1.35;
	}
	.format input {
		inline-size: 5.6rem;
	}
	.brief select {
		color-scheme: dark;
		min-inline-size: 7rem;
	}
	.busy {
		display: grid;
		gap: 0.65rem;
		min-inline-size: 0;
	}
	.busy progress {
		inline-size: 100%;
		block-size: 0.5rem;
		accent-color: var(--gc-color-accent);
	}
	.busy img {
		max-inline-size: 100%;
		max-block-size: 33vh;
		justify-self: center;
		object-fit: contain;
		border-radius: 0.35rem;
	}
	.busy span {
		font-variant-numeric: tabular-nums;
	}

	:global(.gc-confirmation-dialog):has(.withFrames) {
		inline-size: min(54rem, calc(100vw - 2.5rem));
	}
	:global(.gc-confirmation-dialog):has(.expanded) {
		inline-size: fit-content;
	}
	.expanded {
		max-inline-size: calc(100vw - 6rem);
		max-block-size: calc(100vh - 15rem);
		object-fit: contain;
		justify-self: center;
	}
	.review,
	.details {
		display: grid;
		align-items: start;
		gap: 0.65rem;
		min-inline-size: 0;
	}
	.details strong {
		max-inline-size: none;
		font-size: 0.95rem;
	}
	.details p {
		margin: 0;
		font-size: 0.84rem;
		line-height: 1.45;
		opacity: 0.84;
	}
	.sheet {
		display: grid;
		gap: 0.35rem;
		padding: 0;
		background: transparent;
		color: inherit;
		border: 0;
		cursor: zoom-in;
		justify-items: center;
		min-inline-size: 0;
		font-size: 0.76rem;
	}
	.sheet span {
		opacity: 0.7;
	}
	.sheet img {
		max-inline-size: 100%;
		max-block-size: 45vh;
		object-fit: contain;
		border-radius: 0.35rem;
	}
	@media (min-width: 46rem) {
		.withFrames {
			grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
			gap: 1.2rem;
		}
	}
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
