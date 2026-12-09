<script lang="ts">
	import { appState, type UiNodeDto } from 'golden_ui';
	import { observeEditor } from 'golden_ui/store/editor-observation.svelte';
	import { invokeMediaEdit } from '../media/operations';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
	import type { ChannelReference } from '../media/generated/ChannelReference';
	import type { ChannelSnapshot } from '../media/generated/ChannelSnapshot';
	import type { MediaFitMode } from '../media/generated/MediaFitMode';
	import type { Extent2D } from '../media/generated/Extent2D';
	import SpatialViewport from './SpatialViewport.svelte';
	import SequencePositionControls, {
		type SequenceItemBox
	} from './SequencePositionControls.svelte';
	import type { SequenceBox, SequenceMode } from './sequence-placement';
	import { boxCorners, layerSpace } from './sequence-placement';

	let {
		panelId,
		reference,
		present
	}: { panelId: string; reference: ChannelReference; present: boolean } = $props();
	const session = $derived(appState.session);
	let channel = $state<ChannelSnapshot | null>(null);
	let message = $state('');
	let busy = $state(false);
	let request = 0;
	observeEditor({
		query: () => reference,
		topics: [MEDIA_NAMESPACE],
		owners: () => [reference.media],
		async refresh(target) {
			const read = session;
			if (!read || read.status !== 'connected') return;
			const id = ++request;
			const project = read.projectGeneration;
			try {
				const result = await invokeMediaEdit(read, { kind: 'InspectChannel', reference: target });
				if (
					id === request &&
					session === read &&
					project === read.projectGeneration &&
					target.media === reference.media &&
					target.channel === reference.channel &&
					result.kind === 'Channel'
				)
					channel = result.snapshot;
			} catch (error) {
				if (id === request) message = String(error);
			}
		}
	});

	const layerType = 'mapgyver.sequence.media_layer';
	const blockType = 'mapgyver.sequence.media_block';
	const node = (id: number) => session?.getNodeData(id);
	const children = (parent: UiNodeDto) =>
		parent.children.map(node).filter((value): value is UiNodeDto => !!value);
	const media = $derived(session?.graph.state.nodesById.getByUuid(reference.media));
	const canvas = $derived(
		channel?.reference.channel === reference.channel &&
			channel.definition.source.kind === 'Sequence'
			? channel.definition.source.canvas
			: null
	);
	const layers = $derived.by(() => {
		const result: { layer: UiNodeDto; clips: UiNodeDto[] }[] = [];
		function walk(parent: UiNodeDto) {
			for (const item of children(parent)) {
				if (item.node_type === layerType)
					result.push({
						layer: item,
						clips: children(item).filter((node) => node.node_type === blockType)
					});
				else if (
					item.node_type === 'golden.timeline.sequence' ||
					item.node_type === 'golden.timeline.group'
				)
					walk(item);
			}
		}
		if (media) walk(media);
		return result;
	});
	const picked = $derived.by(() => {
		let id = session?.selectedNodeId;
		while (id != null && id !== media?.node_id) {
			const item = node(id);
			if (
				item &&
				layers.some(
					({ layer, clips }) => layer.node_id === id || clips.some((clip) => clip.node_id === id)
				)
			)
				return item;
			id = session?.graph.state.parentById.get(id);
		}
		return null;
	});
	const scope = $derived(
		picked?.node_type === blockType
			? layers.find(({ clips }) => clips.some((clip) => clip.uuid === picked?.uuid))
			: null
	);
	const local = (owner: UiNodeDto, canvas: Extent2D): SequenceBox => {
		let positioning = children(owner).find((n) => n.node_type === 'mapgyver.sequence.positioning');
		if (!positioning) {
			const params = children(owner).find((n) => n.decl_id === 'parameters');
			positioning =
				params && children(params).find((n) => n.node_type === 'mapgyver.sequence.positioning');
		}
		const parameter = (name: string) =>
			positioning && children(positioning).find((n) => n.decl_id === name);
		const value = (name: string, optional = false) => {
			const param = parameter(name);
			return param?.data.kind === 'parameter' && (!optional || param.meta.enabled)
				? param.data.param.value
				: null;
		};
		const dimensions = value('size', true);
		const size =
			dimensions?.kind === 'vec2'
				? { width: Math.round(dimensions.value[0]), height: Math.round(dimensions.value[1]) }
				: canvas;
		const coordinates = value('position', true);
		const position =
			coordinates?.kind === 'vec2'
				? { x: coordinates.value[0], y: coordinates.value[1] }
				: { x: (canvas.width - size.width) / 2, y: (canvas.height - size.height) / 2 };
		const rotation = value('rotation');
		const fit = value('fit_mode');
		return {
			position,
			size,
			rotation: rotation?.kind === 'float' ? rotation.value : 0,
			fit: fit?.kind === 'enum' ? (fit.value as MediaFitMode) : 'Fit'
		};
	};
	const items = $derived.by(() => {
		if (!canvas) return [];
		return (scope ? scope.clips : layers.map(({ layer }) => layer))
			.slice(0, 128)
			.map((item): SequenceItemBox => ({
				id: item.uuid,
				label: item.meta.label,
				enabled: item.meta.enabled,
				box: local(item, canvas!),
				parent: scope ? local(scope.layer, canvas!) : null
			}));
	});
	const selectionBounds = $derived.by(() => {
		const selected = items.find((item) => item.id === picked?.uuid);
		if (!selected || !canvas) return null;
		const points = boxCorners(selected.box).map(layerSpace(selected.parent, canvas).project);
		const x = Math.min(...points.map((point) => point.x));
		const y = Math.min(...points.map((point) => point.y));
		return {
			x,
			y,
			width: Math.max(...points.map((point) => point.x)) - x,
			height: Math.max(...points.map((point) => point.y)) - y
		};
	});
	function select(uuid: string) {
		const item = session?.graph.state.nodesById.getByUuid(uuid);
		if (item) session?.selectNode(item.node_id);
	}
	async function commit(item: string, mode: SequenceMode, box: SequenceBox) {
		if (
			!session ||
			session.status !== 'connected' ||
			!present ||
			busy ||
			!items.some((entry) => entry.id === item)
		)
			return;
		busy = true;
		message = '';
		try {
			await invokeMediaEdit(session, {
				kind: 'SetSequencePositioning',
				media: reference.media,
				item,
				position: mode !== 'rotate' ? [box.position.x, box.position.y] : null,
				size: typeof mode === 'object' ? box.size : null,
				rotation: mode === 'rotate' ? box.rotation : null
			});
		} catch (error) {
			message = String(error);
		} finally {
			busy = false;
		}
	}
