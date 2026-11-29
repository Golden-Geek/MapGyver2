<script lang="ts">
	import { untrack } from 'svelte';
	import { IconButton, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import ParameterInspector from 'golden_ui/components/panels/inspector/ParameterInspector.svelte';
	import addIcon from 'golden_ui/style/icons/node/add.svg';
	import deleteIcon from 'golden_ui/style/icons/delete.svg';
	import { invokeMediaEdit } from '../media/operations';
	import type { ChannelReference } from '../media/generated/ChannelReference';
	import type { MediaEdit } from '../media/generated/MediaEdit';
	import type { ShaderUniformRow } from '../media/generated/ShaderUniformRow';

	let {
		session,
		reference,
		node,
		inInspector = false
	}: {
		session: WorkbenchSession;
		reference: ChannelReference;
		node: UiNodeDto;
		inInspector?: boolean;
	} = $props();

	const parameters = $derived(
		node.children
			.map((id) => session.getNodeData(id))
			.find((child) => child?.decl_id === 'parameters')
	);
	function field(name: string) {
		return parameters?.children
			.map((id) => session.getNodeData(id))
			.find((child) => child?.decl_id === `parameters/${name}`);
	}
	function value(name: string) {
		const child = field(name);
		const value = child?.data.kind === 'parameter' ? child.data.param.value : null;
		return value?.kind === 'enum' || value?.kind === 'str' || value?.kind === 'file'
			? value.value
			: null;
	}
	const fileMode = $derived(value('shader_input') === 'File');
	const source = $derived(value(fileMode ? 'shader_file' : 'shader_code'));
	const dialect = $derived(value('shader_format'));
	const folder = $derived(field('shader_uniforms'));
	const membership = $derived(folder?.children.join(',') ?? '');
	const exposed = $derived(
		(folder?.children ?? [])
			.map((id) => session.getNodeData(id))
			.filter(
				(child): child is UiNodeDto =>
					child?.data.kind === 'parameter' &&
					child.decl_id.startsWith('parameters/shader_uniforms/')
			)
	);
	let rows = $state.raw<ShaderUniformRow[]>([]);
	const available = $derived(rows.filter((row) => row.parameter === null));
	const editable = $derived(new Set(rows.map((row) => row.parameter)));
	let inspectionError = $state('');
	let editError = $state('');
	let pending = $state(false);
	const busy = $derived(
		pending ||
			session.hasActiveEditSession ||
			session.status !== 'connected' ||
			session.loading.visible
	);
	let revision = $state<string | null>(null);

	$effect(() => {
		const generation = session.snapshotGeneration;
		const current = { media: reference.media, channel: reference.channel };
		const pollFile = fileMode && !!source;
		if (session.status !== 'connected' || session.loading.visible) return;
		void source;
		void dialect;
		void membership;
		let stale = false;
		let timer: ReturnType<typeof setTimeout>;
		const active = () => !stale && session.snapshotGeneration === generation;
		async function inspect() {
			try {
				const result = await invokeMediaEdit(session, {
					kind: 'InspectShaderUniforms',
					reference: current
				});
				if (!active()) return;
				if (result.kind === 'ShaderUniforms') {
					rows = result.rows;
					revision = result.revision;
				}
				inspectionError = '';
			} catch (problem) {
				if (!active()) return;
				rows = [];
				revision = null;
				inspectionError = problem instanceof Error ? problem.message : String(problem);
			} finally {
				if (pollFile && active()) timer = setTimeout(inspect, 500);
			}
		}
		untrack(() => void inspect());
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});

	async function edit(intent: MediaEdit) {
		if (busy) return;
		pending = true;
		editError = '';
		try {
			await invokeMediaEdit(session, intent);
		} catch (problem) {
			editError = problem instanceof Error ? problem.message : String(problem);
		} finally {
			pending = false;
		}
	}

	function add(name: string | null) {
		void edit({ kind: 'AddShaderUniforms', reference, name, revision });
	}

	function remove(parameter: string | null) {
		void edit({ kind: 'RemoveSourceParameters', reference, parameter });
	}
</script>

{#if available.length || exposed.length || inspectionError || editError || (fileMode && source && !revision)}
	<details class="uniforms" class:inspector={inInspector} open={inInspector}>
		<summary>{inInspector ? 'Expose Shader Inputs' : 'Uniforms'}</summary>
		<div class="rows">
			<div class="actions">
				{#if available.length}
					<button type="button" disabled={busy} onclick={() => add(null)}>Add All</button>
				{/if}
				{#if exposed.length}
					<button type="button" disabled={busy} onclick={() => remove(null)}>Clear All</button>
				{/if}
			</div>
			{#each available as row (row.name)}
				<div class="uniform-row">
					<span title={row.name}>{row.label}</span>
					<IconButton
						icon={addIcon}
						label={`Add uniform ${row.name}`}
						disabled={busy}
						onclick={() => add(row.name)} />
				</div>
			{/each}
			{#each exposed as parameter (parameter.uuid)}
				<div class="uniform-row">
					{#if !inInspector && editable.has(parameter.node_id)}
						<div class="editor">
							<ParameterInspector node={parameter} level={0} order="solo" density="compact" />
						</div>
					{:else}
						<span>{parameter.meta.label}</span>
					{/if}
					<IconButton
						icon={deleteIcon}
						label={`Remove ${parameter.meta.label}`}
						disabled={busy}
						onclick={() => remove(parameter.uuid)} />
				</div>
			{/each}
			{#if inspectionError || editError}
				<span role="status">{inspectionError || editError}</span>
			{:else if fileMode && source && !revision}
				<span role="status">Reading shader inputs…</span>
			{/if}
		</div>
	</details>
{/if}

<style>
	.uniforms {
		padding: 0.25rem 0.4rem;
	}

	summary {
		cursor: pointer;
		font-size: 0.8rem;
	}

	.rows {
		display: grid;
		align-content: start;
		gap: 0.25rem;
		max-height: 12rem;
		padding-block: 0.25rem;
		overflow: auto;
	}

	.inspector .rows {
		max-height: none;
	}

	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.35rem;
	}
	.actions:empty {
		display: none;
	}
	.editor {
		flex: 1;
		min-width: 0;
	}
	.uniform-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
	}
</style>
