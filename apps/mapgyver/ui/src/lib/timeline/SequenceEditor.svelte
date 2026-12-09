<script lang="ts">
	import {
		TimelineBlock,
		MarkerLane,
		TimelineRuler,
		TimelineTransport,
		snapTime,
		frameTime,
		pixelAlignedOffset,
		pixelAlignedWidth,
		boundBlockTiming,
		type BlockTiming,
		type TimeView
	} from 'golden_timeline_ui';
	import { onDestroy } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import SequenceFilmstrip from './SequenceFilmstrip.svelte';
	import { FilmstripCache } from './filmstrip-cache.svelte';
	import { mediaIcons } from '../icons/tree';
	import type { MediaKind } from '../media/generated/MediaKind';
	import SequenceLayerRow from './SequenceLayerRow.svelte';
	import AnimationCurveNodeEditor from 'golden_ui/components/common/AnimationCurveNodeEditor.svelte';
	import {
		NodeAddButton,
		ContextMenu,
		type ContextMenuAnchor,
		type ContextMenuItem,
		requestRemoveNodesById,
		type UiNodeDto,
		type WorkbenchSession
	} from 'golden_ui';
	import type { UiEditIntent, ParamValue } from 'golden_ui/types';
	import { sendPatchMetaIntent } from 'golden_ui/store/ui-intents';
	import { getContainerColorForNode, getIconURLForNodeType } from 'golden_ui/store/node-types';
	import { openDesktopFileDialog } from 'golden_ui/host/desktop';
	import { mediaFileDrop } from '../media/file-drop';
	import { chooseNewMediaSource } from '../media/choose-source';
	import { useDocumentSelection } from '../selection.svelte';
	import type { MediaEdit } from '../media/generated/MediaEdit';
	import magnetIcon from '../screens/icons/magnet.svg';
	import SourceDropZone from '../media/SourceDropZone.svelte';
	import { invokeMediaEdit } from '../media/operations';
	import { overlapRanges, sameTiming, stableList } from './sequence-layout';
	type ParameterEdit = Extract<UiEditIntent, { kind: 'setParam' }>;
	const mediaLayer = 'mapgyver.sequence.media_layer';
	const mediaBlock = 'mapgyver.sequence.media_block';
	let { sequence, session }: { sequence: UiNodeDto; session: WorkbenchSession } = $props();
	const selectedId = $derived(session.selectedNodeId);
	function select(node: UiNodeDto) {
		session.selectNode(node.node_id);
	}
	const children = (node: UiNodeDto) =>
		node.children.map((id) => session.getNodeData(id)).filter((n): n is UiNodeDto => !!n);
	const param = (node: UiNodeDto, key: string) => children(node).find((n) => n.decl_id === key);
	const timingNode = (block: UiNodeDto) => {
		const parameters = param(block, 'parameters');
		return (parameters && param(parameters, 'parameters/timing')) ?? block;
	};
	function read(node: UiNodeDto, key: string) {
		const child = param(node, key);
		return child?.data.kind === 'parameter'
			? (session.editOperations.get(child.node_id, child.uuid) ?? child.data.param.value)
			: null;
	}
	function scalar(node: UiNodeDto, key: string, fallback = 0) {
		const value = read(node, key);
		return value?.kind === 'float' || value?.kind === 'int' ? value.value : fallback;
	}
	function flag(key: string) {
		const value = read(sequence, key);
		return value?.kind === 'bool' && value.value;
	}
	let camera = $state<TimeView | null>(null);
	let magnet = $state(true);

	let folded = $state<string[]>([]);
	let minimized = $state<string[]>([]);
	const rowDragType = 'application/x-mapgyver-sequence-layer';
	type DropZone = 'before' | 'after' | 'inside';
	let dragged = $state<UiNodeDto | null>(null);
	let rowDrop = $state<{ uuid: string; zone: DropZone } | null>(null);
	let message = $state('');
	let editor = $state<HTMLDivElement>();
	const selection = useDocumentSelection();
	let mediaMenu = $state<{ anchor: ContextMenuAnchor; items: ContextMenuItem[] } | null>(null);
	let mediaMenuOpen = $state(false);
	function clearOnBackground(event: PointerEvent) {
		const target = event.target;
		if (event.button !== 0 || !editor || !(target instanceof Element)) return;
		const inside = editor.contains(target);
		const belongsHere = selectedId != null && isInSequence(selectedId);
		if (!belongsHere || (!inside && !target.closest('[data-panel-id], [role="tab"]'))) return;
		if (
			!target.closest('[role="tab"]') &&
			target.closest(
				'button,input,select,textarea,canvas,[role="slider"],[role="separator"],[role="menu"],.block,.marker'
			)
		)
			return;
		if (!inside && target.closest('.inspector,[data-panel-id="inspector"]')) return;
		session.clearSelection();
	}
	function isInSequence(id: number) {
		let node: number | undefined = id;
		while (node != null) {
			if (node === sequence.node_id) return true;
			node = session.graph.state.parentById.get(node);
		}
		return false;
	}

	const duration = $derived(scalar(sequence, 'duration_ms', 30000));
	const position = $derived(scalar(sequence, 'position_ms'));
	const fps = $derived(scalar(sequence, 'fps', 60));
	const playing = $derived(flag('playing'));
	const view = $derived(
		camera && camera.start < duration
			? { start: camera.start, end: Math.min(camera.end, duration) }
			: { start: 0, end: duration }
	);
	type Cue = {
		id: string;
		time: number;
		label: string;
		renameable: boolean;
		action?: 'Pause' | 'Jump';
		target?: string;
	};
	const stableCues = stableList<Cue>(
		(a, b) =>
			a.id === b.id &&
			a.time === b.time &&
			a.label === b.label &&
			a.renameable === b.renameable &&
			a.action === b.action &&
			a.target === b.target
	);
	const cues = $derived(
		stableCues(
			children(sequence)
				.filter((n) => n.node_type === 'golden.timeline.cue')
				.map((n) => {
					const action = read(n, 'action');
					const target = read(n, 'target');
					return {
						id: n.uuid,
						time: scalar(n, 'time_ms'),
						label: n.meta.label,
						renameable: n.meta.user_permissions.can_edit_name,
						action:
							action?.kind === 'enum' && (action.value === 'Pause' || action.value === 'Jump')
								? (action.value as 'Pause' | 'Jump')
								: undefined,
						target: target?.kind === 'reference' ? target.uuid : undefined
					};
				})
		)
	);
	type Row = {
		node: UiNodeDto;
		parent: number;
		group: boolean;
		blocks: { node: UiNodeDto; timing: BlockTiming }[];
	};
	const stableRows = stableList<Row>(
		(a, b) =>
			a.node === b.node &&
			a.parent === b.parent &&
			a.blocks.length === b.blocks.length &&
			a.blocks.every(
				(block, index) =>
					block.node === b.blocks[index].node && sameTiming(block.timing, b.blocks[index].timing)
			)
	);
	const rows = $derived.by(() => {
		const result: Row[] = [];
		function walk(parent: UiNodeDto) {
			for (const node of children(parent)) {
				if (
					(!node.node_type.startsWith('golden.timeline.') && node.node_type !== mediaLayer) ||
					node.node_type === 'golden.timeline.cue'
				)
					continue;
				const group = node.node_type === 'golden.timeline.group';
				const blocks = children(node)
					.filter((n) => n.node_type === 'golden.timeline.block' || n.node_type === mediaBlock)
					.map((block) => {
						const n = timingNode(block);
						return {
							node: block,
							timing: {
								start: scalar(n, 'start_ms'),
								length: scalar(n, 'length_ms', 1000),
								offset: scalar(n, 'offset_ms'),
								fadeIn: scalar(n, 'fade_in_ms'),
								fadeOut: scalar(n, 'fade_out_ms')
							}
						};
					});
				result.push({ node, parent: parent.node_id, group, blocks });
				if (group) walk(node);
			}
		}
		walk(sequence);
		return stableRows(result);
	});
	const rowsByParent = $derived(Map.groupBy(rows, (row) => row.parent));
	function startRowDrag(event: DragEvent, node: UiNodeDto) {
		if (!event.dataTransfer) return;
		dragged = node;
		event.dataTransfer.setData(rowDragType, node.uuid);
		event.dataTransfer.effectAllowed = 'move';
	}
	function clearRowDrag() {
		dragged = null;
		rowDrop = null;
	}
	function rowDragOver(event: DragEvent, row: (typeof rows)[number]) {
		if (
			!dragged ||
			!event.dataTransfer?.types.includes(rowDragType) ||
			!(event.currentTarget instanceof HTMLElement)
		)
			return;
		const bounds = event.currentTarget.getBoundingClientRect();
		const fraction = (event.clientY - bounds.top) / bounds.height;
		const zone =
			row.group && fraction >= 1 / 3 && fraction <= 2 / 3
				? 'inside'
				: fraction < 0.5
					? 'before'
					: 'after';
		let parent = zone === 'inside' ? row.node.node_id : row.parent;
		while (parent !== sequence.node_id) {
			if (parent === dragged.node_id) return;
			const next = session.graph.state.parentById.get(parent);
			if (next == null) return;
			parent = next;
		}
		if (row.node.node_id === dragged.node_id) return;
		event.preventDefault();
		event.dataTransfer.dropEffect = 'move';
		rowDrop = { uuid: row.node.uuid, zone };
	}
	function leaveRow(event: DragEvent, uuid: string) {
		if (
			rowDrop?.uuid === uuid &&
			event.currentTarget instanceof HTMLElement &&
			!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))
		)
			rowDrop = null;
	}
	function dropRow(event: DragEvent, row: (typeof rows)[number]) {
		const source = dragged;
		const drop = rowDrop;
		clearRowDrag();
		if (
			!source ||
			drop?.uuid !== row.node.uuid ||
			event.dataTransfer?.getData(rowDragType) !== source.uuid
		)
			return;
		event.preventDefault();
		const owner = drop.zone === 'inside' ? row.node : session.getNodeData(row.parent);
		if (!owner) return;
		const siblings = owner.children.filter((id) => id !== source.node_id);
		const previous =
			drop.zone === 'inside'
				? siblings.at(-1)
				: drop.zone === 'after'
					? row.node.node_id
					: siblings[siblings.indexOf(row.node.node_id) - 1];
		if (drop.zone === 'inside') {
			folded = folded.filter((id) => id !== row.node.uuid);
			minimized = minimized.filter((id) => id !== row.node.uuid);
		}
		void send({
			kind: 'moveNode',
			node: source.node_id,
			new_parent: owner.node_id,
			new_prev_sibling: previous
		});
	}
	const edges = $derived(
		rows.flatMap((row) =>
			row.blocks.map((b) => ({
				id: b.node.uuid,
				start: b.timing.start,
				end: b.timing.start + b.timing.length
			}))
		)
	);
	const targets = (exclude: string) =>
		[
			...cues.filter((c) => c.id !== exclude).map((c) => c.time),
			...rows
				.filter((r) => r.node.node_type === 'golden.timeline.triggers')
				.flatMap((r) =>
					markers(r.node)
						.filter((m) => m.id !== exclude)
						.map((m) => m.time)
				),
			0,
			duration,
			...edges.filter((e) => e.id !== exclude).flatMap((e) => [e.start, e.end])
		].sort((a, b) => a - b);
	const mediaDurations = new SvelteMap<string, number>();
	const mediaKinds = new SvelteMap<string, MediaKind>();
	const filmstrips = new FilmstripCache();
	onDestroy(() => filmstrips.destroy());
	const clipPreviews = new SvelteMap<string, BlockTiming>();
	function overlaps(row: Row) {
		return overlapRanges(
			row.blocks.map(
				({ node, timing }) =>
					clipPreviews.get(node.uuid) ??
					boundBlockTiming(timing, mediaDurations.get(node.uuid), fps)
			),
			view
		);
	}
	let width = $state(0);
	let pixelRatio = $state(1);
	const layerParent = $derived(
		rows.find((row) => row.group && row.node.node_id === selectedId)?.node ?? sequence
	);
	const choices = $derived(
		(layerParent.creatable_user_items ?? []).filter(
			(item) =>
				item.item_kind === 'golden.timeline.layer' || item.item_kind === 'golden.timeline.group'
		)
	);
	function set(node: UiNodeDto, key: string, value: ParamValue): ParameterEdit {
		const parameter = param(node, key);
		if (!parameter) throw Error('Missing timeline parameter ' + key);
		return { kind: 'setParam', node: parameter.node_id, value, behaviour: 'Append' };
	}
	async function send(intent: UiEditIntent) {
		try {
			await session.sendIntent(intent);
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	function create(parent: UiNodeDto, type: string, key?: string, time = position, flagY?: number) {
		void send({
			kind: 'createUserItem',
			parent: parent.node_id,
			node_type: type,
			initial_params: [
				...(key
					? [{ decl_id: key, value: { kind: 'float' as const, value: frameTime(time, fps) } }]
					: []),
				...(flagY !== undefined
					? [{ decl_id: 'flag_y', value: { kind: 'float' as const, value: flagY } }]
					: [])
			]
		});
	}
	function positionAt(event: MouseEvent, area = event.currentTarget as HTMLElement) {
		const rect = area.getBoundingClientRect();
		if (!rect.width) return null;
		const fraction = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
		const span = view.end - view.start;
		const time = view.start + fraction * span;
		return frameTime(magnet ? snapTime(time, targets(''), (7 * span) / rect.width) : time, fps);
	}
	async function authorMedia(edit: MediaEdit, pickSource = false) {
		try {
			const selectCreated = selection.capture();
			const result = await invokeMediaEdit(session, edit);
			if (result.kind === 'SequenceBlockCreated') {
				selectCreated(result.block);
				if (pickSource) void chooseNewMediaSource(session, result.media);
			}
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	function dropSource(layer: UiNodeDto, source: string, event: DragEvent) {
		const start_ms = positionAt(event);
		if (start_ms != null)
			void authorMedia({
				kind: 'DropSequenceSource',
				layer: layer.uuid,
				source,
				start_ms,
				copy: event.altKey
			});
	}
	function showMediaMenu(layer: UiNodeDto, event: MouseEvent) {
		const start_ms = positionAt(event);
		if (start_ms == null) return;
		event.preventDefault();
		event.stopPropagation();
		let manager: UiNodeDto | null = layer;
		while (manager && manager.node_type !== 'mapgyver.media.manager')
			manager = session.getNodeData(session.graph.state.parentById.get(manager.node_id) ?? -1);
		const generation = session.snapshotGeneration;
		const items = (manager?.creatable_user_items ?? [])
			.filter(
				(item) =>
					item.item_kind === 'mapgyver.media' || item.node_type === 'mapgyver.media.reference'
			)
			.map((item) => ({
				label: item.label,
				icon: getIconURLForNodeType(item.node_type) ?? undefined,
				action: () => {
					if (
						generation === session.snapshotGeneration &&
						session.graph.state.nodesById.getByUuid(layer.uuid)
					)
						void authorMedia(
							{
								kind: 'CreateSequenceMedia',
								layer: layer.uuid,
								media_type: item.node_type,
								start_ms
							},
							true
						);
				}
			}));
		mediaMenu = { anchor: { kind: 'point', x: event.clientX, y: event.clientY }, items };
		mediaMenuOpen = true;
	}
	async function chooseMediaFile(layer: UiNodeDto, event: MouseEvent) {
		if (event.target instanceof Element && event.target.closest('input,[data-block-label]')) return;
		const start_ms = positionAt(event);
		if (start_ms == null) return;
		const project = session.projectGeneration;
		const path = await openDesktopFileDialog({ title: 'Choose Timeline Media File' });
		if (
			path &&
			session.projectGeneration === project &&
			session.graph.state.nodesById.getByUuid(layer.uuid)
		)
			await authorMedia({ kind: 'DropSequenceFile', layer: layer.uuid, path, start_ms });
	}
	function fileDestination(layer: UiNodeDto, area: HTMLDivElement, event: DragEvent) {
		const start_ms = positionAt(event, area);
		return start_ms == null
			? null
			: mediaFileDrop({ bounds: area, label: 'Add media block', action: 'add' }, (path) =>
					authorMedia({ kind: 'DropSequenceFile', layer: layer.uuid, path, start_ms })
				);
	}
	let scrubGeneration: number | null = null;
	let seekFinished = Promise.resolve();
	function queueSeek(intent: ParameterEdit, generation: number, final: boolean) {
		const sent = seekFinished.then(() => {
			if (
				session.snapshotGeneration === generation &&
				session.graph.state.nodesById.getByUuid(sequence.uuid)
			)
				return send(intent);
		});
		// Preview points can coalesce within a scrub, but never across its release.
		if (final) seekFinished = sent;
	}
	function cancelSeek() {
		const generation = scrubGeneration;
		scrubGeneration = null;
		if (
			generation === session.snapshotGeneration &&
			session.graph.state.nodesById.getByUuid(sequence.uuid)
		)
			queueSeek(set(sequence, 'cancel_preview', { kind: 'trigger' }), generation, true);
	}
	onDestroy(cancelSeek);
	function seek(value: number, phase: 'drag' | 'commit' | 'cancel') {
		if (phase === 'cancel') return cancelSeek();
		if (scrubGeneration !== null && scrubGeneration !== session.snapshotGeneration) {
			if (phase === 'commit') scrubGeneration = null;
			return;
		}
		const generation = session.snapshotGeneration;
		scrubGeneration = phase === 'drag' ? generation : null;
		queueSeek(
			set(sequence, phase === 'drag' ? 'preview_position_ms' : 'position_ms', {
				kind: 'float',
				value
			}),
			generation,
			phase === 'commit'
		);
	}
	function action(kind: 'previous' | 'next' | 'play' | 'pause' | 'stop' | 'loop' | 'magnet') {
		if (kind === 'magnet') {
			magnet = !magnet;
			return;
		}
		const field =
			kind === 'previous'
				? 'previous_cue'
				: kind === 'next'
					? 'next_cue'
					: kind === 'loop'
						? 'looping'
						: kind;
		void send(
			set(
				sequence,
				field,
				kind === 'loop' ? { kind: 'bool', value: !flag('looping') } : { kind: 'trigger' }
			)
		);
	}
	async function edit(block: UiNodeDto, previous: BlockTiming, next: BlockTiming) {
		const fields = {
			start: 'start_ms',
			length: 'length_ms',
			offset: 'offset_ms',
			fadeIn: 'fade_in_ms',
			fadeOut: 'fade_out_ms'
		} as const;
		const changed = (key: keyof BlockTiming) => Math.abs(previous[key] - next[key]) > 1e-8;
		const value = (key: keyof BlockTiming) => (changed(key) ? next[key] : null);
		const intents = (Object.keys(fields) as (keyof BlockTiming)[])
			.filter(changed)
			.map((key) => set(timingNode(block), fields[key], { kind: 'float', value: next[key] }));
		return editTogether(
			'Edit sequence block',
			intents,
			block.node_type === mediaBlock
				? (applied) =>
						invokeMediaEdit(
							session,
							{
								kind: 'SetSequenceBlockTiming',
								block: block.uuid,
								start_ms: value('start'),
								length_ms: value('length'),
								offset_ms: value('offset'),
								fade_in_ms: value('fadeIn'),
								fade_out_ms: value('fadeOut')
							},
							applied
						)
				: undefined
		);
	}
	async function editTogether(
		label: string,
		intents: ParameterEdit[],
		commit?: (applied?: Parameters<WorkbenchSession['sendIntents']>[1]) => Promise<unknown>
	) {
		if (!intents.length) return;
		const generation = session.snapshotGeneration;
		const owners = intents.map(({ node }) => session.getNodeData(node)?.uuid);
		const current = () =>
			session.snapshotGeneration === generation &&
			intents.every(({ node }, index) => session.getNodeData(node)?.uuid === owners[index]);

		async function apply(applied?: Parameters<WorkbenchSession['sendIntents']>[1]) {
			if (commit) {
				await commit(applied);
				return;
			}
			const id = intents.length > 1 ? crypto.randomUUID() : null;
			if (id) await session.sendIntent({ kind: 'beginEdit', client_edit_id: id, label });
			try {
				await session.sendIntents(intents, applied);
			} finally {
				if (id) await session.sendIntent({ kind: 'endEdit', client_edit_id: id }, applied);
			}
		}

		const operation = session.editOperations.open({
			current,
			build: (scope) => ({
				async finish() {
					await scope.ready;
					if (scope.current) await apply(scope.applied);
				},
				async cancel() {}
			})
		});
		try {
			if (operation) {
				operation.publish(intents);
				await operation.confirm();
			} else {
				await session.editOperations.pendingBarrier;
				if (current()) await apply();
			}
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	function markers(node: UiNodeDto) {
		return children(node)
			.filter((n) => n.node_type === 'golden.timeline.trigger')
			.map((n) => ({
				id: n.uuid,
				time: scalar(n, 'time_ms'),
				flagY: scalar(n, 'flag_y'),
				renameable: n.meta.user_permissions.can_edit_name,
				label: n.meta.label
			}));
	}
	function markerMove(id: string, time: number, flagY?: number) {
		const node = session.graph.state.nodesById.getByUuid(id);
		if (!node) return;
		const intents: ParameterEdit[] = [];
		if (time !== scalar(node, 'time_ms'))
			intents.push(set(node, 'time_ms', { kind: 'float', value: time }));
		if (flagY !== undefined && flagY !== scalar(node, 'flag_y'))
			intents.push(set(node, 'flag_y', { kind: 'float', value: flagY }));
		void editTogether('Move ' + node.meta.label, intents);
	}
	function rename(id: string, label: string) {
		const node = session.graph.state.nodesById.getByUuid(id);
		if (node?.meta.user_permissions.can_edit_name)
			void sendPatchMetaIntent(node.node_id, { label });
	}
	function markerSelect(id: string) {
		const n = session.graph.state.nodesById.getByUuid(id);
		if (n) select(n);
	}
	function markerRemove(id: string) {
		const n = session.graph.state.nodesById.getByUuid(id);
		if (n) void requestRemoveNodesById([n.node_id]);
	}
	function snapMarker(time: number, id: string) {
		return magnet && width
			? snapTime(time, targets(id), ((view.end - view.start) * 7) / width)
			: time;
	}
	const toggle = (list: string[], id: string) =>
		list.includes(id) ? list.filter((value) => value !== id) : [...list, id];
</script>

<svelte:window onpointerdown={clearOnBackground} bind:devicePixelRatio={pixelRatio} />

<div class="editor" bind:this={editor} style:--playhead-width={pixelAlignedWidth(pixelRatio)}>
	<div class="header">
		<div class="corner">
			<TimelineTransport
				{position}
				{duration}
				{fps}
				{playing}
				looping={flag('looping')}
				{magnet}
				{magnetIcon}
				onseek={seek}
				onduration={(value) => void send(set(sequence, 'duration_ms', { kind: 'float', value }))}
				onaction={action} />
			<div class="add" role="group" aria-label="Add layer">
				<NodeAddButton
					node={layerParent}
					items={choices}
					onCreateItem={(i) => create(layerParent, i.node_type)} />
			</div>
		</div>
		<div bind:clientWidth={width}>
			<TimelineRuler
				{view}
				{duration}
				{position}
				{fps}
				{cues}
				onview={(next) => (camera = next)}
				onseek={seek}
				oncue={markerSelect}
				oncreatecue={(time) => create(sequence, 'golden.timeline.cue', 'time_ms', time)}
				onmovecue={markerMove}
				onrenamecue={rename}
				onremovecue={markerRemove}
				snap={snapMarker} />
		</div>
	</div>
	{@render drawRows(sequence.node_id, 0)}
	<ContextMenu
		bind:open={mediaMenuOpen}
		anchor={mediaMenu?.anchor}
		items={mediaMenu?.items ?? []}
		minWidthRem={10} />
	{#if message}<p role="alert">{message}</p>{/if}
</div>

{#snippet drawRows(parent: number, depth: number)}
	{#each rowsByParent.get(parent) ?? [] as row (row.node.uuid)}
		{@const mini = minimized.includes(row.node.uuid)}
		{@const closed = folded.includes(row.node.uuid) || mini}
		<div
			class:layer-group={row.group}
			style:--group-inset={Math.min(depth * 10, 38) + 1 + 'px'}
			style:--group-color={getContainerColorForNode(row.node)}>
			{#if row.group}<div class="group-rail" aria-hidden="true"></div>{/if}
			{#snippet contents()}
				{@const spans = overlaps(row)}
				{#each row.blocks as block (block.node.uuid)}
					{@const mediaKind = mediaKinds.get(block.node.uuid)}
					<TimelineBlock
						timing={block.timing}
						sourceDuration={mediaDurations.get(block.node.uuid)}
						timelineDuration={duration}
						{view}
						label={block.node.meta.label}
						labelIcon={mediaKind ? mediaIcons[mediaKind] : undefined}
						{width}
						{magnet}
						{fps}
						targets={targets(block.node.uuid)}
						selected={selectedId === block.node.node_id}
						onselect={() => select(block.node)}
						onrename={block.node.meta.user_permissions.can_edit_name
							? (label) => rename(block.node.uuid, label)
							: undefined}
						onpreview={(timing) =>
							timing
								? clipPreviews.set(block.node.uuid, timing)
								: clipPreviews.delete(block.node.uuid)}
						onedit={(next) => void edit(block.node, block.timing, next)}>
						{#snippet filmstrip(timing)}
							{#if block.node.node_type === mediaBlock}
								<SequenceFilmstrip
									block={block.node.uuid}
									{timing}
									{view}
									{width}
									{session}
									{playing}
									cache={filmstrips}
									editing={clipPreviews.has(block.node.uuid)}
									onmetadata={(duration, kind) => {
										if (duration == null) mediaDurations.delete(block.node.uuid);
										else mediaDurations.set(block.node.uuid, duration);
										if (kind == null) mediaKinds.delete(block.node.uuid);
										else mediaKinds.set(block.node.uuid, kind);
									}} />
							{/if}
						{/snippet}
					</TimelineBlock>
				{/each}
				{#each spans as span (span.start)}
					<div
						class="clip-overlap"
						aria-hidden="true"
						style:left={(100 * (span.start - view.start)) / (view.end - view.start) + '%'}
						style:width={(100 * (span.end - span.start)) / (view.end - view.start) + '%'}>
					</div>
				{/each}
				<div
					class="playhead"
					style:left={pixelAlignedOffset(
						(position - view.start) / (view.end - view.start),
						width,
						pixelRatio
					)}>
				</div>
			{/snippet}
			<SequenceLayerRow
				node={row.node}
				{depth}
				{mini}
				dropZone={rowDrop?.uuid === row.node.uuid ? rowDrop.zone : undefined}
				onmini={() => (minimized = toggle(minimized, row.node.uuid))}
				ondragstart={(event) => startRowDrag(event, row.node)}
				ondragend={clearRowDrag}
				ondragover={(event) => rowDragOver(event, row)}
				ondragleave={(event) => leaveRow(event, row.node.uuid)}
				ondrop={(event) => dropRow(event, row)}
				group={row.group}
				folded={folded.includes(row.node.uuid)}
				onfold={() => {
					if (mini) {
						minimized = toggle(minimized, row.node.uuid);
						folded = folded.filter((id) => id !== row.node.uuid);
					} else folded = toggle(folded, row.node.uuid);
				}}
				onselect={() => select(row.node)}
				onadd={(type) =>
					create(
						row.node,
						type,
						[mediaBlock, 'golden.timeline.block'].includes(type) ? 'start_ms' : undefined
					)}>
				{#if row.node.node_type === mediaLayer}
					<SourceDropZone
						addLabel="Add media block"
						data-local-context-menu
						oncontextmenu={(event) => showMediaMenu(row.node, event)}
						ondblclick={(event) => void chooseMediaFile(row.node, event)}
						fileDestination={(area, event) => fileDestination(row.node, area, event)}
						onsource={(source, _, event) => void dropSource(row.node, source, event)}>
						{@render contents()}
					</SourceDropZone>
				{:else if row.node.node_type === 'golden.timeline.curve'}
					{@const curve = param(row.node, 'curve')}
					{#if curve}
						<AnimationCurveNodeEditor
							curveNode={curve}
							positionStep={1 / fps}
							horizontalView={{ start: view.start / 1000, end: view.end / 1000 }}
							fill
							showNumbers={false}
							showBounds={false} />
					{/if}
					{@render contents()}
				{:else if row.node.node_type === 'golden.timeline.triggers'}
					<MarkerLane
						label="Trigger lane"
						flags
						selected={selectedId != null ? session.getNodeData(selectedId)?.uuid : undefined}
						markers={markers(row.node)}
						{view}
						{position}
						{fps}
						oncreate={(time, flagY) =>
							create(row.node, 'golden.timeline.trigger', 'time_ms', time, flagY)}
						onselect={markerSelect}
						onmove={markerMove}
						onrename={rename}
						onremove={markerRemove}
						snap={snapMarker} />
					{@render contents()}
				{:else}
					{@render contents()}
				{/if}
			</SequenceLayerRow>
			{#if row.group}
				<div class="group-children" class:closed inert={closed}>
					<div class="group-rows">
						{@render drawRows(row.node.node_id, depth + 1)}
					</div>
				</div>
			{/if}
		</div>
	{/each}
{/snippet}

<style>
	.editor {
		width: 100%;
		height: 100%;
		overflow: auto;
		--label-width: clamp(190px, 25%, 240px);
		font-size: 12px;
	}
	.header {
		display: grid;
		grid-template-columns: var(--label-width) minmax(0, 1fr);
		border-bottom: 1px solid #8886;
	}
	.corner {
		position: relative;
		min-width: 0;
		padding: 4px 7px;
		border-radius: 7px;
		background: #8881;
		border-right: 1px solid #8884;
	}
	.add {
		position: absolute;
		right: 2px;
		bottom: 2px;
	}
	.layer-group {
		position: relative;
	}
	.group-children {
		display: grid;
		grid-template-rows: 1fr;
		transition: grid-template-rows 160ms ease;
	}
	.group-children.closed {
		grid-template-rows: 0fr;
	}
	.group-rows {
		position: relative;
		min-height: 0;
		overflow: hidden;
	}
	.group-rail {
		position: absolute;
		z-index: 1;
		inset: 1px auto 2px var(--group-inset);
		width: 15px;
		border: 2px solid color-mix(in srgb, var(--group-color) 82%, transparent);
		border-left-width: 3px;
		border-right: 0;
		border-radius: 6px 0 0 6px;
		pointer-events: none;
	}
	@media (prefers-reduced-motion: reduce) {
		.group-children {
			transition-duration: 0s;
		}
	}
	.playhead {
		position: absolute;
		z-index: 4;
		top: 0;
		bottom: 0;
		width: var(--playhead-width);
		background: var(--accent-color, #e4ab59);
		pointer-events: none;
	}
	.clip-overlap {
		position: absolute;
		z-index: 2;
		inset-block: 4px;
		box-sizing: border-box;
		border-inline: 1px solid rgb(255 227 177 / 55%);
		background: repeating-linear-gradient(
			135deg,
			rgb(255 227 177 / 20%) 0 2px,
			rgb(16 19 23 / 18%) 2px 7px
		);
		pointer-events: none;
	}
	.editor p {
		color: var(--error-color, #f99);
	}
</style>