</script>

<section
	class="workbench-editor"
	aria-label="Sequence 2D Editor"
	data-panel-id={panelId}
	data-spatial-kind="Sequence"
	data-spatial-media={reference.media}
	data-spatial-selected={picked?.uuid ?? ''}>
	{#if channel && canvas && present}
		{#snippet actions()}
			<select
				aria-label="Sequence Layer or Clip"
				value={picked?.uuid ?? ''}
				onchange={(event) => select(event.currentTarget.value)}>
				<option value="" disabled>Select a layer or clip</option>
				{#each layers as { layer, clips } (layer.uuid)}
					<optgroup label={layer.meta.label}>
						<option value={layer.uuid}>{layer.meta.label} · Layer</option>
						{#each clips as clip (clip.uuid)}
							<option value={clip.uuid}>{clip.meta.label} · Clip</option>
						{/each}
					</optgroup>
				{/each}
			</select>
			{#if scope}<button type="button" class="back" onclick={() => select(scope.layer.uuid)}
					>Edit Layers</button
				>{/if}
		{/snippet}
		<SpatialViewport
			{channel}
			{canvas}
			{actions}
			selection={selectionBounds}
			identity={'sequence:' + reference.channel}
			label="Sequence 2D canvas"
			onselectionclear={() => select(reference.media)}>
			<SequencePositionControls
				{canvas}
				{items}
				selected={picked?.uuid ?? null}
				{select}
				{commit}
				disabled={busy || session?.status !== 'connected'}
				onenter={(id) => {
					const first = layers.find(({ layer }) => layer.uuid === id)?.clips[0];
					if (first) select(first.uuid);
				}} />
		</SpatialViewport>
	{:else}<p class="editor-empty">Select a Sequence with a visual output.</p>{/if}
	{#if message}<p role="alert" class="editor-error">{message}</p>{/if}
</section>

<style>
	select,
	.back {
		max-width: 13rem;
		width: auto;
	}
</style>
