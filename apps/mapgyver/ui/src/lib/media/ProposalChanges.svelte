<script lang="ts">
	import type { ProposalReview } from './proposal-review';

	const { review }: { review: ProposalReview } = $props();
	const index = (snapshot: ProposalReview['before']) => ({
		items: new Map(snapshot.items.map((row) => [row.handle, row.label])),
		fields: new Map(snapshot.fields.map((field) => [JSON.stringify(field.at), field]))
	});
	const before = $derived(index(review.before));
	const after = $derived(index(review.after));
	const format = (entry: ProposalReview['before']['fields'][number]) =>
		JSON.stringify(entry.value.value ?? entry.value);
</script>

<ul aria-label="Proposed changes">
	{#each review.changes as change}
		{@const handle = change.at?.handle ?? change.handle ?? ''}
		{@const at = JSON.stringify(change.at)}
		{@const original = before.fields.get(at)}
		{@const updated = after.fields.get(at)}
		<li>
			<strong>{change.kind}</strong>
			{after.items.get(handle) ?? before.items.get(handle) ?? change.label}
			{updated?.label ?? original?.label ?? ''}
			{#if original && updated}<code>{format(original)} → {format(updated)}</code>{/if}
		</li>
	{/each}
</ul>

<style>
	ul {
		max-height: 45vh;
		overflow: auto;
		overflow-wrap: anywhere;
		padding-inline-start: 1.5rem;
	}
	code {
		display: block;
	}
</style>
