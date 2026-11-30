<script lang="ts">
	import { appState } from 'golden_ui';
	import { untrack } from 'svelte';
	import {
		inspectOscQuery,
		oscTargetId,
		type OscActionDefinition,
		type OscActionOperation,
		type OscEasing,
		type OscJson,
		type OscQueryParameter,
		type OscQuerySnapshot,
		type OscTargetChoice
	} from './oscquery';

	let {
		initial,
		targets,
		save,
		close,
		busy
	}: {
		initial: OscActionDefinition | null;
		targets: OscTargetChoice[];
		save: (definition: OscActionDefinition) => void;
		close: () => void;
		busy: boolean;
	} = $props();

	const session = $derived(appState.session);
	const seed = untrack(() => initial);
	let targetId = $state(seed ? oscTargetId(seed.target) : 'Own');
	let path = $state(seed?.path ?? '');
	let tags = $state(seed?.type_tag ?? '');
	let kind = $state<OscActionOperation['kind']>(seed?.operation.kind ?? 'Set');
	let values = $state<OscJson[]>(
		seed?.operation.kind === 'Trigger' ? [] : [...(seed?.operation.values ?? [])]
	);
	let duration = $state(seed?.operation.kind === 'Animate' ? seed.operation.duration_ms : 250);
	let easing = $state<OscEasing>(
		seed?.operation.kind === 'Animate' ? seed.operation.easing : 'Linear'
	);
	let snapshot = $state.raw<OscQuerySnapshot | null>(null);
	let start = $state(0);
	let error = $state('');
	const target = $derived(targets.find((target) => oscTargetId(target.target) === targetId));
	const parameter = $derived(snapshot?.parameters.find((parameter) => parameter.path === path));
	const exact = $derived(
		parameter?.type_tag === tags && parameter?.supported && !parameter?.automatic
	);
	const writable = $derived(
		snapshot?.parameters.filter((parameter) => parameter.supported && !parameter.automatic) ?? []
	);
	const keepSaved = $derived(
		initial?.path === path && initial.type_tag === tags && oscTargetId(initial.target) === targetId
	);
	const savedSelection = $derived(!!path && !exact);
	const canAnimate = $derived(exact ? parameter?.numeric : keepSaved && /^[ifhd]+$/.test(tags));
	const canSave = $derived(
		!!target &&
			!!path &&
			(exact || keepSaved) &&
			!busy &&
			(kind !== 'Animate' || (canAnimate && Number.isInteger(duration) && duration > 0)) &&
			(kind === 'Trigger' ||
				values.every(
					(value) => value !== undefined && (typeof value !== 'number' || Number.isFinite(value))
				))
	);

	$effect(() => {
		const current = session;
		const control = target?.control;
		const offset = start;
		const generation = current?.snapshotGeneration;
		snapshot = null;
		error = '';
		if (!control || !current || current.status !== 'connected' || current.loading.visible) return;
		let closed = false;
		let timer: ReturnType<typeof setTimeout> | undefined;
		async function read() {
			try {
				const page = await inspectOscQuery(current!, control!, offset, false);
				if (!closed && current === session && current!.snapshotGeneration === generation)
					snapshot = page;
			} catch (cause) {
				if (!closed) error = String(cause);
			} finally {
				if (!closed) timer = setTimeout(() => void read(), 1000);
			}
		}
		void read();
		return () => {
			closed = true;
			clearTimeout(timer);
		};
	});

	function selectParameter(value: string) {
		const chosen = writable.find((parameter) => parameter.path === value);
		if (!chosen || chosen.type_tag == null) return;
		path = chosen.path;
		tags = chosen.type_tag;
		kind = chosen.trigger ? 'Trigger' : 'Set';
		values = chosen.trigger
			? []
			: Array.from(tags, (tag, index) => defaultValue(chosen, tag, index));
	}

	function defaultValue(parameter: OscQueryParameter, tag: string, index: number) {
		const range = parameter.ranges[index];
		const value = parameter.value?.[index] ?? range?.values[0];
		if (value !== undefined) return value;
		if ('ifhd'.includes(tag)) return typeof range?.min === 'number' ? range.min : 0;
		if (tag === 'T' || tag === 'F') return tag === 'T';
		if (tag === 'N' || tag === 'I') return null;
		return '';
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!canSave || !target) return;
		const operation: OscActionOperation =
			kind === 'Animate'
				? { kind, values: [...values], duration_ms: duration, easing }
				: kind === 'Set'
					? { kind, values: [...values] }
					: { kind };
		save({ target: target.target, path, type_tag: tags, operation });
	}
</script>

