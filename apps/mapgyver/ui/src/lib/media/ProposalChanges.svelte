<script lang="ts">
	import type { ProposalReview, ReviewValue, TimeRange } from './proposal-review';

	const { review }: { review: ProposalReview } = $props();
	const number = new Intl.NumberFormat(undefined, { maximumFractionDigits: 3 });
	const labels: Record<string, string> = {
		added: 'Added',
		removed: 'Removed',
		renamed: 'Renamed',
		moved: 'Moved',
		enabled: 'Enabled',
		disabled: 'Disabled',
		edited: 'Edited'
	};
	const kinds: Record<string, string> = {
		settings: 'Media settings',
		row: 'Item',
		folder: 'Folder',
		track: 'Track',
		clip: 'Clip',
		layer: 'Layer',
		cue: 'Cue'
	};

	const format = (entry: ReviewValue) =>
		entry.reference ?? JSON.stringify(entry.value.value ?? entry.value);
	const range = (time: TimeRange) => {
		const start = Number(time.startNs) / 1e9;
		return number.format(start) + '–' + number.format(start + Number(time.lengthNs) / 1e9) + ' s';
	};
	const changeCount = (kind: 'items' | 'tracks') => {
		const before = number.format(review.diff.before[kind]);
		const after = number.format(review.diff.after[kind]);
		return before === after ? after : before + ' → ' + after;
	};
	const diagnostics = $derived.by(() => {
		const groups = new Map<string, typeof review.diff.diagnostics>();
		for (const issue of review.diff.diagnostics) {
			const group = groups.get(issue.subject) ?? [];
			group.push(issue);
			groups.set(issue.subject, group);
		}
		return groups;
	});
</script>

