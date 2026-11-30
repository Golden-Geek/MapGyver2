<script lang="ts">
	import type { Snippet } from 'svelte';
	import { appState, type UiNodeDto, type NodeInspectorChildFilter } from 'golden_ui';
	import OscActionEditor from './OscActionEditor.svelte';
	import {
		editOscActions,
		inspectOscActions,
		oscTargetId,
		type OscAction,
		type OscActionDefinition,
		type OscActionEdit,
		type OscActionSnapshot
	} from './oscquery';

	let {
		node,
		defaultHeader,
		defaultContent,
		defaultChildren,
		collapsed
	}: {
		node: UiNodeDto;
		defaultHeader?: Snippet;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
		collapsed: boolean;
	} = $props();
	const session = $derived(appState.session);
	let model = $state.raw<OscActionSnapshot | null>(null);
	let draft = $state.raw<{ action: OscAction | null } | null>(null);
	let error = $state('');
	let busy = $state(false);
	let sequence = 0;

	$effect(() => {
		const current = session;
		const owner = node.uuid;
		const generation = current?.snapshotGeneration;
		model = null;
		draft = null;
		error = '';
		if (!current || current.status !== 'connected' || current.loading.visible || collapsed) return;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout> | undefined;
		async function read() {
			const ticket = ++sequence;
			try {
				const response = await inspectOscActions(current!, owner);
				if (
					!stopped &&
					ticket === sequence &&
					session === current &&
					current!.snapshotGeneration === generation &&
					owner === node.uuid
				)
					model = response;
			} catch (cause) {
				if (!stopped && ticket === sequence) error = String(cause);
			} finally {
				if (!stopped) timer = setTimeout(() => void read(), 1250);
			}
		}
		void read();
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});

	async function edit(change: OscActionEdit) {
		const current = session;
		if (!current || busy) return;
		const owner = node.uuid;
		const generation = current.snapshotGeneration;
		const live = () =>
			session === current && node.uuid === owner && current.snapshotGeneration === generation;
		busy = true;
		error = '';
		try {
			await editOscActions(current, owner, change);
			const ticket = ++sequence;
			const response = await inspectOscActions(current, owner);
			if (live()) {
				if (ticket === sequence) model = response;
				draft = null;
			}
		} catch (cause) {
			if (live()) error = String(cause);
		} finally {
			busy = false;
		}
	}

	function save(definition: OscActionDefinition) {
		if (!draft) return;
		void edit(
			draft.action
				? { kind: 'Update', action: draft.action.id, definition }
				: { kind: 'Add', definition }
		);
	}
</script>

{@render defaultHeader?.()}
{#snippet content()}
	{@render defaultChildren?.()}
	<section aria-label="OSC Actions">
		<div class="heading">
			<h3>OSC Actions</h3>
			<button onclick={() => (draft = { action: null })} disabled={!model || busy || !!draft}
				>Add Action</button>
		</div>
		{#if error}<p role="status">{error}</p>{/if}
		{#each model?.actions ?? [] as action, index (action.id)}
			{@const target = model?.targets.find(
				(choice) => oscTargetId(choice.target) === oscTargetId(action.definition.target)
			)}
			<div class="action">
				<div class="action-label">
					<strong>{action.definition.operation.kind}</strong><code>{action.definition.path}</code>
					<small
						>{action.target_valid
							? (target?.label ?? 'Unavailable App Control')
							: 'Target is outside this Column’s hierarchy'}</small>
					{#if action.warning}<small role="status">{action.warning}</small>{/if}
				</div>
				<div class="buttons">
					<button onclick={() => (draft = { action })} disabled={busy || !!draft}>Edit</button>
					<button
						aria-label="Move action up"
						disabled={busy || !!draft || index === 0}
						onclick={() =>
							void edit({
								kind: 'Move',
								action: action.id,
								after: model?.actions[index - 2]?.id ?? null
							})}>↑</button>
					<button
						aria-label="Move action down"
						disabled={busy || !!draft || !model?.actions[index + 1]}
						onclick={() => {
							const after = model?.actions[index + 1];
							if (after) void edit({ kind: 'Move', action: action.id, after: after.id });
						}}>↓</button>
					<button
						onclick={() => void edit({ kind: 'Remove', action: action.id })}
						disabled={busy || !!draft}>Remove</button>
				</div>
			</div>
		{/each}
		{#if draft && model}
			{#key draft}
				<OscActionEditor
					initial={draft.action?.definition ?? null}
					targets={model.targets}
					{busy}
					{save}
					close={() => (draft = null)} />
			{/key}
		{/if}
	</section>
{/snippet}
{@render defaultContent?.(content)}

<style>
	section {
		display: grid;
		gap: 0.4rem;
		padding: 0.4rem;
	}

	.heading,
	.action,
	.buttons {
		display: flex;
		align-items: center;
		gap: 0.3rem;
	}

	.heading,
	.action {
		justify-content: space-between;
	}

	h3,
	p {
		font-size: inherit;
		margin: 0;
	}

	.action {
		border-top: 1px solid var(--ui-border, #474747);
		padding-block-start: 0.35rem;
	}

	.action-label {
		display: grid;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	.buttons {
		flex-wrap: wrap;
		justify-content: flex-end;
	}
</style>