<form onsubmit={submit}>
	<label>
		<span>Target</span>
		<select
			value={targetId}
			onchange={(event) => {
				targetId = event.currentTarget.value;
				path = '';
				tags = '';
				start = 0;
			}}>
			{#if !target}<option value={targetId}>Unavailable target</option>{/if}
			{#each targets as choice (oscTargetId(choice.target))}
				<option value={oscTargetId(choice.target)}>{choice.label}</option>
			{/each}
		</select>
	</label>
	<label>
		<span>Parameter</span>
		<select
			value={savedSelection ? 'saved' : path}
			onchange={(event) => selectParameter(event.currentTarget.value)}>
			<option value="">Select a parameter</option>
			{#if savedSelection}
				<option value="saved">{path} (saved)</option>
			{/if}
			{#each writable as item (item.path)}
				<option value={item.path}>{item.path}</option>
			{/each}
		</select>
	</label>
	{#if start || snapshot?.next != null}
		<div class="edit-buttons">
			<button type="button" disabled={!start} onclick={() => (start = Math.max(0, start - 128))}
				>Previous</button>
			<button
				type="button"
				disabled={snapshot?.next == null}
				onclick={() => {
					if (snapshot?.next != null) start = snapshot.next;
				}}>Next</button>
		</div>
	{/if}
	{#if error || snapshot?.status === 'Unconfigured' || snapshot?.status === 'Ambiguous' || snapshot?.status === 'Offline'}
		<span role="status">{error || snapshot?.detail || snapshot?.status}</span>
	{:else if keepSaved && parameter && !exact}
		<span role="status">The advertised parameter type or access changed.</span>
	{:else if keepSaved && !parameter && snapshot?.status === 'Connected'}
		<span role="status">The saved parameter is outside this catalog page or is unavailable.</span>
	{/if}
	{#if path}
		<label>
			<span>Action</span>
			<select bind:value={kind}>
				{#if tags === 'I' || tags === ''}
					<option value="Trigger">Trigger</option>
				{:else}
					<option value="Set">Set</option>
					{#if canAnimate || kind === 'Animate'}<option value="Animate">Animate</option>{/if}
				{/if}
			</select>
		</label>
		{#if kind !== 'Trigger'}
			{#each Array.from(tags) as tag, index (index)}
				{@const range = parameter?.ranges[index]}
				<label>
					<span>{tags.length === 1 ? 'Value' : `Value ${index + 1}`}</span>
					{#if range?.values.length}
						<select
							value={range.values.findIndex((value) => value === values[index])}
							onchange={(event) =>
								(values[index] = range.values[Number(event.currentTarget.value)])}>
							{#each range.values as value, choice}
								<option value={choice}>{String(value)}</option>
							{/each}
						</select>
					{:else if 'ifhd'.includes(tag)}
						<input
							type="number"
							step={'ih'.includes(tag) ? '1' : 'any'}
							min={typeof range?.min === 'number' ? range.min : undefined}
							max={typeof range?.max === 'number' ? range.max : undefined}
							value={typeof values[index] === 'number' ? values[index] : ''}
							oninput={(event) => (values[index] = event.currentTarget.valueAsNumber)}
							required />
					{:else if tag === 'T' || tag === 'F'}
						<input
							type="checkbox"
							checked={values[index] === true}
							onchange={(event) => (values[index] = event.currentTarget.checked)} />
					{:else if tag === 'N' || tag === 'I'}
						<code>{tag === 'N' ? 'null' : 'Impulse'}</code>
					{:else}
						<input
							type="text"
							value={typeof values[index] === 'string' ? values[index] : ''}
							oninput={(event) => (values[index] = event.currentTarget.value)} />
					{/if}
				</label>
			{/each}
		{/if}
		{#if kind === 'Animate'}
			<label
				><span>Duration (ms)</span><input
					type="number"
					min="1"
					max="4294967295"
					step="1"
					bind:value={duration}
					required /></label>
			<label>
				<span>Transition</span>
				<select bind:value={easing}>
					<option value="Linear">Linear</option>
					<option value="EaseIn">Ease In</option>
					<option value="EaseOut">Ease Out</option>
					<option value="EaseInOut">Ease In Out</option>
				</select>
			</label>
		{/if}
	{/if}
	<div class="edit-buttons">
		<button type="button" onclick={close}>Cancel</button>
		<button type="submit" disabled={!canSave}>{initial ? 'Save' : 'Add'}</button>
	</div>
</form>

<style>
	form {
		display: grid;
		gap: 0.35rem;
	}

	label {
		display: grid;
		grid-template-columns: minmax(4.5rem, 36%) minmax(0, 1fr);
		align-items: center;
		gap: 0.35rem;
	}

	input,
	select {
		min-width: 0;
		font: inherit;
		color: inherit;
		background: var(--color-background, #24262a);
	}

	.edit-buttons {
		display: flex;
		gap: 0.35rem;
		justify-content: flex-end;
	}
</style>
