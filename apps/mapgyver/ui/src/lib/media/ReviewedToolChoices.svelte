<script lang="ts">
	import ReviewedToolFields from './ReviewedToolFields.svelte';
	import {
		defaults,
		type MenuField,
		type MenuGroup,
		type MenuValue,
		type ReviewedToolMenu
	} from './reviewed-tool-menu';

	type Values = Record<string, MenuValue | undefined>;
	type Entry = {
		id: string;
		group: string;
		option: string;
		target?: string;
		args: Values;
		context: Values;
	};
	const {
		menu,
		busy,
		error,
		submit
	}: {
		menu: ReviewedToolMenu;
		busy: boolean;
		error: string;
		submit(value: unknown): void;
	} = $props();
	let entries = $state<Entry[]>([]);
	let next = 1;
	const option = (entry: Entry) =>
		menu.groups
			.find(({ key }) => key === entry.group)
			?.options.find(({ key }) => key === entry.option);

	function add(group: MenuGroup) {
		const first = group.options[0];
		if (!first || entries.filter((entry) => entry.group === group.key).length >= group.limit)
			return;
		const target =
			entries.find((entry) => entry.group === group.targetGroup)?.id ?? group.targets?.[0]?.key;
		entries.push({
			id: 'item-' + next++,
			group: group.key,
			option: first.key,
			target,
			args: defaults(first.inputs),
			context: defaults(group.inputs)
		});
	}

	function remove(id: string) {
		entries = entries.filter((entry) => entry.id !== id);
		for (const entry of entries) if (entry.target === id) entry.target = undefined;
	}

	function argumentsFor(fields: MenuField[], values: Values) {
		return fields.flatMap((field) => {
			const value = values[field.key];
			return value === undefined
				? []
				: [
						{
							key: field.key,
							kind: field.kind,
							...('unit' in field ? { unit: field.unit } : {}),
							value
						}
					];
		});
	}

	function preview(event: SubmitEvent) {
		event.preventDefault();
		if (!entries.length || busy) return;
		submit({
			entries: entries.map((entry) => ({
				group: entry.group,
				id: entry.id,
				option: entry.option,
				target: entry.target,
				args: argumentsFor(option(entry)?.inputs ?? [], entry.args),
				context: argumentsFor(
					menu.groups.find(({ key }) => key === entry.group)?.inputs ?? [],
					entry.context
				)
			}))
		});
	}
</script>

<form onsubmit={preview}>
	{#each menu.groups as group (group.key)}
		{@const chosen = entries.filter((entry) => entry.group === group.key)}
		<section aria-label={group.label}>
			<div class="heading">
				<h3>{group.label}</h3>
				<button
					type="button"
					disabled={busy || chosen.length >= group.limit || group.options.length === 0}
					aria-label={'Add ' + group.label.toLowerCase()}
					onclick={() => add(group)}>Add</button>
			</div>
			{#if !group.options.length}<p>No compatible choices installed.</p>{/if}
			{#each chosen as entry (entry.id)}
				{@const selected = option(entry)}
				<fieldset disabled={busy}>
					<div class="pick">
						<label>
							<span>Provider</span>
							<select
								value={entry.option}
								onchange={(event) => {
									entry.option = event.currentTarget.value;
									entry.args = defaults(option(entry)?.inputs ?? []);
								}}>
								{#each group.options as choice (choice.key)}
									<option value={choice.key}
										>{choice.label}{choice.source ? ` · ${choice.source}` : ''}</option>
								{/each}
							</select>
						</label>
						<button type="button" onclick={() => remove(entry.id)}>Remove</button>
					</div>
					{#if selected?.detail}<p>{selected.detail}</p>{/if}
					{#if group.targetGroup || group.targets}
						<label>
							<span>Target</span>
							<select
								required
								value={entry.target ?? ''}
								onchange={(event) => (entry.target = event.currentTarget.value || undefined)}>
								<option value="">Choose…</option>
								{#each entries.filter((item) => item.group === group.targetGroup) as item, i (item.id)}
									<option value={item.id}>{i + 1}. {option(item)?.label}</option>
								{/each}
								{#each group.targets ?? [] as target (target.key)}
									<option value={target.key}>{target.label}</option>
								{/each}
							</select>
						</label>
					{/if}
					<ReviewedToolFields fields={selected?.inputs ?? []} bind:values={entry.args} />
					<ReviewedToolFields fields={group.inputs} bind:values={entry.context} />
				</fieldset>
			{/each}
		</section>
	{/each}
	{#if error}<p role="alert">{error}</p>{/if}
	<button type="submit" disabled={busy || !entries.length}>Preview</button>
</form>

<style>
	form {
		display: grid;
		gap: 1rem;
	}
	section,
	fieldset {
		display: grid;
		gap: 0.5rem;
	}
	.heading,
	.pick {
		display: flex;
		align-items: end;
		justify-content: space-between;
		gap: 0.5rem;
	}
	h3,
	p {
		margin: 0;
	}
	fieldset {
		border: 1px solid var(--app-border, #666);
		margin: 0;
		padding: 0.6rem;
	}
	label {
		display: grid;
		min-width: 0;
		gap: 0.2rem;
	}
	label span,
	p {
		font-size: 0.85em;
	}
	.pick label {
		flex: 1;
	}
	button[type='submit'] {
		justify-self: end;
	}
</style>
