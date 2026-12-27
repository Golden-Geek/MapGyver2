<script lang="ts">
	import { untrack } from 'svelte';
	import {
		appState,
		readPanelPersistedState,
		writePanelPersistedState,
		type PanelProps,
		type PanelState,
		type UiNodeDto
	} from 'golden_ui';
	import EmptyMediaEditor from '../media/EmptyMediaEditor.svelte';
	import ParticleViewport from './ParticleViewport.svelte';
	import { sceneOf, selectedParticle } from './scene';
	import { extensionEditor, isSpatialView, sceneEditor } from '../media/editors';

	let props: PanelProps = $props();
	type Binding = { document: string; media: string; locked: boolean };
	const readBinding = (params: PanelState['params']) => {
		const { document, media, locked } = readPanelPersistedState<Binding>(params);
		return typeof document === 'string' && typeof media === 'string'
			? { document, media, locked: locked === true }
			: null;
	};
	let binding = $state(untrack(() => readBinding(props.params)));
	let editor = $state(untrack(() => props.params.editor));
	let targetUuid = $state(untrack(() => props.params.targetUuid));
	let title = $state(untrack(() => props.title));
	export const setPanelState = (next: PanelState) => {
		title = next.title;
		binding = readBinding(next.params);
		editor = next.params.editor;
		targetUuid = next.params.targetUuid;
	};
	const session = $derived(appState.session);
	const document = $derived.by(() => {
		const graph = session?.graph.state;
		return graph?.rootId == null ? null : graph.nodesById.get(graph.rootId)?.uuid;
	});
	const external = $derived(props.panelType === sceneEditor.panelType);
	function spatialScene(media: UiNodeDto) {
		const extension = session && extensionEditor(session, media);
		if (!extension) return null;
		const view =
			editor == null
				? extension.spatialView
				: extension.views.find((view) => view.id === editor && isSpatialView(view));
		return view ? { media, scene: extension.target } : null;
	}
	function spatialOwner(start: UiNodeDto | null | undefined) {
		if (!session) return null;
		let node = start;
		while (node) {
			const match = spatialScene(node);
			if (match) return match;
			const parent = session.graph.state.parentById.get(node.node_id);
			node = parent == null ? null : session.getNodeData(parent);
		}
		return null;
	}
	const selected = $derived.by(() => {
		if (!session) return null;
		if (!external) return selectedParticle(session);
		return spatialOwner(
			session.selectedNodeId == null ? null : session.getNodeData(session.selectedNodeId)
		);
	});
	const requested = $derived(
		external && typeof targetUuid === 'string'
			? spatialOwner(session?.graph.state.nodesById.getByUuid(targetUuid))
			: null
	);
	const locked = $derived(binding?.locked === true);
	const emptyMessage = $derived(
		locked
			? 'Unlock the panel to edit another scene.'
			: external
				? 'Select compatible media in Medias.'
				: 'Open a Particle System from Medias.'
	);
	const current = $derived.by(() => {
		if (!locked && selected) return selected;
		if (!session || !binding || binding.document !== document) return locked ? null : requested;
		const media = session.graph.state.nodesById.getByUuid(binding.media);
		if (external) return (media && spatialScene(media)) || (locked ? null : requested);
		const scene = media && sceneOf(session, media);
		return media && scene ? { media, scene } : null;
	});
	function persist(value: Binding | null) {
		binding = value;
		writePanelPersistedState(
			props.panelApi,
			value ?? { document: null, media: null, locked: false }
		);
	}
	$effect(() => {
		if (
			!locked &&
			current &&
			document &&
			(binding?.document !== document || binding.media !== current.media.uuid)
		) {
			const media = current.media.uuid;
			untrack(() => persist({ document, media, locked: false }));
		}
	});
	$effect(() =>
		props.panelApi.setContentBinding({
			locked,
			canLock: !!current && !!document,
			toggle: () => {
				if (locked) persist(binding?.document === document ? { ...binding!, locked: false } : null);
				else if (current && document)
					persist({ document, media: current.media.uuid, locked: true });
			}
		})
	);
</script>

<section
	class="workbench-editor"
	aria-label={title}
	data-panel-id={props.panelId}
	data-spatial-editor={external ? '' : undefined}
	data-editor-particle={current?.media.uuid ?? ''}>
	{#if current && session}
		{#key `${session.projectGeneration}/${current.media.uuid}`}
			<ParticleViewport {session} {external} media={current.media} scene={current.scene} />
		{/key}
	{:else if external}
		<p class="editor-empty">{emptyMessage}</p>
	{:else}
		<EmptyMediaEditor kind="ParticleSystem" message={emptyMessage} />
	{/if}
</section>