<section class="proposal">
	<div class="totals">
		<span
			><strong>{review.diff.items.length}</strong> affected {review.diff.items.length === 1
				? 'item'
				: 'items'}</span>
		<span>Authored items <strong>{changeCount('items')}</strong></span>
		<span>Tracks <strong>{changeCount('tracks')}</strong></span>
	</div>
	{#if review.diff.items.length}
		<ul aria-label="Proposed changes">
			{#each review.diff.items as item (item.handle)}
				{@const focus = item.after ?? item.before}
				{#if focus}
					<li class:removed={item.changes.includes('removed')}>
						<div class="item-heading">
							<div class="item-name">
								<span class="kind">{kinds[focus.kind] ?? focus.kind}</span>
								<strong
									>{item.changes.includes('renamed')
										? item.before?.label + ' → ' + item.after?.label
										: focus.label}</strong>
							</div>
							<div class="changes">
								{#each item.changes as change}<span class="change">{labels[change] ?? change}</span
									>{/each}
							</div>
						</div>
						{#if focus.path.length > 1}
							<p class="path">{focus.path.slice(0, -1).join(' / ')}</p>
						{/if}
						{#if item.changes.includes('moved') && item.before && item.after}
							<p class="motion">
								{item.before.path.join(' / ')} (position {item.before.position}) →
								{item.after.path.join(' / ')} (position {item.after.position})
							</p>
						{/if}
						{#if focus.track}
							<p class="motion">
								{[
									focus.track.property,
									focus.track.target,
									focus.track.time && range(focus.track.time)
								]
									.filter(Boolean)
									.join(' · ')}
							</p>
						{/if}
						{#if item.fields.length}
							<dl class="field-list">
								{#each item.fields as field}
									<div>
										<dt>
											{field.label}
											{#if field.path.length > 1}<small>{field.path.slice(0, -1).join(' / ')}</small
												>{/if}
										</dt>
										<dd>
											<code>{format(field.before)}</code><span aria-label="becomes">→</span><code
												>{format(field.after)}</code>
										</dd>
									</div>
								{/each}
							</dl>
						{/if}
						{#each diagnostics.get(item.handle) ?? [] as issue}
							<div class="diagnostic">
								<strong>{issue.actual}</strong>
								{#if issue.time}<span>{range(issue.time)}</span>{/if}
								<p>Expected {issue.expected.toLowerCase()}</p>
								{#if issue.remedy}<p>{issue.remedy}</p>{/if}
								<small class="severity">{issue.severity}</small><small
									>{issue.source} · {issue.code}</small>
							</div>
						{/each}
					</li>
				{/if}
			{/each}
		</ul>
	{:else}
		<p>No authored changes.</p>
	{/if}
	<details>
		<summary>Source and resource estimates</summary>
		<dl class="metadata">
			<div>
				<dt>Source</dt>
				<dd>{review.provenance.source} · {review.provenance.version}</dd>
			</div>
			<div>
				<dt>Package digest</dt>
				<dd><code>{review.provenance.digest}</code></dd>
			</div>
			{#if review.provenance.tool}<div>
					<dt>Package tool</dt>
					<dd>{review.provenance.view} / {review.provenance.tool}</dd>
				</div>{/if}
			{#if review.provenance.service}
				<div>
					<dt>Generation service</dt>
					<dd>{review.provenance.service}</dd>
				</div>
				<div>
					<dt>Model</dt>
					<dd>{review.provenance.model} · {review.provenance.provider}</dd>
				</div>
			{/if}
			{#each review.provenance.decisions ?? [] as decision}
				<div>
					<dt>Used provider</dt>
					<dd>
						{decision.key.implementation}<br /><small
							>{decision.key.contract} · {decision.path.join(' → ')}</small
						><br /><code>{decision.revision}</code>
					</dd>
				</div>
			{/each}
			<div>
				<dt>Review output</dt>
				<dd>{number.format(review.resources.outputPixels)} pixels</dd>
			</div>
			{#if review.resources.instances !== undefined}
				<div>
					<dt>Sampled geometry</dt>
					<dd>
						{number.format(review.resources.instances)} instances · {number.format(
							review.resources.rowTextureBytes ?? 0
						)} bytes of row data
					</dd>
				</div>
			{/if}
		</dl>
	</details>
</section>

<style>
	.proposal {
		display: grid;
		gap: 0.65rem;
	}
	.totals,
	.item-heading,
	.item-name,
	.changes {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 0.45rem 0.85rem;
	}
	.totals {
		font-size: 0.82rem;
		padding-block-end: 0.35rem;
	}
	ul {
		list-style: none;
		padding: 0;
		margin: 0;
		overflow: auto;
		max-height: 48vh;
		display: grid;
		gap: 0.45rem;
	}
	li {
		display: grid;
		gap: 0.35rem;
		padding: 0.65rem;
		border: 1px solid rgb(from var(--gc-color-text) r g b / 16%);
		border-radius: 0.4rem;
		overflow-wrap: anywhere;
	}
	li.removed {
		border-inline-start: 0.25rem solid #d38b78;
	}
	.item-heading {
		justify-content: space-between;
	}
	.item-name,
	.changes {
		gap: 0.35rem 0.55rem;
	}
	.kind,
	.change,
	small {
		font-size: 0.74rem;
		opacity: 0.82;
	}
	.change {
		padding: 0.12rem 0.35rem;
		background: rgb(from var(--gc-color-text) r g b / 10%);
		border-radius: 0.3rem;
	}
	.path,
	.motion {
		font-size: 0.78rem;
		opacity: 0.84;
	}
	dl,
	dd,
	p {
		margin: 0;
	}
	dl > div {
		display: grid;
		gap: 0.2rem;
		padding-block: 0.25rem;
	}
	dt {
		font-size: 0.76rem;
		font-weight: 600;
	}
	dd {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 0.35rem;
		min-width: 0;
	}
	code {
		font-size: 0.75rem;
		overflow-wrap: anywhere;
	}
	details {
		font-size: 0.8rem;
	}
	summary {
		cursor: pointer;
	}
	.metadata {
		overflow-wrap: anywhere;
		margin-block-start: 0.4rem;
	}
	.metadata dd {
		display: block;
	}
	.diagnostic {
		border-inline-start: 0.2rem solid #d6ac6c;
		padding-inline-start: 0.5rem;
		font-size: 0.78rem;
	}
	.diagnostic > span {
		margin-inline-start: 0.5rem;
	}
	.severity {
		text-transform: capitalize;
		margin-inline-end: 0.5rem;
	}
</style>
