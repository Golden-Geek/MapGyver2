<script lang="ts">
	import type { MenuField, MenuValue } from './reviewed-tool-menu';
	let {
		fields,
		values = $bindable()
	}: {
		fields: MenuField[];
		values: Record<string, MenuValue | undefined>;
	} = $props();

	function updateLane(key: string, index: number, value: number) {
		const current = values[key];
		const lanes = Array.isArray(current) ? [...current] : [];
		lanes[index] = value;
		values[key] = lanes;
	}
	function readLane(key: string, index: number) {
		const current = values[key];
		return Array.isArray(current) ? current[index] : undefined;
	}
</script>

{#each fields as field (field.key)}
	{@const name =
		'unit' in field && field.unit !== 'scalar' ? `${field.label} (${field.unit})` : field.label}
	{#if field.kind === 'vector' || field.kind === 'color'}
		<fieldset>
			<legend>{name}</legend>
			<div class="lanes">
				{#each field.kind === 'vector' ? ['X', 'Y', 'Z'] : ['Red', 'Green', 'Blue', 'Alpha'] as lane, i (lane)}
					<label>
						<span>{lane}</span>
						<input
							type="number"
							step="any"
							min={field.kind === 'color' ? 0 : field.min[i]}
							max={field.kind === 'color' ? 1 : field.max[i]}
							required={field.required || values[field.key] !== undefined}
							value={readLane(field.key, i)}
							oninput={(event) => updateLane(field.key, i, event.currentTarget.valueAsNumber)} />
					</label>
				{/each}
			</div>
		</fieldset>
	{:else if field.kind === 'bool'}
		<label class="toggle"
			><input
				type="checkbox"
				checked={values[field.key] === true}
				onchange={(event) => (values[field.key] = event.currentTarget.checked)} />
			{name}</label>
	{:else if field.kind === 'enum' || field.kind === 'reference'}
		<label>
			<span>{name}</span>
			<select
				required={field.required}
				value={values[field.key] ?? ''}
				onchange={(event) => (values[field.key] = event.currentTarget.value || undefined)}>
				<option value="">{field.required ? 'Choose…' : 'None'}</option>
				{#each field.kind === 'enum' ? field.choices.map( (key) => ({ key, label: key }) ) : field.choices as choice (choice.key)}
					<option value={choice.key}>{choice.label}</option>
				{/each}
			</select>
		</label>
	{:else}
		<label>
			<span>{name}</span>
			<input
				type="number"
				step={field.kind === 'integer' ? 1 : 'any'}
				min={field.min}
				max={field.max}
				required={field.required}
				value={values[field.key]}
				oninput={(event) =>
					(values[field.key] = event.currentTarget.value
						? event.currentTarget.valueAsNumber
						: undefined)} />
		</label>
	{/if}
{/each}

<style>
	fieldset,
	label {
		min-width: 0;
	}
	fieldset {
		padding: 0.35rem 0.5rem 0.5rem;
		border: 1px solid var(--app-border, #666);
	}
	legend,
	label span {
		font-size: 0.85em;
	}
	label {
		display: grid;
		gap: 0.2rem;
	}
	.toggle {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.lanes {
		display: flex;
		gap: 0.35rem;
	}
	input:not([type='checkbox']),
	select {
		width: 100%;
	}
</style>
