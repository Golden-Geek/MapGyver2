<script lang="ts">
	import { untrack } from 'svelte';
	import {
		appState,
		readPanelPersistedState,
		writePanelPersistedState,
		type PanelProps,
		type PanelState
	} from 'golden_ui';
	import EmptyMediaEditor from '../media/EmptyMediaEditor.svelte';
	import ParticleViewport from './ParticleViewport.svelte';
	import { sceneOf, selectedParticle } from './scene';

	let props: PanelProps = $props();
	type Binding = { document: string; media: string; locked: boolean };
	const readBinding = (params: PanelState['params']) => {
		const { document, media, locked } = readPanelPersistedState<Binding>(params);
		return typeof document === 'string' && typeof media === 'string'
			? { document, media, locked: locked === true }
			: null;
	};
	let binding = $state(untrack(() => readBinding(props.params)));
	let title = $state(untrack(() => props.title));
	export const setPanelState = (next: PanelState) => {
		title = next.title;
		binding = readBinding(next.params);
	};
	const session = $derived(appState.session);
	const document = $derived.by(() => {
		const graph = session?.graph.state;
		return graph?.rootId == null ? null : graph.nodesById.get(graph.rootId)?.uuid;
	});
	const selected = $derived(session ? selectedParticle(session) : null);
	const locked = $derived(binding?.locked === true);
	const current = $derived.by(() => {
		if (!locked && selected) return selected;
		if (!session || !binding || binding.document !== document) return null;
		const media = session.graph.state.nodesById.getByUuid(binding.media);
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
			selected &&
			document &&
			(binding?.document !== document || binding.media !== selected.media.uuid)
		) {
			const media = selected.media.uuid;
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
	data-editor-particle={current?.media.uuid ?? ''}>
	{#if current && session}
		{#key `${session.projectGeneration}/${current.media.uuid}`}
			<ParticleViewport {session} media={current.media} scene={current.scene} />
		{/key}
	{:else}
		<EmptyMediaEditor
			kind="ParticleSystem"
			message={locked
				? 'Unlock the panel to edit another scene.'
				: 'Open a Particle System from Medias.'} />
	{/if}
</section>
